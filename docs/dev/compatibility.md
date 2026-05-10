# 生态兼容性分析

本文档分析 Kiro Gateway 与主流 AI 编程工具的兼容性，包括接入方式、已知问题和解决方案。

---

## Anthropic 官方规范对比

### 流式格式合规性

| 规范要求 | 当前实现 | 状态 |
|---|---|---|
| `message_start` 事件 | ✅ 已实现 | 合规 |
| `content_block_start` 事件 | ✅ 已实现 | 合规 |
| `content_block_delta` 事件（text_delta） | ✅ 已实现 | 合规 |
| `content_block_delta` 事件（input_json_delta） | ✅ 已实现 | 合规 |
| `content_block_delta` 事件（thinking_delta） | ✅ 已实现 | 合规 |
| `content_block_stop` 事件 | ✅ 已实现 | 合规 |
| `message_delta` 事件（含 stop_reason） | ✅ 已实现 | 合规 |
| `message_stop` 事件 | ✅ 已实现 | 合规 |
| `ping` 事件 | ❌ 未实现 | 轻微偏差（客户端应忽略缺失） |
| `error` 事件 | ✅ 已实现 | 合规 |
| `message_start.usage.output_tokens` 应为 1 | ⚠️ 当前为 0 | 轻微偏差 |
| thinking 块的 `signature_delta` 事件 | ⚠️ 未发送独立事件 | 轻微偏差（signature 在 content_block_start 中） |
| `message_delta.usage` 为累计值 | ✅ 已实现 | 合规 |

### 非流式格式合规性

| 规范要求 | 当前实现 | 状态 |
|---|---|---|
| `id`、`type`、`role`、`model` 字段 | ✅ 已实现 | 合规 |
| `content` 数组（text/thinking/tool_use 块） | ✅ 已实现 | 合规 |
| `stop_reason`（end_turn/tool_use/max_tokens） | ✅ 已实现 | 合规 |
| `usage.input_tokens` + `output_tokens` | ✅ 已实现 | 合规 |
| `usage.cache_read_input_tokens` | ✅ 透传（如有） | 合规 |
| `usage.cache_creation_input_tokens` | ✅ 透传（如有） | 合规 |

### 请求格式支持

| 功能 | 支持状态 | 说明 |
|---|---|---|
| `system` 字符串 | ✅ | 标准系统提示 |
| `system` 内容块列表（prompt caching） | ✅ | 提取文本，忽略 cache_control |
| `thinking` 参数 | ✅ | `{"type":"enabled","budget_tokens":N}` |
| `tools` 用户自定义工具 | ✅ | 完整支持 |
| `tools` server-side 工具（web_search_20250305） | ✅ | Path A 路由到 MCP API |
| `tool_choice` | ✅ 接受 | 不传递给 Kiro（Kiro 不支持） |
| `temperature`、`top_p`、`top_k` | ✅ 接受 | 不传递给 Kiro（Kiro 不支持） |
| `stop_sequences` | ✅ 接受 | 不传递给 Kiro |
| `max_tokens` | ✅ 接受 | 不传递给 Kiro（Kiro 自行决定） |
| `metadata` | ✅ 接受忽略 | 不传递 |
| `anthropic-version` 头 | ✅ 接受忽略 | 记录日志 |
| `x-api-key` 认证 | ✅ | Anthropic 原生认证方式 |
| `Authorization: Bearer` 认证 | ✅ | 兼容 OpenAI 风格 |

---

## Claude Code

**接入方式：**
```bash
ANTHROPIC_BASE_URL=http://localhost:8000 claude
```

**兼容性：** ✅ 完全兼容

| 功能 | 状态 | 说明 |
|---|---|---|
| 基础对话 | ✅ | 完全正常 |
| 工具调用（bash、read_file 等） | ✅ | 完全正常 |
| 流式输出 | ✅ | 完全正常 |
| 扩展思考（`--thinking`） | ✅ | 需启用 `FAKE_REASONING_ENABLED=true` |
| `count_tokens` 端点 | ✅ | 用于对话压缩决策 |
| `ToolReferenceContentBlock`（v2.1.69+） | ✅ | 模型接受并忽略 |
| 图片输入 | ✅ | 完全正常 |
| 多轮工具调用 | ✅ | 完全正常 |

**已知注意事项：**
- Claude Code 会频繁调用 `count_tokens`，当前使用 tiktoken 估算（精度 ~85-90%），可能导致压缩时机略有偏差，但不影响功能。

---

## OpenCode

**接入方式（Anthropic provider）：**

```json
// opencode.json
{
  "$schema": "https://opencode.ai/config.json",
  "provider": {
    "anthropic": {
      "options": {
        "baseURL": "http://localhost:8000"
      }
    }
  }
}
```

然后通过 `/connect` 命令设置 API Key（即 `PROXY_API_KEY`）。

**接入方式（OpenAI-compatible provider）：**

```json
// opencode.json
{
  "$schema": "https://opencode.ai/config.json",
  "provider": {
    "kiro-gateway": {
      "npm": "@ai-sdk/openai-compatible",
      "name": "Kiro Gateway",
      "options": {
        "baseURL": "http://localhost:8000/v1",
        "apiKey": "my-super-secret-password-123"
      },
      "models": {
        "claude-sonnet-4.5": {
          "name": "Claude Sonnet 4.5",
          "limit": {"context": 200000, "output": 65536}
        },
        "claude-haiku-4.5": {
          "name": "Claude Haiku 4.5",
          "limit": {"context": 200000, "output": 65536}
        }
      }
    }
  }
}
```

**兼容性：** ✅ 兼容（推荐使用 OpenAI-compatible 方式）

| 功能 | Anthropic provider | OpenAI-compatible provider |
|---|---|---|
| 基础对话 | ✅ | ✅ |
| 工具调用 | ✅ | ✅ |
| 流式输出 | ✅ | ✅ |
| 扩展思考 | ✅（需配置） | ✅（reasoning_effort） |
| 模型列表 | 需手动配置 | 自动从 `/v1/models` 获取 |

**推荐使用 OpenAI-compatible 方式**，因为：
1. 可以自动获取模型列表
2. 不依赖 Anthropic SDK 的严格格式验证
3. 配置更灵活

---

## Cursor

**接入方式：**
在 Cursor 设置中配置 OpenAI-compatible 端点：
- Base URL: `http://localhost:8000/v1`
- API Key: `{PROXY_API_KEY}`
- Model: `claude-sonnet-4.5`

**兼容性：** ✅ 完全兼容

| 功能 | 状态 | 说明 |
|---|---|---|
| 基础对话 | ✅ | 完全正常 |
| 工具调用（Flat format） | ✅ | 支持 Cursor 的扁平工具格式 |
| 流式输出 | ✅ | 完全正常 |
| 图片输入 | ✅ | 完全正常 |

**Cursor 特殊格式支持：**

Cursor 使用扁平工具格式（不含 `function` 嵌套）：
```json
{
  "type": "function",
  "name": "read_file",
  "description": "Read a file",
  "input_schema": {"type": "object", "properties": {...}}
}
```
网关的 `convert_openai_tools_to_unified()` 自动识别并处理此格式。

---

## Cline / Roo Code / Kilo Code

**接入方式：** 配置 OpenAI-compatible 或 Anthropic 端点（同上）

**兼容性：** ✅ 完全兼容

| 功能 | 状态 | 说明 |
|---|---|---|
| 基础对话 | ✅ | 完全正常 |
| 工具调用 | ✅ | 完全正常 |
| 流式输出 | ✅ | 完全正常 |
| 截断对话历史 | ✅ | 自动处理孤立 tool_results |
| 图片（截图） | ✅ | 完全正常 |

**Cline 特殊行为：**
Cline 有时会发送截断的对话历史（缺少 assistant 消息但有 tool_results）。网关的 `ensure_assistant_before_tool_results()` 自动将孤立的 tool_results 转为文本，避免 Kiro API 报错。

---

## Continue

**接入方式：** 配置 OpenAI-compatible 端点

**兼容性：** ✅ 兼容

---

## LangChain / LlamaIndex

**接入方式：**
```python
from langchain_openai import ChatOpenAI

llm = ChatOpenAI(
    base_url="http://localhost:8000/v1",
    api_key="my-super-secret-password-123",
    model="claude-sonnet-4.5"
)
```

**兼容性：** ✅ 兼容

---

## Anthropic Python SDK

**接入方式：**
```python
import anthropic

client = anthropic.Anthropic(
    api_key="my-super-secret-password-123",
    base_url="http://localhost:8000"
)
```

**兼容性：** ✅ 兼容（有轻微偏差，见下方）

**已知偏差：**

1. **`message_start.usage.output_tokens = 0`**（官方为 1）
   - 影响：SDK 内部累计 token 计数可能偏差 1
   - 严重程度：极低，不影响功能

2. **thinking 块缺少 `signature_delta` 事件**
   - 官方规范：thinking 块在 `content_block_stop` 前应发送一个 `signature_delta` 事件
   - 当前实现：signature 在 `content_block_start` 中提供，不发送独立的 `signature_delta`
   - 影响：Anthropic SDK 的 thinking 验证可能失败（如果 SDK 严格验证签名）
   - 严重程度：低，大多数客户端不验证签名

3. **token 计数精度**
   - 官方：精确计数
   - 当前：tiktoken 估算（~85-90% 精度）
   - 影响：`count_tokens` 端点和 `message_start.usage.input_tokens` 可能有偏差

---

## 已知不兼容项

### 1. 不支持的 Anthropic 功能

| 功能 | 状态 | 原因 |
|---|---|---|
| Prompt caching（实际缓存） | ❌ | Kiro API 不支持，cache_control 被忽略 |
| `stop_sequences` 参数 | ❌ 接受但不生效 | Kiro API 不支持 |
| `temperature`/`top_p`/`top_k` | ❌ 接受但不生效 | Kiro API 不支持 |
| `tool_choice` 强制工具 | ❌ 接受但不生效 | Kiro API 不支持 |
| Batch API | ❌ | 未实现 |
| Files API | ❌ | 未实现 |
| 流式恢复（stream recovery） | ❌ | 未实现 |

### 2. 不支持的 OpenAI 功能

| 功能 | 状态 | 原因 |
|---|---|---|
| `n > 1`（多个候选） | ❌ 接受但只返回 1 个 | Kiro API 不支持 |
| `logprobs` | ❌ 接受但不返回 | Kiro API 不支持 |
| `seed` | ❌ 接受但不生效 | Kiro API 不支持 |
| `presence_penalty`/`frequency_penalty` | ❌ 接受但不生效 | Kiro API 不支持 |
| Embeddings API | ❌ | 未实现 |
| Images API | ❌ | 未实现 |
| Audio API | ❌ | 未实现 |
| Assistants API | ❌ | 未实现 |

---

## 接入配置速查

### Claude Code
```bash
ANTHROPIC_BASE_URL=http://localhost:8000 claude
```

### OpenCode（推荐 OpenAI 方式）
```json
{
  "provider": {
    "kiro": {
      "npm": "@ai-sdk/openai-compatible",
      "name": "Kiro",
      "options": {
        "baseURL": "http://localhost:8000/v1",
        "apiKey": "your-proxy-api-key"
      },
      "models": {
        "claude-sonnet-4.5": {"name": "Claude Sonnet 4.5", "limit": {"context": 200000, "output": 65536}},
        "claude-haiku-4.5": {"name": "Claude Haiku 4.5", "limit": {"context": 200000, "output": 65536}}
      }
    }
  }
}
```

### OpenCode（Anthropic 方式）
```json
{
  "provider": {
    "anthropic": {
      "options": {"baseURL": "http://localhost:8000"}
    }
  }
}
```

### Python OpenAI SDK
```python
from openai import OpenAI
client = OpenAI(base_url="http://localhost:8000/v1", api_key="your-proxy-api-key")
```

### Python Anthropic SDK
```python
import anthropic
client = anthropic.Anthropic(api_key="your-proxy-api-key", base_url="http://localhost:8000")
```

### cURL（OpenAI）
```bash
curl http://localhost:8000/v1/chat/completions \
  -H "Authorization: Bearer your-proxy-api-key" \
  -H "Content-Type: application/json" \
  -d '{"model":"claude-sonnet-4.5","messages":[{"role":"user","content":"Hello"}],"stream":true}'
```

### cURL（Anthropic）
```bash
curl http://localhost:8000/v1/messages \
  -H "x-api-key: your-proxy-api-key" \
  -H "anthropic-version: 2023-06-01" \
  -H "Content-Type: application/json" \
  -d '{"model":"claude-sonnet-4.5","max_tokens":1024,"messages":[{"role":"user","content":"Hello"}]}'
```
