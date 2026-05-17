# Kiro API 协议文档（逆向工程）

> ⚠️ 本文档基于逆向工程，描述 Kiro（Amazon Q Developer）的私有 API 协议。内容可能随 Kiro 版本更新而变化。

---

## API 端点

### 生成回复

```
POST https://q.{region}.amazonaws.com/generateAssistantResponse
```

支持的区域：`us-east-1`、`eu-central-1`（其他区域可能不可用）

### 列出模型

```
GET https://q.{region}.amazonaws.com/ListAvailableModels
```

### 账号状态与配额查询

```
GET https://q.{region}.amazonaws.com/getUsageLimits
  ?origin=AI_EDITOR
  &profileArn={profile_arn}
  &resourceType=AGENTIC_REQUEST
  &isEmailRequired=true
Authorization: Bearer {access_token}
```

**注意：** 此端点仅适用于 Kiro Desktop Auth（有 profileArn 的账号）。AWS SSO / Builder ID 账号不支持。

**响应示例：**
```json
{
  "userInfo": {
    "email": "user@example.com",
    "userId": "user-123"
  },
  "subscriptionInfo": {
    "subscriptionTitle": "KIRO FREE",
    "type": "Q_DEVELOPER_STANDALONE_FREE"
  },
  "usageBreakdownList": [
    {
      "usageLimitWithPrecision": 50.0,
      "currentUsageWithPrecision": 12.5,
      "freeTrialInfo": {
        "usageLimitWithPrecision": 500.0,
        "currentUsageWithPrecision": 189.24,
        "freeTrialExpiry": 4102444800
      }
    }
  ],
  "nextDateReset": 1772323200
}
```

**封禁检测：** 403 响应表示账号被封禁或暂停，响应体中的 `reason` 字段包含封禁原因：
```json
{"reason": "Account suspended due to policy violation"}
```

kiro-gateway 的 `KiroAuthManager.verify_account_status()` 封装了此端点，返回标准化的状态字典。

---

## 请求头

```http
Authorization: Bearer {access_token}
Content-Type: application/json
x-amzn-codewhisperer-optout: true
```

`x-amzn-codewhisperer-optout: true` 表示不允许 Amazon 使用请求数据训练模型。

---

## 请求体结构

### 完整结构

```json
{
  "conversationState": {
    "chatTriggerType": "MANUAL",
    "conversationId": "550e8400-e29b-41d4-a716-446655440000",
    "currentMessage": {
      "userInputMessage": {
        "content": "当前用户消息文本",
        "modelId": "claude-sonnet-4.5",
        "origin": "AI_EDITOR",
        "images": [
          {
            "format": "jpeg",
            "source": {
              "bytes": "base64编码的图片数据"
            }
          }
        ],
        "userInputMessageContext": {
          "tools": [
            {
              "toolSpecification": {
                "name": "get_weather",
                "description": "获取天气信息",
                "inputSchema": {
                  "json": {
                    "type": "object",
                    "properties": {
                      "city": {"type": "string"}
                    },
                    "required": ["city"]
                  }
                }
              }
            }
          ],
          "toolResults": [
            {
              "content": [{"text": "北京，晴天，25°C"}],
              "status": "success",
              "toolUseId": "call_abc123"
            }
          ]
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
          "toolUses": [
            {
              "name": "get_weather",
              "input": {"city": "Beijing"},
              "toolUseId": "call_abc123"
            }
          ]
        }
      }
    ]
  },
  "profileArn": "arn:aws:codewhisperer:us-east-1:123456789:profile/ABCDEF"
}
```

### 字段说明

#### conversationState

| 字段 | 类型 | 必填 | 说明 |
|---|---|---|---|
| `chatTriggerType` | string | 是 | 固定值 `"MANUAL"` |
| `conversationId` | string | 是 | UUID v4，同一对话保持不变 |
| `currentMessage` | object | 是 | 当前用户消息 |
| `history` | array | 否 | 历史消息（交替 user/assistant） |

#### userInputMessage

| 字段 | 类型 | 必填 | 说明 |
|---|---|---|---|
| `content` | string | 是 | 消息文本，不能为空（用 `"(empty)"` 占位） |
| `modelId` | string | 是 | 模型 ID，如 `"claude-sonnet-4.5"` |
| `origin` | string | 是 | 固定值 `"AI_EDITOR"` |
| `images` | array | 否 | 图片列表（见图片格式） |
| `userInputMessageContext` | object | 否 | 工具定义和工具结果 |

#### assistantResponseMessage

| 字段 | 类型 | 必填 | 说明 |
|---|---|---|---|
| `content` | string | 是 | 助手回复文本，不能为空 |
| `toolUses` | array | 否 | 工具调用列表 |

#### toolSpecification

| 字段 | 类型 | 必填 | 说明 |
|---|---|---|---|
| `name` | string | 是 | 工具名称，**最长 64 字符** |
| `description` | string | 是 | 工具描述，不能为空 |
| `inputSchema.json` | object | 是 | JSON Schema，不支持 `additionalProperties` 和 `required: []` |

#### toolResult

| 字段 | 类型 | 必填 | 说明 |
|---|---|---|---|
| `content` | array | 是 | `[{"text": "结果文本"}]` |
| `status` | string | 是 | `"success"` 或 `"error"` |
| `toolUseId` | string | 是 | 对应 toolUse 的 ID |

#### 图片格式

```json
{
  "format": "jpeg",
  "source": {
    "bytes": "纯 base64 数据（不含 data: 前缀）"
  }
}
```

支持格式：`jpeg`、`png`、`gif`、`webp`

**重要：** 图片放在 `userInputMessage.images`，**不是** `userInputMessageContext.images`。

---

## 响应格式（AWS Event Stream）

Kiro API 返回 AWS Event Stream 二进制格式，不是标准 HTTP SSE。

### 帧结构

```
┌─────────────────────────────────────────────────────────┐
│ 4 bytes: Total byte length (big-endian)                  │
│ 4 bytes: Headers byte length (big-endian)                │
│ 4 bytes: Prelude CRC (CRC32)                             │
│ N bytes: Headers                                         │
│ M bytes: Payload (JSON)                                  │
│ 4 bytes: Message CRC (CRC32)                             │
└─────────────────────────────────────────────────────────┘
```

### 事件类型

#### 内容事件

```json
{
  "content": "Hello, world!"
}
```

#### 工具调用事件

模型可能以两种方式返回工具调用：

**方式一：结构化 JSON（标准）**
```json
{
  "toolUse": {
    "name": "get_weather",
    "input": {"city": "Beijing"},
    "toolUseId": "call_abc123"
  }
}
```

**方式二：文本括号格式（部分模型）**
```
[Called get_weather with args: {"city": "Beijing"}]
```
网关的 `parse_bracket_tool_calls()` 负责解析此格式。

#### 用量事件

```json
{
  "inputTokens": 1234,
  "outputTokens": 567
}
```

#### 上下文用量事件

```json
{
  "contextWindowPercentage": 45.2
}
```

表示当前对话占用了模型上下文窗口的百分比。网关用此计算 prompt tokens：
```
prompt_tokens = (percentage / 100) * max_input_tokens - completion_tokens
```

---

## 认证流程

### Kiro Desktop Auth（Kiro IDE）

**刷新端点：**
```
POST https://prod.{region}.auth.desktop.kiro.dev/refreshToken
Content-Type: application/json

{"refreshToken": "eyJ..."}
```

**响应：**
```json
{
  "accessToken": "eyJ...",
  "refreshToken": "eyJ...",
  "expiresIn": 3600
}
```

### AWS SSO OIDC（kiro-cli）

**刷新端点：**
```
POST https://oidc.{region}.amazonaws.com/token
Content-Type: application/x-www-form-urlencoded

grant_type=refresh_token
&client_id={clientId}
&client_secret={clientSecret}
&refresh_token={refreshToken}
```

**响应：**
```json
{
  "access_token": "eyJ...",
  "refresh_token": "eyJ...",
  "expires_in": 28800
}
```

---

## 已知限制与 Quirks

### 1. "Improperly formed request" 错误

此错误极其模糊，可能由以下任一原因触发：

| 原因 | 解决方案 |
|---|---|
| 消息角色不严格交替 | 网关自动插入合成消息 |
| 工具名称 > 64 字符 | 网关验证并返回友好错误 |
| `required: []`（空数组） | `sanitize_json_schema()` 自动清理 |
| `additionalProperties` 字段 | `sanitize_json_schema()` 自动清理 |
| 工具描述为空 | 网关自动填充占位描述 |
| 内容为空字符串 | 网关自动替换为 `"(empty)"` |
| tool_results 前无 assistant | 网关将 tool_results 转为文本 |
| 首条消息非 user | 网关插入合成 user 消息 |

### 2. 区域限制

- Q API 端点（`q.{region}.amazonaws.com`）仅在特定区域可用
- SSO 区域和 API 区域可能不同（网关自动从凭证中检测）
- 中国大陆无法直接访问，需配置 `VPN_PROXY_URL`

### 3. profileArn 的必要性

- Kiro IDE 用户：需要 `profileArn`（从凭证文件读取）
- AWS SSO / Builder ID 用户：**不需要** `profileArn`，传入会被忽略

### 4. conversationId 的作用

Kiro API 使用 `conversationId` 跟踪对话状态。网关为每个请求生成新的 UUID，不复用（无服务端状态依赖）。

### 5. 模型 ID 格式

Kiro API 使用点号分隔版本号：`claude-sonnet-4.5`（不是 `claude-sonnet-4-5`）。
网关的 `normalize_model_name()` 自动处理格式转换。
