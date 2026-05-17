<div align="center">

# 👻 Kiro Gateway

**Kiro API（Amazon Q Developer / AWS CodeWhisperer）代理网关 · Rust 重写版**

由 [@Jwadow](https://github.com/jwadow) 用 ❤️ 开源

[![License: AGPL v3](https://img.shields.io/badge/License-AGPL%20v3-blue.svg)](https://www.gnu.org/licenses/agpl-3.0)
[![Rust 1.75+](https://img.shields.io/badge/rust-1.75+-orange.svg)](https://www.rust-lang.org/)
[![Axum](https://img.shields.io/badge/axum-0.7+-green.svg)](https://github.com/tokio-rs/axum)
[![Tests](https://img.shields.io/badge/tests-126%20passing-brightgreen.svg)](#-验证)

把 Kiro 的 Claude / GLM / DeepSeek / MiniMax / Qwen 等模型，通过 OpenAI 或 Anthropic 兼容协议，接到 **Cursor / Claude Code / Cline / OpenCode / Roo Code / Kilo Code / Continue / OpenAI SDK / LangChain** 等任意工具里。

[模型](#-可用模型) · [功能](#-功能特性) · [快速开始](#-快速开始) · [配置](#-配置) · [中国网络](#-中国大陆网络) · [文档](./docs/README.md)

</div>

---

## 🤖 可用模型

> ⚠️ 实际可用模型取决于你的 Kiro 套餐（免费 / 付费）。网关只代理你 IDE / CLI 当前能拿到的模型清单。下表是 **免费档** 当前常见的模型。
>
> 🔒 Claude Opus 4.5 已于 2026-01-17 从免费档下线，付费档可能仍可用。

| 模型 | 说明 |
|------|------|
| 🚀 **Claude Sonnet 4.5** | 综合性能最均衡。日常编码、写作、通用任务首选 |
| ⚡ **Claude Haiku 4.5** | 极快。适合快问快答、轻量任务、长上下文 chat |
| 📦 **Claude Sonnet 4** | 上一代 Sonnet，仍然稳定可用 |
| 📦 **Claude 3.7 Sonnet** | 旧版本，向后兼容用 |
| 💤 **GLM-5** | 智谱开源 MoE，744B / 40B active，长链条 agent 任务 |
| 🐋 **DeepSeek-V3.2** | 685B / 37B active，编码 + 推理 |
| 🧩 **MiniMax M2.5 / M2.1** | 230B / 10B active，多步规划 |
| 🤖 **Qwen3-Coder-Next** | 阿里 80B / 3B active，编码专精 |

> 💡 **模型名自动识别**：`claude-sonnet-4-5` / `claude-sonnet-4.5` / `claude-sonnet-4-5-20250929` 写哪种都行，网关会归一化。

---

## ✨ 功能特性

| 功能 | 说明 |
|------|------|
| 🔌 OpenAI 兼容 API | `/v1/chat/completions` + `/v1/models`，配 OpenAI SDK / LangChain / Cursor / Cline |
| 🔌 Anthropic 兼容 API | `/v1/messages` + `/v1/messages/count_tokens`，配 Claude Code / Anthropic SDK / OpenCode |
| 📡 完整 SSE 流式 | 流式 + 非流式都覆盖；首字节超时 15s 自动重试 |
| 🛠 工具调用 | function calling + JSON Schema 自动清理（兼容 Kiro 字段限制） |
| 🧠 扩展思考 | `reasoning_effort` / `thinking` 参数，支持 `<thinking>` 块跨 chunk 解析 |
| 👁 视觉输入 | 直接发图片给模型 |
| 🔍 web_search | 内置 MCP 工具 |
| 💾 Prompt Caching | 稳定的 conversation_id 哈希 + 缓存命中率转发 |
| 🌐 VPN / 代理支持 | HTTP / SOCKS5（**国内用户基本必备**，见下方） |
| 🔐 多种认证 | Kiro Desktop JSON / refresh token / kiro-cli SQLite / AWS SSO |
| 🔄 自动重试 | 403 自刷 token、429/5xx 指数退避 |
| 💪 优雅关闭 | SIGTERM 等 in-flight 请求结束再退出 |
| 🪶 资源占用低 | Rust 二进制，Docker 镜像 ~80MB，运行内存 < 64MB |

---

## 🚀 快速开始

> 国内访问 AWS 不稳定？直接跳到 [中国大陆网络](#-中国大陆网络)。

### 前置要求

- **Rust 1.75+**（[安装 rustup](https://rustup.rs/)），或者直接用 Docker
- 以下任一登录态：
  - [Kiro IDE](https://kiro.dev/) 已登录账号
  - [Kiro CLI](https://kiro.dev/cli/) 已 `kiro-cli login`
  - 手上有 Kiro 的 refresh token

### 三种部署方式选一

#### 方式 1：原生二进制（最快、最轻）

```bash
git clone https://github.com/Jwadow/kiro-gateway.git
cd kiro-gateway

cp .env.example .env
# 用编辑器填好 PROXY_API_KEY 和任一种凭证

cargo build --release
./target/release/kiro-gateway

# 换端口
PORT=9000 ./target/release/kiro-gateway
```

#### 方式 2：Docker Compose（推荐生产）

```bash
git clone https://github.com/Jwadow/kiro-gateway.git
cd kiro-gateway
cp .env.example .env
# 填好凭证

docker-compose up -d
docker-compose logs -f
curl http://localhost:8000/health
```

#### 方式 3：Docker Run（已发布镜像）

```bash
docker run -d -p 8000:8000 \
  -e PROXY_API_KEY="your-secret" \
  -e REFRESH_TOKEN="your-refresh-token" \
  --name kiro-gateway \
  ghcr.io/jwadow/kiro-gateway:latest
```

启动后默认监听 `http://localhost:8000`。

---

## ⚙️ 配置

四种认证方式按需选一种，全在 `.env` 里。完整配置项见 [.env.example](./.env.example)。

### 选项 1 · Kiro IDE / Enterprise（JSON 凭证文件）

```env
KIRO_CREDS_FILE="~/.aws/sso/cache/kiro-auth-token.json"
PROXY_API_KEY="my-super-secret-password-123"
```

JSON 内容（IDE 登录后会自动生成在该路径）：

```json
{
  "accessToken": "eyJ...",
  "refreshToken": "eyJ...",
  "expiresAt": "2026-12-31T23:00:00.000Z",
  "profileArn": "arn:aws:codewhisperer:us-east-1:...",
  "region": "us-east-1"
}
```

适用于 **Kiro IDE 标准账号** 和 **企业 SSO 账号**。Token 刷新后会自动写回 JSON 文件，进程重启不丢失。

### 选项 2 · Refresh Token 直填（最简单）

```env
REFRESH_TOKEN="你的 refresh token"
PROXY_API_KEY="my-super-secret-password-123"

# 可选
PROFILE_ARN="arn:aws:codewhisperer:us-east-1:..."
KIRO_REGION="us-east-1"
```

### 选项 3 · AWS SSO（kiro-cli / Builder ID / 企业 SSO）

```env
KIRO_CREDS_FILE="~/.aws/sso/cache/your-sso-cache-file.json"
PROXY_API_KEY="my-super-secret-password-123"
```

JSON 比选项 1 多了 `clientId` 和 `clientSecret`，网关自动识别走 OIDC refresh：

```json
{
  "accessToken": "eyJ...",
  "refreshToken": "eyJ...",
  "expiresAt": "2026-12-31T23:00:00.000Z",
  "region": "us-east-1",
  "clientId": "...",
  "clientSecret": "..."
}
```

> AWS SSO 用户**不需要** `PROFILE_ARN`，填了也会被忽略。

### 选项 4 · kiro-cli SQLite

```env
KIRO_CLI_DB_FILE="~/.local/share/kiro-cli/data.sqlite3"
PROXY_API_KEY="my-super-secret-password-123"
```

| CLI 工具 | 数据库路径 |
|---------|-----------|
| kiro-cli | `~/.local/share/kiro-cli/data.sqlite3` |
| amazon-q-developer-cli | `~/.local/share/amazon-q/data.sqlite3` |

读 `auth_kv` 表里的 `kirocli:odic:token` / `codewhisperer:odic:token`，自动从 `kirocli:odic:device-registration` 拉 client 信息。Token 刷新会原路写回 SQLite。

### 拿凭证

- **Kiro IDE 用户**：登录后 `~/.aws/sso/cache/kiro-auth-token.json` 自动出现，用选项 1 即可
- **Kiro CLI 用户**：`kiro-cli login` 后用选项 3 或 4，**不需要** 手动抠 token
- **手抠 refresh token**（调试场景）：抓包 `prod.us-east-1.auth.desktop.kiro.dev/refreshToken` 的请求体

---

## 🌐 中国大陆网络

> **国内访问 AWS 端点（`us-east-1.amazonaws.com`、`prod.us-east-1.auth.desktop.kiro.dev`）经常不稳定。如果你在国内、企业内网、或公司有强制代理策略，必须配置 `VPN_PROXY_URL`。**

### 配置

把代理地址写进 `.env`：

```env
# Clash / Mihomo / Sing-box 等本地代理（最常见）
VPN_PROXY_URL=http://127.0.0.1:7890

# Shadowsocks / V2Ray SOCKS5
VPN_PROXY_URL=socks5://127.0.0.1:1080

# 公司代理（带认证）
VPN_PROXY_URL=http://username:password@proxy.company.com:8080

# 不写协议默认 http://
VPN_PROXY_URL=192.168.1.100:8080
```

### 支持

- ✅ HTTP / HTTPS / SOCKS5
- ✅ URL 内嵌 username:password 认证
- ✅ Token 刷新 + 上游 API 调用都走代理

### 选哪个代理客户端

国内常见的本地代理（按市占率）：

| 客户端 | 默认端口 | 协议 |
|-------|---------|------|
| Clash / Clash Verge / Mihomo | 7890 | HTTP / SOCKS5 |
| Sing-box | 自配 | HTTP / SOCKS5 |
| V2Ray / V2RayN | 自配 | SOCKS5 / HTTP |
| Shadowsocks | 1080 | SOCKS5 |
| 公司 VPN | 问 IT | HTTP / SOCKS5 |

不需要代理就把 `VPN_PROXY_URL` 留空（默认）。

---

## 📡 API 端点

| 端点 | 方法 | 说明 |
|------|------|------|
| `/` | GET | 健康检查 |
| `/health` | GET | 详细健康检查 |
| `/metrics` | GET | Prometheus 指标（不鉴权，可挂在内网监控） |
| `/v1/models` | GET | 列出当前账号可用模型 |
| `/v1/chat/completions` | POST | OpenAI 兼容 chat completions |
| `/v1/messages` | POST | Anthropic 兼容 messages |
| `/v1/messages/count_tokens` | POST | Anthropic token 估算 |

鉴权：
- OpenAI 路径：`Authorization: Bearer <PROXY_API_KEY>`
- Anthropic 路径：`x-api-key: <PROXY_API_KEY>`（也支持 Bearer）
- `/health` 和 `/metrics` 不需要鉴权

---

## 💡 使用示例

<details>
<summary><b>OpenAI · cURL · 流式</b></summary>

```bash
curl http://localhost:8000/v1/chat/completions \
  -H "Authorization: Bearer my-super-secret-password-123" \
  -H "Content-Type: application/json" \
  -d '{
    "model": "claude-sonnet-4-5",
    "messages": [{"role": "user", "content": "你好"}],
    "stream": true
  }'
```
</details>

<details>
<summary><b>OpenAI · Python SDK</b></summary>

```python
from openai import OpenAI

client = OpenAI(
    base_url="http://localhost:8000/v1",
    api_key="my-super-secret-password-123",
)

response = client.chat.completions.create(
    model="claude-sonnet-4-5",
    messages=[{"role": "user", "content": "用 Rust 写一个快排"}],
    stream=True,
)

for chunk in response:
    if chunk.choices[0].delta.content:
        print(chunk.choices[0].delta.content, end="")
```
</details>

<details>
<summary><b>OpenAI · 工具调用</b></summary>

```bash
curl http://localhost:8000/v1/chat/completions \
  -H "Authorization: Bearer my-super-secret-password-123" \
  -H "Content-Type: application/json" \
  -d '{
    "model": "claude-sonnet-4-5",
    "messages": [{"role": "user", "content": "上海天气"}],
    "tools": [{
      "type": "function",
      "function": {
        "name": "get_weather",
        "description": "查询城市天气",
        "parameters": {
          "type": "object",
          "properties": {"city": {"type": "string"}},
          "required": ["city"]
        }
      }
    }]
  }'
```
</details>

<details>
<summary><b>Anthropic · cURL</b></summary>

```bash
curl http://localhost:8000/v1/messages \
  -H "x-api-key: my-super-secret-password-123" \
  -H "anthropic-version: 2023-06-01" \
  -H "Content-Type: application/json" \
  -d '{
    "model": "claude-sonnet-4-5",
    "max_tokens": 1024,
    "system": "你是一个有帮助的助手",
    "messages": [{"role": "user", "content": "你好"}]
  }'
```
</details>

<details>
<summary><b>Anthropic · Python SDK · 流式</b></summary>

```python
import anthropic

client = anthropic.Anthropic(
    api_key="my-super-secret-password-123",
    base_url="http://localhost:8000",
)

with client.messages.stream(
    model="claude-sonnet-4-5",
    max_tokens=1024,
    messages=[{"role": "user", "content": "用 Rust 实现 LRU 缓存"}],
) as stream:
    for text in stream.text_stream:
        print(text, end="", flush=True)
```
</details>

<details>
<summary><b>LangChain</b></summary>

```python
from langchain_openai import ChatOpenAI

llm = ChatOpenAI(
    base_url="http://localhost:8000/v1",
    api_key="my-super-secret-password-123",
    model="claude-sonnet-4-5",
)
print(llm.invoke("hello").content)
```
</details>

更详细的客户端配置（Cursor、Cline、Claude Code、OpenCode 等）见 [使用指南](./docs/使用者/使用指南.md)。

---

## 🔧 调试与故障排查

调试日志默认 **关闭**。要打开：

```env
# off    禁用（默认，生产环境）
# errors 仅在 4xx / 5xx 时落盘 — 排错首选
# all    每次请求都落盘（开发环境）
DEBUG_MODE=errors
```

启用后日志写到 `debug_logs/`：

| 文件 | 内容 |
|------|------|
| `request_body.json` | 客户端原始请求 |
| `kiro_request_body.json` | 转换后发给 Kiro 的请求 |
| `response_stream_raw.txt` | Kiro 上游原始响应 |
| `response_stream_modified.txt` | 转换后发给客户端的响应 |
| `app_logs.txt` | 该请求对应的应用日志 |
| `error_info.json` | 出错时的详细信息 |

更多排错思路：[使用指南 · 故障排查](./docs/使用者/使用指南.md) · [交接文档 · 紧急排错指南](./docs/交接/Rust总交接.md)。

---

## 📊 监控

`GET /metrics` 端点（**不鉴权**，方便内网 Prometheus / VictoriaMetrics / Grafana Agent 直接抓）输出 Prometheus exposition v0 格式。

### 指标清单

全部带 `kiro_gateway_` 前缀。

| 指标 | 类型 | 标签 | 用途 |
|------|------|------|------|
| `http_requests_total` | counter | route, status_class | 网关入口请求数 |
| `http_request_duration_seconds` | histogram | route | 网关入口耗时（含直方图分位） |
| `first_token_latency_seconds` | histogram | route | 流式接口首字节延迟 |
| `upstream_requests_total` | counter | status_class, mode | 上游 Kiro 调用结果（streaming / non_streaming） |
| `upstream_retries_total` | counter | reason, mode | 上游重试（403 / 429 / 5xx / timeout） |
| `token_refresh_total` | counter | outcome, auth_type | refresh token 成败（按认证方式分） |
| `payload_trim_total` | counter | strategy | 自动截断触发次数（tokens / bytes） |
| `payload_trim_dropped_entries` | counter | strategy | 被截断丢弃的历史条目总数 |

### Prometheus 抓取示例

```yaml
scrape_configs:
  - job_name: kiro-gateway
    scrape_interval: 15s
    static_configs:
      - targets: ['kiro-gateway:8000']
```

### 推荐 Grafana 面板查询

```promql
# 入口请求 QPS（按状态码类）
sum by (status_class) (rate(kiro_gateway_http_requests_total[1m]))

# 流式首字节延迟 p95（按路由）
histogram_quantile(0.95,
  sum by (route, le) (rate(kiro_gateway_first_token_latency_seconds_bucket[5m])))

# 上游重试速率（按原因）
sum by (reason) (rate(kiro_gateway_upstream_retries_total[5m]))

# Token refresh 失败比例（高了说明凭证有问题）
sum(rate(kiro_gateway_token_refresh_total{outcome="failure"}[5m]))
  / sum(rate(kiro_gateway_token_refresh_total[5m]))

# 自动截断每分钟触发次数（高了说明客户端对话过长）
sum by (strategy) (rate(kiro_gateway_payload_trim_total[1m]))
```

### 安全提醒

`/metrics` 不鉴权，**不要直接暴露在公网**。常见做法：
- 只绑内网 IP（`HOST=10.x.x.x` 或 `HOST=127.0.0.1` + 反代）
- 反代层（nginx / traefik）按 IP 白名单
- 容器编排里只让监控网络能访问 8000 端口

---

## ✅ 验证

所有命令都在仓库根目录跑：

```bash
cargo fmt --all -- --check
cargo clippy --bin kiro-gateway --all-targets -- -D warnings
cargo test --bin kiro-gateway        # 期望:126 passed
cargo build --release                # 0 warnings

# Docker
docker build -t kiro-gateway .
docker run -d --name k -p 8000:8000 \
  -e PROXY_API_KEY=test -e REFRESH_TOKEN=dummy kiro-gateway
curl -sf http://localhost:8000/health && echo OK
docker rm -f k
```

---

## 📚 文档

完整文档按角色组织在 [docs/](./docs/README.md)：

- 📖 **使用者** → [docs/使用者/](./docs/使用者/)（快速上手、使用指南、客户端兼容性）
- 🛠 **开发者** → [docs/开发者/](./docs/开发者/)（架构、协议、设计、Rust 重写思路）
- 🔁 **接手维护** → [docs/交接/](./docs/交接/)（总交接、最近会话变更、技术债）

---

## 🤝 贡献

欢迎 PR。开始之前请阅读：

- [CONTRIBUTING.md](./CONTRIBUTING.md) — 流程、代码规范、PR 标准
- [AGENTS.md](./AGENTS.md) — AI 助手 / 开发者协作指南
- [CLA.md](./CLA.md) — 贡献者许可协议（提 PR 即视为同意）

工作流：

```bash
git checkout -b feat/your-feature
cargo test --bin kiro-gateway
cargo clippy --bin kiro-gateway --all-targets -- -D warnings
cargo fmt --all
git commit -m "feat(scope): 描述"
git push origin feat/your-feature
# 然后开 PR
```

CI 强制 `cargo fmt --check` + `cargo clippy -D warnings` + `cargo test`。

---

## 📜 许可证

**[GNU AGPL-3.0](./LICENSE)**

- ✅ 个人和商业使用
- ✅ 修改、分发
- ⚠️ 分发或网络部署时必须开放修改后的源代码
- ⚠️ 修改版本必须沿用 AGPL-3.0

为什么是 AGPL？因为如果你把改过的网关挂在公网给别人用，社区也希望从你的改进里受益。

---

## 💖 支持作者

如果这个项目省了你的时间或预算，可以支持下原作者 [@Jwadow](https://github.com/jwadow)：

- ☕ [一次性赞助](https://app.lava.top/products/b4e34d12-3b6b-49b7-be50-50b6a20ed262/f3ea941f-de73-4ad1-bbb6-f82042ef8132)
- 🪙 加密货币

| 币种 | 网络 | 地址 |
|:----:|:----:|:-----|
| USDT | TRC20 | `TSVtgRc9pkC1UgcbVeijBHjFmpkYHDRu26` |
| BTC | Bitcoin | `12GZqxqpcBsqJ4Vf1YreLqwoMGvzBPgJq6` |
| ETH | Ethereum | `0xc86eab3bba3bbaf4eb5b5fff8586f1460f1fd395` |
| SOL | Solana | `9amykF7KibZmdaw66a1oqYJyi75fRqgdsqnG66AK3jvh` |
| TON | TON | `UQBVh8T1H3GI7gd7b-_PPNnxHYYxptrcCVf3qQk5v41h3QTM` |

---

## ⚠️ 免责声明

本项目与 Amazon Web Services (AWS)、Anthropic、Kiro IDE 均**无任何关联**，未经其认可或赞助。使用风险自担，请遵守上游 API 的服务条款。
