# 变更日志

本项目所有重要变更都记录在这里。

格式遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本号遵循 [Semantic Versioning](https://semver.org/lang/zh-CN/)。

## [0.2.0] — 2026-05-17

第一次正式发布的 Rust 版本。从 Python 重写到生产就绪的全过程都在这一版里。

### 重大变更（不向后兼容）

- **整个项目从 Python (FastAPI) 重写为 Rust (Axum + Tokio)**
- 旧的 Python 入口 `python main.py` 不再可用，请改用 `cargo build --release && ./target/release/kiro-gateway` 或新的 Rust Docker 镜像
- 仓库已删除 31 个 Python 模块（`kiro/` 目录）、pytest 套件、`requirements.txt`、`pytest.ini` 以及旧 Python Dockerfile
- 环境变量和 HTTP API 表面**保持不变**，客户端无需任何改动

### 新增

#### 协议与功能
- OpenAI 兼容 API（`/v1/chat/completions`、`/v1/models`）流式 + 非流式
- Anthropic 兼容 API（`/v1/messages`、`/v1/messages/count_tokens`）流式 + 非流式
- 工具调用：JSON Schema 自动清理（剥离 `required:[]` 和 `additionalProperties`）+ 64 字符工具名校验
- 扩展思考：跨 chunk FSM 解析 `<thinking>` 标签
- Prompt Caching：稳定的 `conversation_id` 哈希 + 缓存命中转发
- 视觉输入（图片）+ MCP `web_search` 工具
- VPN/SOCKS5 代理（`VPN_PROXY_URL`）

#### 认证
- Kiro Desktop JSON 凭证（自动 token 刷新 + 写回 JSON 文件）
- AWS SSO OIDC（Builder ID、企业 SSO，自动检测）
- kiro-cli SQLite 数据库（自动 token 刷新 + 写回 SQLite）
- 直接的 `REFRESH_TOKEN` 环境变量

#### 可靠性
- 优雅关闭：监听 SIGINT + SIGTERM，等待 in-flight 请求结束再退出
- 首字节超时（15s）+ 自动重试，杀死僵尸连接
- Per-request streaming client（`pool_max_idle_per_host(0)`），避免 CLOSE_WAIT 泄漏
- 自动重试：403（刷 token）/ 429（指数退避）/ 5xx / 超时
- 截断恢复：检测到工具调用 JSON 被切断时通知模型重试

#### 监控（Prometheus）
- `GET /metrics` 端点（不鉴权，方便内网抓取）
- 8 个 `kiro_gateway_*` 指标：HTTP 请求计数 / 耗时直方图 / 首字节延迟 / 上游请求 / 上游重试 / token 刷新 / payload 截断触发 / 截断条目数

#### 部署
- 多阶段 musl + Alpine Docker 构建，镜像体积大幅缩小
- `tini` 作为 PID 1 转发信号，配合 graceful shutdown
- `docker-compose.yml` 健康检查切到 `curl`

#### 配置
- `TOKEN_BUDGET` + `TRIM_PRESERVE_HEAD` + `TRIM_PRESERVE_TAIL`：按 token 预算的自适应截断（替代纯字节截断）
- 所有原有 env vars 都保留：`PROXY_API_KEY` / `KIRO_*` / `REFRESH_TOKEN` / `PROFILE_ARN` / `DEBUG_MODE` 等

#### 测试
- 144 个单元测试 + 3 个 proptest property 测试
- CI 强制 `cargo fmt --check` + `cargo clippy -D warnings` + `cargo test`

#### 文档
- 全部中文化，按角色组织：`docs/使用者/` / `docs/开发者/` / `docs/交接/`
- 多语言 README 合并到根 `README.md`
- 中国大陆网络章节（VPN_PROXY_URL 实战配置）
- README 监控章节含完整指标清单 + Prometheus 抓取示例 + Grafana PromQL 查询

### 修复（迁移自 Python 时代的已知问题）

- AWS Event Stream 文本模式匹配解析器（不是 binary frame，对照 Python 实现）
- 工具结果路由：放进 `userInputMessageContext.toolResults` 而不是消息文本
- Anthropic content_block 索引：`Arc<Mutex>` 状态机管理 thinking + text + tool_use 的递增 index
- SQLite 凭证 schema：`auth_kv` key-value 表 + JSON value 嵌套字段
- Anthropic token 估算：cl100k_base + 1.15 修正系数

### 内部
- TLS 后端从 native-tls (OpenSSL) 切到 rustls，全栈纯 Rust 静态链接
- HTTP/2 通过 ALPN 协商默认开启（reqwest 0.11 + rustls 行为）

---

## [0.1.x] — 历史归档（Python 时代）

最后一个 Python 版本是 git 上的 `c1e2a96` 之前。完整的 Python 时代变更和交接说明保留在 [`docs/交接/Python版本.md`](./docs/交接/Python版本.md)。
