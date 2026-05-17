# 会话交接：Python → Rust 切换 + P0/P1 加固（2026-05-17）

> **目的**：记录本会话完成的工作、当前仓库状态、以及下一位接手者的待办清单。

## TL;DR

仓库已完成 **Python → Rust 切换** + **P0/P1 生产加固**。三次提交：

| Commit | 类型 | 摘要 |
|--------|------|------|
| `0a4a726` | feat | Rust 实现达到生产就绪（124 tests, 0 warnings） |
| `c2428be` | chore! | 移除全部 Python 源码（71 files），仓库切到 Rust-only |
| `ab321b3` | feat | 优雅关闭 + Token 持久化写回 + Clippy 严格门禁 |

**验证状态**：
- `cargo fmt --all -- --check` ✅
- `cargo clippy --bin kiro-gateway --all-targets -- -D warnings` ✅
- `cargo test --bin kiro-gateway` ✅ **126 passed**
- `cargo build --release` ✅ 0 warnings

---

## 本会话变更详解

### 1. `0a4a726` — Rust 实现到生产就绪

完成 Rust 端 8000+ 行实现，覆盖 Python 原版的核心功能：

- **协议层**：OpenAI + Anthropic 流式/非流式
- **工具调用**：JSON Schema 清理（`required:[]` / `additionalProperties`）+ 64 字符工具名校验
- **扩展思考**：FSM 跨 chunk 提取 `<thinking>` 标签
- **Prompt Caching**：稳定 `conversation_id` 哈希
- **首 token 超时**：15s + 重试，修复僵尸连接
- **Per-request streaming client**：`pool_max_idle_per_host(0)`，修复 CLOSE_WAIT 泄漏
- **Anthropic content_block 索引**：`Arc<Mutex>` 状态机
- **kiro-cli SQLite 凭证**：rusqlite + key-value 解析
- **多账号 Circuit Breaker + Sticky session**
- **截断恢复 + per-conversation 状态**
- **Tokenizer**：tiktoken-rs + Claude 修正系数 1.15
- **长工具描述外移到 system prompt**
- **网络错误分类 + Kiro API 错误增强**
- **Debug 日志**：`DEBUG_MODE=errors|all`
- **VPN/SOCKS5 代理**
- **动态模型解析 + 缓存**（`/ListAvailableModels`）

### 2. `c2428be` — Python 全量移除

| 删除 | 说明 |
|------|------|
| `kiro/` (31 modules, ~18k 行) | 被 `src/` 完全替代 |
| `main.py`, `manual_api_test.py` | Python 入口 + 手测脚本 |
| `tests/unit/`, `tests/integration/`, `conftest.py` | pytest 套件 |
| `pytest.ini`, `requirements.txt` | Python 工具配置 |
| 旧 `Dockerfile` (Python 3.10 slim) | 替换为 multi-stage Rust 构建 |
| `docker-compose.yml` healthcheck | python+httpx → curl |
| `.github/workflows/docker.yml` | pytest CI → cargo fmt + clippy + build + test + Docker smoke |
| `.dockerignore` Python 条目 | 改为 Rust 构建上下文 |

**保留**：
- `tests/mock_kiro_server.py` — E2E 测试桩，零 runtime 依赖
- 全部多语言 README + 架构/协议文档（已更新到 Rust 命令）

**Breaking Change**：部署方需切到 `cargo build --release` 或新的 Rust Docker 镜像。环境变量与 HTTP API 表面不变。

### 3. `ab321b3` — P0/P1 生产加固

#### 优雅关闭（[src/main.rs](file:///home/user/kiro-gateway/src/main.rs)）
- `shutdown_signal()` 同时监听 Ctrl-C (SIGINT) + SIGTERM
- `axum::serve(...).with_graceful_shutdown(...)` 退出前等待 in-flight 请求结束
- 容器停止时不再出现截断流

#### Token 持久化写回（[src/auth/manager.rs](file:///home/user/kiro-gateway/src/auth/manager.rs)）
- 把 `Option<PathBuf>` 升级为 `CredsSink` 三态枚举：`None` / `JsonFile(PathBuf)` / `Sqlite { db_path, token_key }`
- `persist_credentials()` 在每次 refresh 成功后写回原始来源
  - JSON：camelCase 序列化，`region` 字段不落盘（runtime-only）
  - SQLite：`spawn_blocking` 包装 rusqlite 写入，避免阻塞 runtime
- 进程重启不再丢失新刷出的 token
- 三个新单测覆盖：JSON 写回 / SQLite 写回 / 无 sink 的 no-op

#### Clippy + fmt 清零（Rust 1.95）
- [src/streaming/parser.rs](file:///home/user/kiro-gateway/src/streaming/parser.rs)：indexed loop → `iter().enumerate().skip()`
- [src/routes/openai.rs](file:///home/user/kiro-gateway/src/routes/openai.rs)、[src/routes/anthropic.rs](file:///home/user/kiro-gateway/src/routes/anthropic.rs)：`filter_map` → `map`（永远是 Some）
- [src/utils/conversation_id.rs](file:///home/user/kiro-gateway/src/utils/conversation_id.rs)：同上
- [src/utils/thinking.rs](file:///home/user/kiro-gateway/src/utils/thinking.rs)：辅助函数移到 `#[cfg(test)] mod tests` 之前（`items_after_test_module` 修复）
- 加上 `cargo clippy --fix` 自动修复的 12 个 lint
- 整树通过 `cargo clippy --all-targets -- -D warnings` 和 `cargo fmt --all -- --check`

#### CI 严格门禁（[.github/workflows/docker.yml](file:///home/user/kiro-gateway/.github/workflows/docker.yml)）
- `cargo fmt` 和 `cargo clippy` 步骤去掉 `continue-on-error`
- 现在 lint / format 违规会直接 block merge

#### 测试稳定性（[src/config.rs](file:///home/user/kiro-gateway/src/config.rs)）
- `test_default_values` 和 `test_missing_api_key` 都修改 `PROXY_API_KEY`，cargo 并行 runner 下会 race
- 加了模块级 `Mutex<()> ENV_LOCK` 串行化，配 poison recovery（一个 panic 不会传染）

---

## 已知技术债（按优先级）

### P2 运维质量

#### 1. Prometheus / OpenTelemetry metrics
- **目标**：暴露 `/metrics` 端点；retry 计数、首字节延迟直方图、上游 4xx/5xx 分布
- **改动**：新依赖（`prometheus` 或 `opentelemetry-prometheus`）、新路由、`KiroHttpClient` 注入 metrics handle
- **注意**：和现有 `tracing` 体系协同，不要双写日志

#### 2. HTTP/2 优先尝试
- **目标**：`reqwest::ClientBuilder::http2_prior_knowledge()` 降首字节延迟
- **风险**：Kiro 上游可能不支持，需先用 mock + 真实端点双侧验证
- **回退**：保留 HTTP/1.1 fallback，按 env var 切换

#### 3. 请求大小自适应截断
- **目标**：把 `AUTO_TRIM_PAYLOAD` 从粗粒度阈值改为按 token 预算细粒度切
- **位置**：[src/payload_guards.rs](file:///home/user/kiro-gateway/src/payload_guards.rs) + [src/utils/truncation.rs](file:///home/user/kiro-gateway/src/utils/truncation.rs)
- **测试**：必须有边界 case：恰好等于阈值、刚超过、超过 10×

### P3 锦上添花

#### 4. 静态二进制（musl 构建）
- **目标**：Docker runtime 切到 `scratch` 或 `distroless`，镜像从 ~80MB 降到 ~10MB
- **难点**：rusqlite 已经是 `bundled`，但 reqwest 走 rustls 还要确认 musl 链接
- **入口**：`Cargo.toml` 加 `[target.x86_64-unknown-linux-musl]` + 在 [Dockerfile](file:///home/user/kiro-gateway/Dockerfile) 第一阶段切 target

#### 5. `/v1/messages/count_tokens` 真实计数
- **现状**：估算（tiktoken-rs cl100k_base + 1.15 修正系数）
- **目标**：调用 `tokenizer::count_messages_tokens` 走和 `/v1/messages` 一致的路径
- **位置**：[src/routes/anthropic.rs::count_tokens](file:///home/user/kiro-gateway/src/routes/anthropic.rs)
- **建议**：从这里开始最简单，是热身项目

#### 6. MCP 工具扩展
- **现状**：[src/mcp_tools.rs](file:///home/user/kiro-gateway/src/mcp_tools.rs) 只有 `web_search` 基础实现
- **目标**：按客户端需求扩展（fetch、code execution 等）
- **架构**：每个工具一个独立模块，统一注册到 tool registry

#### 7. 测试覆盖优化（已修，可继续）
- 已加 `ENV_LOCK` 修复 `config.rs` 的 race
- 还可以引入 `serial_test` crate 统一处理所有 env-mutating 测试
- 可选：把 mock_kiro_server.py 改写成 Rust 内嵌 `wiremock`（已在 dev-dependencies 但暂未用）

---

## 推荐执行顺序

**5 → 4 → 1 → 2 → 3** （P3 简单收益项 → 部署优化 → P2 真生产需求）

理由：
- **5 (count_tokens 真实计数)** 最小、最快、最可验证，client 立刻受益
- **4 (musl 静态二进制)** 部署/运维直接收益
- **1 (metrics)** 是真正的生产级运维需求，但需要一两个会话做完整设计
- **2 (HTTP/2)** 收益不确定，要先实测
- **3 (自适应截断)** 当前粗粒度够用，可以延后

---

## 仓库地图速查

```
src/main.rs                     启动 + AppState 装配 + graceful shutdown
src/streaming/parser.rs         AWS event stream FSM（关键，改前必跑 mock）
src/http/client.rs              首 token 超时 + per-request streaming client
src/converters/core.rs          UnifiedMessage 预处理流水线
src/utils/thinking.rs           思考块 FSM
src/routes/openai.rs            OpenAI 端点（最复杂的 streaming 编排）
src/routes/anthropic.rs         Anthropic 端点 + content_block 索引
src/auth/manager.rs             AuthManager + CredsSink 持久化
src/auth/sqlite.rs              kiro-cli SQLite 凭证读写
docs/dev/rust-handoff.md        总交接文档（含坑表 + 完成清单）
docs/dev/rust-replication-journey.md   "为什么这么实现" 的设计决策
tests/mock_kiro_server.py       唯一保留的 Python — E2E 测试桩
```

## 一键验证菜谱

```bash
# 全量本地验证（接手第一件事）
cargo fmt --all -- --check && \
cargo clippy --bin kiro-gateway --all-targets -- -D warnings && \
cargo test --bin kiro-gateway && \
cargo build --release

# 期望：4 个步骤全绿，126 tests passed，0 warnings

# Docker 验证
docker build -t kiro-gateway .
docker run -d --name k -p 8000:8000 \
  -e PROXY_API_KEY=test -e REFRESH_TOKEN=dummy kiro-gateway
curl -sf http://localhost:8000/health && echo OK
docker rm -f k

# E2E 验证（可选，需要 python3）
python3 tests/mock_kiro_server.py 9999 &
KIRO_API_BASE_URL=http://127.0.0.1:9999 \
KIRO_AUTH_BASE_URL=http://127.0.0.1:9999 \
PROXY_API_KEY=test-key REFRESH_TOKEN=dummy \
cargo run --release
```

## 联系

- Python 原作者：[@Jwadow](https://github.com/jwadow)
- Rust 重写 + 本会话工作：见 `git log`
- 上一份会话的总交接：[`rust-handoff.md`](rust-handoff.md)
- 设计决策史：[`rust-replication-journey.md`](rust-replication-journey.md)
