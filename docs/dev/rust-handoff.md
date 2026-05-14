# Handoff Document: Kiro Gateway (Rust)

> **目的**：让接手的人能在 1 小时内上手维护这个项目。

## 项目当前状态（2026-05 末）

### 一句话概括
Rust 重写的 Kiro API 中转网关，**核心管道 100% 可用并经端到端验证**，运维类附加功能（debug 日志、多账号、tokenizer）尚未实现。

### 部署可用性
- ✅ OpenAI 兼容客户端（Cursor、Cline、Claude Code 等）
- ✅ Anthropic 兼容客户端（Claude Code Anthropic 模式、Continue 等）
- ✅ 流式 + 非流式
- ✅ 工具调用
- ✅ 扩展思考（reasoning_effort / thinking 参数）
- ✅ 图片输入
- ⚠️ 仅支持 Kiro Desktop 凭证 + Refresh Token + AWS SSO 基础刷新（**不支持 kiro-cli SQLite**）

## 关键文件地图

### 必读（按重要性排序）

| 文件 | 它做什么 | 为什么重要 |
|------|----------|-----------|
| `src/main.rs` | 启动入口、路由注册、AppState 装配 | 看完就知道整个调用链 |
| `src/streaming/parser.rs` | AWS Event Stream 解析（**关键**） | 改这里要小心，错了所有流式都崩 |
| `src/http/client.rs` | HTTP 客户端 + 首 token 超时 + per-request streaming client | 修复僵尸连接的核心 |
| `src/converters/core.rs` | 消息预处理流水线（角色规范化等） | Kiro API 格式约束 |
| `src/utils/thinking.rs` | 思考块 FSM 解析器 | 跨 chunk 状态机不容易理解 |
| `src/routes/openai.rs` | OpenAI 端点的流式整合（**最复杂**） | 所有 streaming 编排逻辑都在这 |
| `src/routes/anthropic.rs` | Anthropic 端点 + content_block 索引管理 | 比 OpenAI 更绕 |

### 配置项一览

| 环境变量 | 默认值 | 说明 |
|---------|--------|------|
| `PROXY_API_KEY` | 必需 | 网关访问密钥 |
| `KIRO_REGION` | `us-east-1` | AWS 区域 |
| `KIRO_CREDS_FILE` | - | Kiro Desktop JSON 凭证文件路径 |
| `REFRESH_TOKEN` | - | 直接提供的 refresh token |
| `KIRO_CLI_DB_FILE` | - | **未实现**：kiro-cli SQLite |
| `PROFILE_ARN` | - | AWS CodeWhisperer profile ARN |
| `VPN_PROXY_URL` | - | HTTP/SOCKS5 代理（中国用户必备） |
| `FAKE_REASONING_ENABLED` | `false` | 启用扩展思考注入 |
| `FAKE_REASONING_MAX_TOKENS` | `16000` | 思考 token 预算 |
| `HOST` | `0.0.0.0` | 监听地址 |
| `PORT` | `8000` | 监听端口 |
| `KIRO_API_BASE_URL` | - | **测试专用**：覆盖 Kiro API base URL |
| `KIRO_AUTH_BASE_URL` | - | **测试专用**：覆盖 auth refresh URL |

## 调用链全景图

```
HTTP 请求 (axum)
    ↓
auth::middleware::verify_api_key   ← 检查 Bearer / x-api-key
    ↓
routes::openai::chat_completions / routes::anthropic::messages
    ↓
converters::convert_openai_to_kiro / convert_anthropic_to_kiro
    │   ├─ extract_system_prompt
    │   ├─ convert_*_messages_to_unified  (OpenAI/Anthropic → UnifiedMessage)
    │   ├─ preprocess_messages   (合并相邻、规范化角色、确保交替)
    │   ├─ inject_thinking_into_last_user (如果设了 reasoning_effort/thinking)
    │   ├─ split_messages_for_kiro  (currentMessage + history)
    │   ├─ build_kiro_tools  (sanitize JSON schema)
    │   └─ collect_tool_results  (放进 userInputMessageContext.toolResults)
    ↓
http::client::post_streaming_with_first_token_retry
    │   ├─ auth::manager::get_valid_token  (自动 token 刷新)
    │   ├─ per-request reqwest::Client (避免 CLOSE_WAIT)
    │   └─ 重试 (403 刷新 token, 429/5xx 指数退避)
    ↓
async_stream::stream! 包装首 token 超时 (15s) + 重试 (3次)
    ↓
streaming::parser::AwsEventStreamParser::feed
    │   ├─ 模式扫描 ({"content":, {"name":, {"input":, {"stop":, {"usage":, ...)
    │   ├─ find_matching_brace  (括号计数 + 字符串/转义处理)
    │   └─ 输出 ParsedEvent::{Content, ToolCallComplete, Usage, ContextUsage}
    ↓
utils::thinking::ThinkingParser::feed  (FSM 提取 <thinking>)
    │   ├─ PRE_CONTENT → IN_THINKING → STREAMING
    │   └─ 输出 ThinkingParseResult { thinking_content, regular_content }
    ↓
streaming::openai::make_*_chunk / streaming::anthropic::create_*_event
    │   ├─ OpenAI: data: {"choices":[{"delta":{"content":/"reasoning_content":...}}]}
    │   └─ Anthropic: event: content_block_delta\ndata: {"delta":{"type":"thinking_delta"...}}
    ↓
HTTP 流式响应 (Sse::new)
```

## 经验过的坑（按踩中先后排序）

### 1. AWS Event Stream 不是 binary frame
**症状**：按 AWS 规范实现 binary frame 解析，发现是解不开。
**原因**：Python 实际用模式匹配处理文本 buffer。
**修复**：`src/streaming/parser.rs` 用 `EVENT_PATTERNS` + `find_matching_brace`。
**预防**：改 parser 前先跑 `tests/mock_kiro_server.py`。

### 2. reqwest::Client::timeout 不是首 token 超时
**症状**：60s `timeout` 触发不及时，僵尸连接还是会卡好几分钟。
**原因**：`timeout` 是整个请求级别的，不是首字节级别的。
**修复**：用 `tokio::time::timeout(15s, stream.next())` 包装首字节读取。
**位置**：`src/routes/openai.rs:200+`、`src/routes/anthropic.rs:150+`

### 3. 流式 client 必须 per-request
**症状**：VPN 抖动后 gateway 卡死。
**原因**：连接池里残留 CLOSE_WAIT 的死连接。
**修复**：流式专用 client 不复用连接池（`pool_max_idle_per_host(0)`）。
**位置**：`src/http/client.rs::post_streaming_with_first_token_retry`

### 4. 工具结果放错位置 ⚠️
**症状**：模型不接续工具调用循环。
**原因**：把 ToolResult 文本化塞进 message content，而不是放进 `userInputMessageContext.toolResults`。
**修复**：当前消息的 ToolResult 单独提取出来。
**位置**：`src/converters/anthropic.rs::collect_tool_results_from_last_user_msg`

### 5. content_block_start 必须有索引管理
**症状**：Anthropic streaming 里 thinking + text + tool_use 三种 block 时，索引乱了。
**原因**：每个 content_block 必须有唯一递增的 index。
**修复**：用 `Arc<Mutex<u32>>` 跟踪 next_index，state machine 管理转换。
**位置**：`src/routes/anthropic.rs::handle_streaming`（最复杂的函数）

### 6. JSON Schema 必须清理 `required:[]` 和 `additionalProperties`
**症状**：所有带工具的请求都返回 400 "Improperly formed request"。
**原因**：Kiro API 不接受这两个字段。
**修复**：`converters/tools.rs::sanitize_json_schema` 递归清理。
**位置**：所有工具构建路径必须经过这里。

### 7. 工具名称 64 字符限制
**症状**：长工具名（如 `mcp__github__list_pull_requests_with_filters`）会触发 400。
**修复**：`validate_tool_name()` 在转换阶段就报错。
**位置**：`src/converters/tools.rs`

## 测试策略

### 单元测试（52 个）
```bash
cargo test --bin kiro-gateway
```
覆盖：
- parser 状态机（含跨 chunk、followupPrompt 跳过、去重）
- thinking FSM（含闭标签跨 chunk、缓冲溢出）
- 转换器（system prompt 提取、工具 schema 清理、tool_results 路由）
- HTTP client（指数退避、URL 构建）

### 集成测试（mock server）

启动 mock：
```bash
python3 tests/mock_kiro_server.py 9999 &
```

启动 gateway 指向 mock：
```bash
KIRO_API_BASE_URL=http://127.0.0.1:9999 \
KIRO_AUTH_BASE_URL=http://127.0.0.1:9999 \
PROXY_API_KEY=test-key REFRESH_TOKEN=dummy \
cargo run
```

7 个端到端场景（来自 `tests/mock_kiro_server.py`）：
1. 简单文本（`simple_text`）
2. 工具调用（`tool_call`）
3. 思考块（`with_thinking`）
4. 默认场景（按 payload 自动选择）

每个场景都覆盖 OpenAI + Anthropic、流式 + 非流式。

### 接入真实客户端
按 `docs/dev/rust-usage-guide.md` 的教程配置 Cursor / Cline / Claude Code。

## 添加新功能的标准流程

1. **先读 Python 实现**。在 `kiro/` 目录下找对应文件，理解输入输出和已知 workaround。
2. **写单元测试**。覆盖至少：happy path + 1 个边界 case + 1 个错误 case。
3. **改 Rust 代码**。优先复用现有模块，避免引入新依赖。
4. **跑全部测试**：
   ```bash
   cargo test --bin kiro-gateway
   ```
5. **跑 mock 端到端**。用 `tests/mock_kiro_server.py`，必须 OpenAI + Anthropic 双侧都过。
6. **接入真实客户端实测**。流式行为单测覆盖不到，必须人工验证。
7. **更新 `docs/dev/rust-replication-journey.md`** 的"还没做的事"列表。

## 紧急排错指南

### 客户端报"僵尸连接"
1. 检查首 token 超时配置（默认 15s）。
2. 看 `tracing` 日志里有没有 `First token timeout - upstream did not respond`。
3. 检查 VPN 是否抖动（`VPN_PROXY_URL` 设了的话）。
4. 看 mock 测试是否还能复现 → 不能则是上游问题。

### 客户端报"Improperly formed request"
1. 启用调试输出 payload：暂时在 `routes/openai.rs` 加 `tracing::info!(?kiro_payload)`。
2. 检查工具名长度、JSON Schema 是否含 `required:[]` / `additionalProperties`。
3. 检查消息是否严格 user/assistant 交替。
4. 对比 Python gateway 处理同一请求的输出。

### Token 刷新失败
1. 看是不是 `KIRO_CREDS_FILE` 路径错误。
2. 看 token 是否过期，`auth/manager.rs::should_refresh` 阈值默认 600s。
3. 手动 curl Kiro auth endpoint 验证。

### 流式响应卡在中间
1. 看日志有没有 `Stream error`。
2. 检查 `STREAMING_READ_TIMEOUT=60s` 是否够用。
3. 用 mock 测试复现 → 不行就是 Kiro 上游问题。

## 已知技术债

### 必须解决（阻塞生产）
- **缺乏 token 持久化**：refresh 后没把新 token 写回凭证文件，进程重启就丢失。
  - 位置：`src/auth/manager.rs::save_credentials`（已实现但写回时机不对）
- **缺乏 retry 上限观测**：429/5xx 重试次数没有 metrics。

### 应该解决（功能缺口）
- kiro-cli SQLite 模式
- 动态模型列表缓存
- Debug 日志系统

### 可选（锦上添花）
- HTTP/2 支持（reqwest 默认 HTTP/1.1）
- Prometheus metrics
- 优雅关闭（SIGTERM 等待 in-flight 请求）

## 文档索引

按场景查阅：
- 想理解为什么这么实现 → [`rust-replication-journey.md`](rust-replication-journey.md)
- 想知道当前能做什么 → 本文档（Handoff）
- 想用起来 → [`rust-usage-guide.md`](rust-usage-guide.md)
- 想看 Kiro 协议细节 → [`kiro-api-protocol.md`](kiro-api-protocol.md)
- 想看 Python 原版架构 → [`architecture.md`](architecture.md)

## 联系

- Python 原作者：[@Jwadow](https://github.com/jwadow)
- Rust 重写：见 git log
- 问题：开 issue 或 PR
