# Kiro Gateway 开发文档：架构与中转原理

## 背景

Kiro Gateway 是一个针对 Kiro（Amazon Q Developer / AWS CodeWhisperer）API 的反向代理网关。Kiro 使用私有的 AWS 专有协议，与业界通用的 OpenAI / Anthropic API 格式完全不同。本项目通过逆向工程，将标准 API 格式透明转换为 Kiro 私有格式，使任何支持 OpenAI 或 Anthropic 协议的客户端（Claude Code、Cursor、Cline、LangChain 等）都能直接调用 Kiro 的 Claude 模型。

**核心价值：**
- 免费使用 Kiro 订阅中的 Claude 模型（Sonnet 4.5、Haiku 4.5 等）
- 无需修改现有工具，直接替换 `base_url` 即可接入
- 支持流式输出、工具调用、图片、扩展思考等完整功能

---

## 整体架构

```
客户端 (OpenAI/Anthropic 格式)
        │
        ▼
┌─────────────────────────────────────────────────────┐
│                   Kiro Gateway                       │
│                                                      │
│  ┌──────────┐   ┌──────────────┐   ┌─────────────┐  │
│  │  Routes  │──▶│  Converters  │──▶│ HTTP Client │  │
│  │  Layer   │   │    Layer     │   │  (KiroHTTP) │  │
│  └──────────┘   └──────────────┘   └──────┬──────┘  │
│       ▲                                   │         │
│       │         ┌──────────────┐          │         │
│       └─────────│  Streaming   │◀─────────┘         │
│                 │    Layer     │                     │
│                 └──────────────┘                     │
└─────────────────────────────────────────────────────┘
        │
        ▼
Kiro API (q.{region}.amazonaws.com)
```

### 分层说明

| 层 | 模块 | 职责 |
|---|---|---|
| Routes | `routes_openai.py`, `routes_anthropic.py` | 接收请求、验证 API Key、调度 |
| Converters | `converters_core.py`, `converters_openai.py`, `converters_anthropic.py` | 格式转换（OpenAI/Anthropic → Kiro） |
| HTTP Client | `http_client.py` | 发送请求、重试、Token 刷新 |
| Streaming | `streaming_core.py`, `streaming_openai.py`, `streaming_anthropic.py` | 解析 AWS SSE 流、转换为标准格式 |
| Auth | `auth.py` | Token 生命周期管理 |
| Parsers | `parsers.py` | AWS Event Stream 二进制解析 |

---

## 请求完整流程

### 1. 接收与验证（Routes Layer）

```
POST /v1/chat/completions
Authorization: Bearer {PROXY_API_KEY}
```

路由层（`routes_openai.py`）：
1. 验证 `Authorization: Bearer {PROXY_API_KEY}` 头
2. 用 Pydantic 模型（`ChatCompletionRequest`）解析并校验请求体
3. 生成唯一 `conversation_id`（UUID）
4. 获取当前有效的 Kiro access token（通过 `KiroAuthManager`）
5. 调用 converter 构建 Kiro payload
6. 通过 `KiroHttpClient` 发送请求
7. 根据 `stream` 参数决定返回流式或非流式响应

### 2. 格式转换（Converters Layer）

**统一中间格式（UnifiedMessage）：**

```python
@dataclass
class UnifiedMessage:
    role: str                                    # "user" | "assistant"
    content: Any                                 # 文本或内容块列表
    tool_calls: Optional[List[Dict]]             # 工具调用（assistant）
    tool_results: Optional[List[Dict]]           # 工具结果（user）
    images: Optional[List[Dict]]                 # 图片列表
```

转换流程：
```
OpenAI ChatMessage  ──▶  UnifiedMessage  ──▶  Kiro payload
Anthropic Message   ──▶  UnifiedMessage  ──▶  Kiro payload
```

**消息预处理管道（`build_kiro_payload` 内部）：**

```
原始消息列表
    │
    ├─ strip_all_tool_content()          # 无工具定义时，将工具内容转为文本
    ├─ ensure_assistant_before_tool_results()  # 确保 tool_results 前有 assistant 消息
    ├─ merge_adjacent_messages()         # 合并相邻同角色消息
    ├─ ensure_first_message_is_user()    # 确保首条消息为 user
    ├─ normalize_message_roles()         # 未知角色归一化为 user
    └─ ensure_alternating_roles()        # 插入合成 assistant 消息保证交替
```

### 3. 构建 Kiro Payload

Kiro API 使用 `conversationState` 结构，与 OpenAI 的 `messages` 数组完全不同：

```json
{
  "conversationState": {
    "chatTriggerType": "MANUAL",
    "conversationId": "uuid-v4",
    "currentMessage": {
      "userInputMessage": {
        "content": "用户当前消息",
        "modelId": "claude-sonnet-4.5",
        "origin": "AI_EDITOR",
        "images": [...],
        "userInputMessageContext": {
          "tools": [...],
          "toolResults": [...]
        }
      }
    },
    "history": [
      {
        "userInputMessage": {
          "content": "历史用户消息",
          "modelId": "claude-sonnet-4.5",
          "origin": "AI_EDITOR"
        }
      },
      {
        "assistantResponseMessage": {
          "content": "历史助手回复",
          "toolUses": [...]
        }
      }
    ]
  },
  "profileArn": "arn:aws:codewhisperer:us-east-1:..."
}
```

**关键设计：**
- `history` = 除最后一条外的所有消息（交替 user/assistant）
- `currentMessage` = 最后一条用户消息
- 系统提示注入到 history 第一条 user 消息（或 currentMessage）的 content 前缀
- 图片放在 `userInputMessage.images`，**不是** `userInputMessageContext.images`

### 4. 发送请求（HTTP Client）

```
POST https://q.{region}.amazonaws.com/generateAssistantResponse
Authorization: Bearer {access_token}
x-amzn-codewhisperer-optout: true
Content-Type: application/json
```

`KiroHttpClient` 自动处理：
- **403**：刷新 token 后重试
- **429**：指数退避重试
- **5xx**：指数退避重试
- **超时**：指数退避重试

### 5. 解析响应流（Streaming Layer）

Kiro API 返回 **AWS Event Stream** 二进制格式（非标准 SSE）：

```
[4字节总长度][4字节头部长度][4字节CRC][头部字段][消息体JSON][4字节CRC]
```

`AwsEventStreamParser`（`parsers.py`）解析二进制帧，提取 JSON 事件：

```json
// 内容事件
{"content": "Hello, world!"}

// 用量事件  
{"inputTokens": 100, "outputTokens": 50}

// 上下文用量
{"contextWindowPercentage": 45.2}
```

`parse_kiro_stream()`（`streaming_core.py`）将原始事件转为统一 `KiroEvent`：

```python
@dataclass
class KiroEvent:
    type: str              # "content" | "thinking" | "tool_use" | "usage" | "context_usage"
    content: Optional[str]
    thinking_content: Optional[str]
    tool_use: Optional[Dict]
    usage: Optional[Dict]
    context_usage_percentage: Optional[float]
```

### 6. 转换为标准格式输出

**OpenAI 流式格式（`streaming_openai.py`）：**

```
data: {"id":"chatcmpl-xxx","object":"chat.completion.chunk","choices":[{"delta":{"content":"Hello"}}]}

data: [DONE]
```

**Anthropic 流式格式（`streaming_anthropic.py`）：**

```
event: content_block_delta
data: {"type":"content_block_delta","delta":{"type":"text_delta","text":"Hello"}}

event: message_stop
data: {"type":"message_stop"}
```

---

## 认证机制

`KiroAuthManager` 支持 4 种认证方式，自动检测：

| 方式 | 配置 | 刷新端点 |
|---|---|---|
| JSON 文件（Kiro IDE） | `KIRO_CREDS_FILE` | `prod.{region}.auth.desktop.kiro.dev/refreshToken` |
| 环境变量 | `REFRESH_TOKEN` | 同上 |
| SQLite（kiro-cli） | `KIRO_CLI_DB_FILE` | `oidc.{region}.amazonaws.com/token`（AWS SSO） |
| AWS SSO JSON | `KIRO_CREDS_FILE`（含 clientId/clientSecret） | `oidc.{region}.amazonaws.com/token` |

**自动检测逻辑：**
- 凭证文件中有 `clientId` + `clientSecret` → `AWS_SSO_OIDC` 模式
- 否则 → `KIRO_DESKTOP` 模式

**Token 刷新策略：**
- 过期前 10 分钟（`TOKEN_REFRESH_THRESHOLD=600s`）自动刷新
- 使用 `asyncio.Lock` 防止并发重复刷新
- 刷新后自动写回凭证文件（SQLite 只读模式除外）

---

## 关键转换细节

### 系统提示处理

Kiro API 没有独立的 system 字段，系统提示通过注入到第一条 user 消息实现：

```python
# 有 history 时：注入到 history[0].userInputMessage.content 前缀
first_msg.content = f"{system_prompt}\n\n{original_content}"

# 无 history 时：注入到 currentMessage.content 前缀
current_content = f"{system_prompt}\n\n{current_content}"
```

### 工具调用格式转换

**OpenAI → Kiro：**
```json
// OpenAI 输入
{"type": "function", "function": {"name": "get_weather", "arguments": "{\"city\": \"Beijing\"}"}}

// Kiro 格式（toolSpecification）
{"toolSpecification": {"name": "get_weather", "description": "...", "inputSchema": {"json": {...}}}}
```

**Kiro 工具结果 → OpenAI：**
```json
// Kiro 格式
{"content": [{"text": "晴天，25°C"}], "status": "success", "toolUseId": "call_xxx"}

// OpenAI 格式
{"role": "tool", "tool_call_id": "call_xxx", "content": "晴天，25°C"}
```

### JSON Schema 清理

Kiro API 不接受以下字段，会返回 "Improperly formed request"：
- `required: []`（空数组）
- `additionalProperties`

`sanitize_json_schema()` 递归清理这些字段。

### 工具名称限制

Kiro API 工具名称最长 **64 字符**，超出时抛出 `ValueError` 并返回用户友好的错误信息。

### 工具描述过长处理

工具描述超过 `TOOL_DESCRIPTION_MAX_LENGTH` 时，完整描述移入系统提示，工具定义中保留引用：
```
[Full documentation in system prompt under '## Tool: tool_name']
```

### 图片格式转换

```json
// OpenAI 输入（data URL）
{"type": "image_url", "image_url": {"url": "data:image/jpeg;base64,/9j/..."}}

// Anthropic 输入
{"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": "/9j/..."}}

// Kiro 格式（放在 userInputMessage.images）
{"format": "jpeg", "source": {"bytes": "/9j/..."}}
```

### 扩展思考（Fake Reasoning）

当 `FAKE_REASONING_ENABLED=true` 时，在最后一条 user 消息前注入特殊标签：

```
<thinking_mode>enabled</thinking_mode>
<max_thinking_length>16000</max_thinking_length>
<thinking_instruction>Think in English...</thinking_instruction>

{原始用户消息}
```

模型返回的 `<thinking>...</thinking>` 块由 `ThinkingParser`（FSM）提取，转换为 OpenAI 的 `reasoning_content` 或 Anthropic 的 `thinking` 内容块。

**OpenAI 触发方式：** `reasoning_effort: "high"` / `"medium"` / `"low"` 等
**Anthropic 触发方式：** `thinking: {"type": "enabled", "budget_tokens": 8000}`

### 消息角色规范化

Kiro API 只接受 `user` / `assistant` 交替排列，网关自动处理：

| 问题 | 处理方式 |
|---|---|
| 首条消息非 user | 插入合成 `user: "(empty)"` |
| 连续同角色消息 | 合并内容 |
| 未知角色（如 `developer`） | 归一化为 `user` |
| 连续 user 消息 | 插入合成 `assistant: "(empty)"` |
| tool_results 前无 assistant | 将 tool_results 转为文本 |

---

## API 端点

| 端点 | 方法 | 说明 |
|---|---|---|
| `/` | GET | 健康检查 |
| `/health` | GET | 详细健康检查 |
| `/v1/models` | GET | 模型列表（需认证） |
| `/v1/chat/completions` | POST | OpenAI 聊天补全（流式/非流式） |
| `/v1/messages` | POST | Anthropic Messages API（流式/非流式） |

**认证头：**
- OpenAI：`Authorization: Bearer {PROXY_API_KEY}`
- Anthropic：`x-api-key: {PROXY_API_KEY}`

---

## 模型解析

4 层解析管道（`model_resolver.py`）：

1. **名称规范化**：`claude-haiku-4-5-20251001` → `claude-haiku-4.5`（破折号转点，去除日期后缀）
2. **动态缓存**：从 `/ListAvailableModels` API 获取的模型列表
3. **隐藏模型**：`config.py` 中 `HIDDEN_MODELS` 手动配置的未文档化模型
4. **透传**：未知模型直接发给 Kiro，由 Kiro 决定是否有效

**原则：网关是代理，不是守门人。**

---

## 关键配置项

| 变量 | 默认值 | 说明 |
|---|---|---|
| `PROXY_API_KEY` | `my-super-secret-password-123` | 网关访问密钥 |
| `KIRO_REGION` | `us-east-1` | AWS 区域 |
| `KIRO_CREDS_FILE` | - | JSON 凭证文件路径 |
| `REFRESH_TOKEN` | - | 直接提供 refresh token |
| `KIRO_CLI_DB_FILE` | - | kiro-cli SQLite 数据库路径 |
| `PROFILE_ARN` | - | AWS CodeWhisperer profile ARN |
| `VPN_PROXY_URL` | - | HTTP/SOCKS5 代理（中国用户） |
| `FAKE_REASONING_ENABLED` | `false` | 启用扩展思考模拟 |
| `FAKE_REASONING_MAX_TOKENS` | `16000` | 思考 token 预算 |
| `DEBUG_MODE` | `off` | 调试日志（`off`/`errors`/`all`） |
| `AUTO_TRIM_PAYLOAD` | `false` | 自动裁剪超大 payload |
| `ACCOUNT_SYSTEM` | `false` | 启用多账号系统 |

---

## 开发注意事项

### 新增 API 端点

1. 在 `models_openai.py` 或 `models_anthropic.py` 定义 Pydantic 模型
2. 在 `routes_*.py` 添加路由
3. 在 `converters_*.py` 添加转换逻辑
4. 在 `streaming_*.py` 添加流式处理
5. **同时实现 OpenAI 和 Anthropic 两侧**，流式和非流式两种模式

### 调试 Kiro API 错误

`"Improperly formed request"` 是 Kiro API 最常见的模糊错误，可能原因：
- 消息角色不交替（user/assistant 未严格交替）
- 工具名称超过 64 字符
- JSON Schema 含 `required: []` 或 `additionalProperties`
- tool_results 前无对应 assistant 消息
- 内容为空字符串（需用 `"(empty)"` 占位）

启用调试日志排查：
```bash
DEBUG_MODE=errors ./target/release/kiro-gateway
# 查看 debug_logs/ 目录下的请求/响应日志
```

### 流式连接泄漏

**必须**为流式请求使用独立的 per-request HTTP client，避免 CLOSE_WAIT 泄漏：

```python
# ✅ 正确
async with httpx.AsyncClient(timeout=timeout) as client:
    async with client.stream("POST", url, json=payload) as response:
        ...

# ❌ 错误：复用 shared client 做流式请求
```

### 测试要求

- 所有测试必须完全隔离网络（`conftest.py` 中的 `block_all_network_calls` fixture）
- 新功能必须同时覆盖 OpenAI + Anthropic，流式 + 非流式
- 测试应覆盖边界条件和错误场景，不只是 happy path

```bash
pytest -v                          # 运行全部测试
pytest tests/unit/ -v              # 仅单元测试
pytest --cov=kiro --cov-report=html  # 覆盖率报告
```
