# Kiro Gateway (Rust) 使用教程

> 从零开始：5 分钟启动，30 分钟接入你的工具链。

## 前置条件

- Rust 1.75+ (`rustup install stable`)
- OpenSSL 开发包（Ubuntu/Debian: `sudo apt install libssl-dev pkg-config`）
- 一份 Kiro 凭证（Kiro Desktop App 登录后会自动生成）

## 第 1 步：获取凭证

### 方式 A：使用 Kiro Desktop App（推荐）

1. 下载 Kiro Desktop App 并登录
2. 凭证文件自动保存在：
   - macOS: `~/Library/Application Support/kiro/auth-token.json`
   - Linux: `~/.aws/sso/cache/kiro-auth-token.json`
   - Windows: `%APPDATA%\kiro\auth-token.json`

### 方式 B：直接提供 Refresh Token

如果你已经有 refresh token（比如从其他 gateway 迁移过来），直接用环境变量：

```bash
REFRESH_TOKEN=eyJhbGciOiJIUzI1NiIs...
```

### 方式 C：AWS SSO

需要 `clientId` + `clientSecret`（来自 AWS Builder ID 或 IAM Identity Center）。当前 Rust 版本支持 refresh，但**不支持完整的 client 注册流程**——你需要先用 Python 版本完成首次登录拿到凭证文件。

## 第 2 步：编译 + 启动

### 一次性编译

```bash
git clone <repo> && cd kiro-gateway
cargo build --release
```

第一次编译需要下载依赖，约 1-2 分钟。

### 创建 .env

```bash
cat > .env <<EOF
PROXY_API_KEY=my-super-secret-password-123
KIRO_REGION=us-east-1
KIRO_CREDS_FILE=/path/to/your/kiro-auth-token.json
HOST=0.0.0.0
PORT=8000
EOF
```

或者直接给 refresh token：

```bash
cat > .env <<EOF
PROXY_API_KEY=my-super-secret-password-123
KIRO_REGION=us-east-1
REFRESH_TOKEN=eyJhbGciOiJIUzI1NiIs...
HOST=0.0.0.0
PORT=8000
EOF
```

### 启动

```bash
./target/release/kiro-gateway
```

看到这一行就 OK：
```
INFO kiro_gateway: Server listening on http://0.0.0.0:8000
```

### 验证

```bash
# 健康检查（无需鉴权）
curl http://localhost:8000/health
# {"service":"kiro-gateway","status":"ok","version":"0.1.0"}

# 模型列表（需要鉴权）
curl -H "Authorization: Bearer my-super-secret-password-123" \
     http://localhost:8000/v1/models | python3 -m json.tool
```

## 第 3 步：接入你的客户端

下面所有客户端都把 `base_url` 改成 `http://localhost:8000/v1`，把 API key 换成你的 `PROXY_API_KEY`。

### Cursor

`Cursor → Settings → Models → OpenAI Compatible`：
- Base URL: `http://localhost:8000/v1`
- API Key: `my-super-secret-password-123`
- Model name: `claude-sonnet-4.5`（或其他列表里的模型）

### Cline / Roo Code / Continue

`.cursor-config.json` 或对应的设置面板：
```json
{
  "apiProvider": "openai",
  "apiKey": "my-super-secret-password-123",
  "openAiBaseUrl": "http://localhost:8000/v1",
  "openAiModelId": "claude-sonnet-4.5"
}
```

### Claude Code (Anthropic 兼容模式)

```bash
export ANTHROPIC_BASE_URL=http://localhost:8000
export ANTHROPIC_API_KEY=my-super-secret-password-123
claude
```

或者在 `~/.config/claude/config.json`：
```json
{
  "base_url": "http://localhost:8000",
  "api_key": "my-super-secret-password-123"
}
```

### OpenCode

```bash
export OPENAI_API_KEY=my-super-secret-password-123
export OPENAI_BASE_URL=http://localhost:8000/v1
opencode --model claude-sonnet-4.5
```

### LangChain (Python)

```python
from langchain_openai import ChatOpenAI

llm = ChatOpenAI(
    model="claude-sonnet-4.5",
    api_key="my-super-secret-password-123",
    base_url="http://localhost:8000/v1",
)
```

### 原生 OpenAI SDK

```python
from openai import OpenAI

client = OpenAI(
    api_key="my-super-secret-password-123",
    base_url="http://localhost:8000/v1",
)

response = client.chat.completions.create(
    model="claude-sonnet-4.5",
    messages=[{"role": "user", "content": "Hello"}],
    stream=True,
)

for chunk in response:
    print(chunk.choices[0].delta.content or "", end="")
```

## 第 4 步：高级功能

### 启用扩展思考（Extended Thinking）

**OpenAI 风格**：在请求里加 `reasoning_effort`：
```json
{
  "model": "claude-sonnet-4.5",
  "messages": [{"role": "user", "content": "推理一下..."}],
  "reasoning_effort": "high"
}
```
返回的每个 chunk 里 `delta.reasoning_content` 是思考过程，`delta.content` 是最终答案。

**Anthropic 风格**：用 `thinking`：
```json
{
  "model": "claude-sonnet-4.5",
  "max_tokens": 1024,
  "messages": [{"role": "user", "content": "推理一下..."}],
  "thinking": {"type": "enabled", "budget_tokens": 8000}
}
```
返回流里会先看到 `content_block_start: thinking` + `thinking_delta`，然后 `content_block_start: text` + `text_delta`。

### 工具调用

**OpenAI 风格**：
```json
{
  "model": "claude-sonnet-4.5",
  "messages": [{"role": "user", "content": "What's the weather in Paris?"}],
  "tools": [{
    "type": "function",
    "function": {
      "name": "get_weather",
      "description": "Get current weather",
      "parameters": {
        "type": "object",
        "properties": {"city": {"type": "string"}},
        "required": ["city"]
      }
    }
  }]
}
```

注意：
- 工具名必须 ≤ 64 字符
- 不要在 schema 里写 `additionalProperties`
- 不要在 schema 里写空的 `required: []`

如果违反，gateway 会返回 400 + 用户友好的错误信息。

### 多模态（图片输入）

OpenAI 风格（data URL）：
```json
{
  "messages": [{
    "role": "user",
    "content": [
      {"type": "text", "text": "描述这张图"},
      {"type": "image_url", "image_url": {"url": "data:image/jpeg;base64,/9j/..."}}
    ]
  }]
}
```

Anthropic 风格：
```json
{
  "messages": [{
    "role": "user",
    "content": [
      {"type": "text", "text": "描述这张图"},
      {"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": "/9j/..."}}
    ]
  }]
}
```

### VPN / SOCKS5 代理（中国用户必备）

如果你在大陆访问 AWS 服务受限，配置代理：

```bash
# .env
VPN_PROXY_URL=http://127.0.0.1:7890         # HTTP 代理
# 或
VPN_PROXY_URL=socks5://127.0.0.1:1080       # SOCKS5
# 或带认证
VPN_PROXY_URL=http://user:pass@proxy.corp:8080
```

代理会同时用于 token 刷新和 Kiro API 调用。

### 调整僵尸连接超时

如果你的网络环境不稳定，调小首 token 超时让重试更快触发：

当前 Rust 版本的超时是**硬编码**的（15s 首 token、3 次重试、60s 流式 read）。要修改需要改 `src/http/client.rs` 顶部的常量：

```rust
const FIRST_TOKEN_TIMEOUT_SECS: u64 = 15;       // 首字节等待秒数
const FIRST_TOKEN_MAX_RETRIES: u32 = 3;         // 重试次数
const STREAMING_READ_TIMEOUT_SECS: u64 = 60;    // 块间隔超时
```

后续版本会改成环境变量驱动。

## 第 5 步：作为 systemd 服务运行

```ini
# /etc/systemd/system/kiro-gateway.service
[Unit]
Description=Kiro Gateway
After=network.target

[Service]
Type=simple
User=youruser
WorkingDirectory=/home/youruser/kiro-gateway
EnvironmentFile=/home/youruser/kiro-gateway/.env
ExecStart=/home/youruser/kiro-gateway/target/release/kiro-gateway
Restart=on-failure
RestartSec=5

[Install]
WantedBy=multi-user.target
```

启用：
```bash
sudo systemctl enable --now kiro-gateway
sudo systemctl status kiro-gateway
journalctl -u kiro-gateway -f
```

## 第 6 步：故障排查

### 启动失败：`Failed to load configuration: missing field PROXY_API_KEY`
`.env` 文件没读到。检查：
1. `.env` 在工作目录下
2. 至少包含 `PROXY_API_KEY=xxx`

### 启动失败：`No authentication method configured`
没设凭证。三选一：
- `KIRO_CREDS_FILE=/path/to/kiro-auth-token.json`
- `REFRESH_TOKEN=eyJ...`
- `KIRO_CLI_DB_FILE=/path/to/data.sqlite3`（**当前未实现，会报错**）

### 401 Unauthorized
- 检查请求头有 `Authorization: Bearer <PROXY_API_KEY>`（OpenAI 风格）
- 或 `x-api-key: <PROXY_API_KEY>`（Anthropic 风格）
- 检查值与 `.env` 里 `PROXY_API_KEY` 完全一致

### Token refresh failed: 401 Bad credentials
你的 refresh token 已过期或无效：
1. 用 Kiro Desktop App 重新登录
2. 拿新的凭证文件路径替换 `KIRO_CREDS_FILE`
3. 重启 gateway

### Improperly formed request (400 from Kiro)
你的请求触发了 Kiro 的"魔幻验证"。常见原因：
- 工具名超过 64 字符 → 改短
- JSON Schema 含 `additionalProperties` → 现在 gateway 会自动清理，但如果还在出现，说明嵌套层级 gateway 漏过了
- 消息角色不交替 → gateway 会自动插入合成消息，但如果你手动构造了畸形对话，可能仍然失败

启用 tracing 输出 payload 验证：
```bash
RUST_LOG=kiro_gateway=debug ./target/release/kiro-gateway
```

### 客户端长时间无响应（僵尸连接）
- 等待 15s（首 token 超时）
- 看 gateway 日志有没有 `First token timeout - upstream did not respond`
- 检查网络 / VPN
- 客户端应该会自动重试

### 编译失败：`The system library openssl required by crate openssl-sys was not found`
```bash
# Ubuntu/Debian
sudo apt install libssl-dev pkg-config

# macOS
brew install openssl pkg-config

# Fedora
sudo dnf install openssl-devel pkg-config
```

### 编译失败：找不到 `reqwest` 的 features
确认 `Cargo.toml` 里：
```toml
reqwest = { version = "0.11", features = ["json", "stream", "socks"] }
```

### 流式响应卡在中间
- 上游 Kiro 出问题（不是 gateway 的锅）
- 检查 `STREAMING_READ_TIMEOUT` 是否够用
- 看 gateway 日志的 `Stream error`

## 第 7 步：性能调优

### 推荐生产配置

`.env`：
```bash
PROXY_API_KEY=<32-character-random-secret>
KIRO_CREDS_FILE=/etc/kiro/auth.json
KIRO_REGION=us-east-1
HOST=127.0.0.1   # 仅本地，前面套 nginx 做 TLS
PORT=8000
```

`nginx.conf`（TLS termination）：
```nginx
server {
    listen 443 ssl http2;
    server_name kiro.yourdomain.com;
    ssl_certificate /etc/letsencrypt/live/kiro.yourdomain.com/fullchain.pem;
    ssl_certificate_key /etc/letsencrypt/live/kiro.yourdomain.com/privkey.pem;

    location / {
        proxy_pass http://127.0.0.1:8000;
        proxy_http_version 1.1;
        proxy_buffering off;            # 关键：流式不能缓冲
        proxy_read_timeout 300s;
        proxy_send_timeout 300s;
        proxy_set_header Host $host;
        proxy_set_header X-Real-IP $remote_addr;
    }
}
```

### 资源占用参考

闲置（无请求）：
- 内存：~10 MB
- CPU：< 0.1%

每个并发请求峰值：
- 内存：~5 MB（buffer + serde 结构）
- 持续时间：与 Kiro 上游响应耗时一致

预期容量：单进程能稳定承载 **100+ 并发流式请求**（受限于 Kiro 上游而非 gateway）。

## 第 8 步：开发调试

### 启用详细日志

```bash
RUST_LOG=kiro_gateway=debug,tower_http=debug ./target/release/kiro-gateway
```

### 用 mock server 离线测试

```bash
# 终端 1：启动 mock
python3 tests/mock_kiro_server.py 9999

# 终端 2：启动 gateway 指向 mock
KIRO_API_BASE_URL=http://127.0.0.1:9999 \
KIRO_AUTH_BASE_URL=http://127.0.0.1:9999 \
PROXY_API_KEY=test-key REFRESH_TOKEN=dummy \
cargo run

# 终端 3：发请求
curl http://localhost:8000/v1/chat/completions \
  -H "Authorization: Bearer test-key" \
  -H "Content-Type: application/json" \
  -d '{"model":"claude-sonnet-4.5","messages":[{"role":"user","content":"hi"}]}'
```

### 跑全部测试

```bash
cargo test --bin kiro-gateway
# 应该看到 "test result: ok. 52 passed"
```

## 第 9 步：升级到新版本

```bash
cd kiro-gateway
git pull
cargo build --release
sudo systemctl restart kiro-gateway
```

凭证文件路径不变的话不需要重新配置。

## 不支持的功能（明确告知）

下列功能 Python 版本有，**Rust 版本暂未实现**：

| 功能 | 影响 | 替代方案 |
|------|------|---------|
| kiro-cli SQLite 凭证 | 无法用 `KIRO_CLI_DB_FILE` | 改用 Kiro Desktop 凭证文件 |
| Debug 日志写文件 | 无法看历史请求/响应 | 用 `RUST_LOG=debug` 输出到 stderr |
| 多账号系统 | 无法负载均衡多个 Kiro 账号 | 跑多个 gateway 实例 + nginx upstream |
| 截断恢复 | 工具调用 JSON 被切断时不会通知模型 | 使用更大上下文窗口 |
| Tokenizer | `prompt_tokens` 始终为 0 | 不影响功能，仅影响 usage 字段 |
| MCP web_search | 无法用内置 web 搜索工具 | 自行配置外部 MCP 工具 |
| 长工具描述外移 | 描述很长的工具可能被拒 | 缩短工具描述 |

如果上述功能对你重要，请使用 Python 版本。

## FAQ

**Q: 跟 Python 版本性能差多少？**
A: 启动速度快 5-10x（无 Python runtime），内存占用低 5-7x，请求延迟差距很小（瓶颈在 Kiro 上游）。

**Q: 能 Docker 化吗？**
A: 当前没提供 Dockerfile（待补）。手动写很简单：
```dockerfile
FROM rust:1.75 as builder
WORKDIR /app
COPY . .
RUN cargo build --release

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y libssl3 ca-certificates && rm -rf /var/lib/apt/lists/*
COPY --from=builder /app/target/release/kiro-gateway /usr/local/bin/
CMD ["kiro-gateway"]
```

**Q: 支持 Windows 吗？**
A: 理论支持（Rust 跨平台），但未测试。OpenSSL 依赖在 Windows 上比较麻烦，可能要改用 rustls。

**Q: 能直接用 Python 版本的 .env 吗？**
A: 大部分变量名相同，但下列不支持：
- `DEBUG_MODE`、`AUTO_TRIM_PAYLOAD`、`ACCOUNT_SYSTEM`、`TRUNCATION_RECOVERY` 等附加功能开关
- `FIRST_TOKEN_TIMEOUT`、`FIRST_TOKEN_MAX_RETRIES` 当前是硬编码

**Q: 流式响应里看到 `delta.reasoning_content` 客户端会报错吗？**
A: 标准 OpenAI 客户端会忽略未知字段，不会报错。但不是所有客户端都正确解析它（OpenAI 官方 SDK 会，部分第三方实现不会）。

**Q: 怎么彻底关闭扩展思考？**
A: 不传 `reasoning_effort`（OpenAI）/ `thinking`（Anthropic）即可。Kiro 模型默认不输出 `<thinking>` 标签。

## 进阶阅读

- [复刻思路 (rust-replication-journey.md)](rust-replication-journey.md) — 为什么这么实现
- [开发交接 (rust-handoff.md)](rust-handoff.md) — 想改代码的人必读
- [Kiro API 协议 (kiro-api-protocol.md)](kiro-api-protocol.md) — 上游协议细节

## 反馈与贡献

- Bug：开 GitHub issue，附上 `RUST_LOG=debug` 的完整日志和复现步骤
- Feature：先看 `rust-handoff.md` 的"已知技术债"列表，避免重复
- PR：跑过 `cargo test` + mock 端到端测试再提交
