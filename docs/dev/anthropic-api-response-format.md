# Anthropic API 响应格式完整参考

本文档记录 Kiro Gateway 实现的 Anthropic Messages API 响应格式，对照官方规范说明每个字段的含义和当前实现状态。

官方规范参考：https://docs.anthropic.com/en/api/messages-streaming

---

## 非流式响应（POST /v1/messages）

### 完整响应结构

```json
{
  "id": "msg_01XFDUDYJgAACzvnptvVoYEL",
  "type": "message",
  "role": "assistant",
  "content": [
    {
      "type": "thinking",
      "thinking": "Let me think about this...",
      "signature": "sig_abc123def456..."
    },
    {
      "type": "text",
      "text": "Hello! How can I help you today?"
    },
    {
      "type": "tool_use",
      "id": "toolu_01A09q90qw90lq917835lq9",
      "name": "get_weather",
      "input": {"location": "San Francisco, CA"}
    }
  ],
  "model": "claude-sonnet-4.5",
  "stop_reason": "end_turn",
  "stop_sequence": null,
  "usage": {
    "input_tokens": 2095,
    "output_tokens": 503,
    "cache_read_input_tokens": 0,
    "cache_creation_input_tokens": 0
  }
}
```

### 字段说明

| 字段 | 类型 | 说明 |
|---|---|---|
| `id` | string | 消息唯一 ID，格式 `msg_{24位hex}` |
| `type` | string | 固定 `"message"` |
| `role` | string | 固定 `"assistant"` |
| `content` | array | 内容块列表（见下方） |
| `model` | string | 使用的模型名称（原样返回请求中的 model） |
| `stop_reason` | string\|null | 停止原因（见下方） |
| `stop_sequence` | string\|null | 触发停止的序列（当前始终为 null） |
| `usage` | object | Token 用量（见下方） |

### stop_reason 映射

| 值 | 触发条件 |
|---|---|
| `"end_turn"` | 正常完成 |
| `"tool_use"` | 模型调用了工具 |
| `"max_tokens"` | 输出被截断（Kiro API 上下文窗口限制） |
| `"stop_sequence"` | 命中自定义停止序列（当前未实现，不会出现） |

### content 内容块类型

#### text 块
```json
{"type": "text", "text": "Hello!"}
```

#### thinking 块（扩展思考模式）
```json
{
  "type": "thinking",
  "thinking": "Let me reason through this...",
  "signature": "sig_abc123..."
}
```
仅在 `FAKE_REASONING_HANDLING=as_reasoning_content` 且模型返回了思考内容时出现。

#### tool_use 块
```json
{
  "type": "tool_use",
  "id": "toolu_01A09q90qw90lq917835lq9",
  "name": "get_weather",
  "input": {"location": "San Francisco, CA"}
}
```

### usage 字段

```json
{
  "input_tokens": 2095,
  "output_tokens": 503,
  "cache_read_input_tokens": 0,
  "cache_creation_input_tokens": 0
}
```

| 字段 | 来源 | 精度 |
|---|---|---|
| `input_tokens` | tiktoken 估算 + Kiro contextUsagePercentage 修正 | ~85-90% |
| `output_tokens` | tiktoken 精确计数 | ~95% |
| `cache_read_input_tokens` | 从 Kiro 上游透传（如有） | 精确 |
| `cache_creation_input_tokens` | 从 Kiro 上游透传（如有） | 精确 |

---

## 流式响应（POST /v1/messages，stream=true）

### 完整事件序列

```
event: message_start
data: {"type":"message_start","message":{...}}

event: content_block_start
data: {"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}

event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"Let me think..."}}

event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"sig_abc..."}}

event: content_block_stop
data: {"type":"content_block_stop","index":0}

event: content_block_start
data: {"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}

event: content_block_delta
data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Hello!"}}

event: content_block_stop
data: {"type":"content_block_stop","index":1}

event: content_block_start
data: {"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"toolu_01...","name":"get_weather","input":{}}}

event: content_block_delta
data: {"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"{\"location\":\"SF\"}"}}

event: content_block_stop
data: {"type":"content_block_stop","index":2}

event: message_delta
data: {"type":"message_delta","delta":{"stop_reason":"tool_use","stop_sequence":null},"usage":{"output_tokens":89}}

event: message_stop
data: {"type":"message_stop"}
```

### 各事件详解

#### message_start

```json
{
  "type": "message_start",
  "message": {
    "id": "msg_01XFDUDYJgAACzvnptvVoYEL",
    "type": "message",
    "role": "assistant",
    "content": [],
    "model": "claude-sonnet-4.5",
    "stop_reason": null,
    "stop_sequence": null,
    "usage": {
      "input_tokens": 2095,
      "output_tokens": 0
    }
  }
}
```

> **注意**：官方规范中 `output_tokens` 应为 `1`（非 `0`），当前实现为 `0`。这是一个已知的轻微偏差，不影响大多数客户端。

#### content_block_start（文本块）

```json
{
  "type": "content_block_start",
  "index": 0,
  "content_block": {"type": "text", "text": ""}
}
```

#### content_block_start（思考块）

```json
{
  "type": "content_block_start",
  "index": 0,
  "content_block": {
    "type": "thinking",
    "thinking": "",
    "signature": "sig_placeholder_abc123..."
  }
}
```

#### content_block_start（工具调用块）

```json
{
  "type": "content_block_start",
  "index": 1,
  "content_block": {
    "type": "tool_use",
    "id": "toolu_01A09q90qw90lq917835lq9",
    "name": "get_weather",
    "input": {}
  }
}
```

#### content_block_delta（文本增量）

```json
{
  "type": "content_block_delta",
  "index": 0,
  "delta": {"type": "text_delta", "text": "Hello!"}
}
```

#### content_block_delta（思考增量）

```json
{
  "type": "content_block_delta",
  "index": 0,
  "delta": {"type": "thinking_delta", "thinking": "Let me reason..."}
}
```

#### content_block_delta（工具输入增量）

```json
{
  "type": "content_block_delta",
  "index": 1,
  "delta": {
    "type": "input_json_delta",
    "partial_json": "{\"location\": \"San Francisco\"}"
  }
}
```

> **注意**：当前实现一次性发送完整 JSON，而非分块流式发送。官方规范支持分块，但一次性发送完整 JSON 也完全合规。

#### content_block_stop

```json
{"type": "content_block_stop", "index": 0}
```

#### message_delta

```json
{
  "type": "message_delta",
  "delta": {
    "stop_reason": "end_turn",
    "stop_sequence": null
  },
  "usage": {
    "output_tokens": 503
  }
}
```

> **注意**：官方规范中 `message_delta.usage` 的 token 数是累计值（cumulative）。当前实现只包含 `output_tokens`，不包含 `input_tokens`（input_tokens 在 message_start 中已提供）。这与官方规范一致。

#### message_stop

```json
{"type": "message_stop"}
```

### 内容块索引规则

当思考块和文本块同时存在时：
- 索引 0：thinking 块
- 索引 1：text 块
- 索引 2+：tool_use 块（如有）

当只有文本时：
- 索引 0：text 块
- 索引 1+：tool_use 块（如有）

---

## count_tokens 端点（POST /v1/messages/count_tokens）

### 请求

```json
{
  "model": "claude-sonnet-4.5",
  "messages": [{"role": "user", "content": "Hello!"}],
  "system": "You are helpful.",
  "tools": [...]
}
```

### 响应

```json
{"input_tokens": 2095}
```

使用 tiktoken 本地估算，精度约 85-90%。Claude Code 用此端点决定何时触发对话压缩（compaction）。

---

## 错误响应格式

所有错误均使用 Anthropic 标准错误格式：

```json
{
  "type": "error",
  "error": {
    "type": "authentication_error",
    "message": "Invalid or missing API key."
  }
}
```

### 错误类型映射

| HTTP 状态码 | error.type | 触发场景 |
|---|---|---|
| 401 | `authentication_error` | API Key 无效 |
| 400 | `invalid_request_error` | 请求格式错误、工具名超长等 |
| 429 | `rate_limit_error` | Kiro API 限流 |
| 500 | `api_error` | 内部错误 |
| 503 | `api_error` | 所有账号不可用 |

### 流式错误事件

```
event: error
data: {"type":"error","error":{"type":"api_error","message":"Internal error: ..."}}
```
