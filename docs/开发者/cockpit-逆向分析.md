# cockpit-tools 的 Kiro 实现分析

项目地址：https://github.com/jlcodes99/cockpit-tools

cockpit-tools 是一个基于 Tauri（Rust + React）的桌面应用，用于管理多个 AI 编程工具的账号（Kiro、Cursor、Windsurf、Cline 等）。其 Kiro 实现部分揭示了 Kiro 认证体系的完整细节，与 kiro-gateway 的逆向工程结论高度吻合，并补充了若干 kiro-gateway 未覆盖的细节。

---

## 项目架构

```
cockpit-tools/
├── src/                          # React 前端（TypeScript）
│   └── services/
│       ├── kiroService.ts        # 前端 Tauri IPC 调用封装
│       └── kiroInstanceService.ts # Kiro IDE 实例管理
└── src-tauri/                    # Rust 后端
    └── src/modules/
        ├── kiro_account.rs       # 账号存储、导入导出、配额管理
        ├── kiro_oauth.rs         # OAuth 登录流程、Token 刷新
        └── kiro_instance.rs      # Kiro IDE 实例注入
```

---

## 认证端点（与 kiro-gateway 对比验证）

cockpit-tools 的 `kiro_oauth.rs` 中硬编码了以下端点，与 kiro-gateway 的实现完全一致：

```rust
// OAuth 授权门户
const KIRO_AUTH_PORTAL_URL: &str = "https://app.kiro.dev/signin";

// OAuth code 换 token（新登录流程）
const KIRO_TOKEN_ENDPOINT: &str = "https://prod.us-east-1.auth.desktop.kiro.dev/oauth/token";

// Token 刷新（Kiro Desktop Auth）
const KIRO_REFRESH_ENDPOINT: &str = "https://prod.us-east-1.auth.desktop.kiro.dev/refreshToken";

// Token 刷新（AWS IAM Identity Center / Enterprise）
const KIRO_AWS_OIDC_TOKEN_ENDPOINT_FMT: &str = "https://oidc.{region}.amazonaws.com/token";

// Q API（generateAssistantResponse、getUsageLimits）
const KIRO_RUNTIME_DEFAULT_ENDPOINT: &str = "https://q.us-east-1.amazonaws.com";
```

**区域映射**（`runtime_endpoint_for_region`）：

| 区域 | 端点 |
|---|---|
| `us-east-1` | `https://q.us-east-1.amazonaws.com` |
| `eu-central-1` | `https://q.eu-central-1.amazonaws.com` |
| `us-gov-east-1` | `https://q-fips.us-gov-east-1.amazonaws.com` |
| `us-gov-west-1` | `https://q-fips.us-gov-west-1.amazonaws.com` |
| `us-iso-east-1` | `https://q.us-iso-east-1.c2s.ic.gov` |
| `us-isob-east-1` | `https://q.us-isob-east-1.sc2s.sgov.gov` |
| `us-isof-south-1` | `https://q.us-isof-south-1.csp.hci.ic.gov` |
| `us-isof-east-1` | `https://q.us-isof-east-1.csp.hci.ic.gov` |

---

## OAuth 登录流程（新发现）

cockpit-tools 实现了完整的 OAuth PKCE 登录流程，这是 kiro-gateway 未覆盖的部分（kiro-gateway 只处理已有 token 的刷新）。

### 流程步骤

```
1. 生成 PKCE 参数
   code_verifier = random_bytes(24) → base64url
   code_challenge = SHA256(code_verifier) → base64url

2. 启动本地回调服务器
   监听端口候选：[3128, 4649, 6588, 8008, 9091, 49153, 50153, 51153, 52153, 53153]
   回调路径：/oauth/callback 或 /signin/callback

3. 构建授权 URL
   https://app.kiro.dev/signin
     ?state={state_token}
     &code_challenge={code_challenge}
     &code_challenge_method=S256
     &redirect_uri=http://localhost:{port}
     &redirect_from=KiroIDE
     [&from_amazon_internal=true]  # 仅 Amazon 内部用户（检测 mwinit 工具）

4. 用户在浏览器完成授权，Kiro 重定向到本地回调
   http://localhost:{port}/oauth/callback
     ?state={state_token}
     &code={auth_code}
     &login_option={google|github|builderid|enterprise|...}
     [&issuer_url=...]
     [&idc_region=...]
     [&client_id=...]

5. 用 code 换 token
   POST https://prod.us-east-1.auth.desktop.kiro.dev/oauth/token
   Content-Type: application/json
   {
     "code": "{auth_code}",
     "code_verifier": "{code_verifier}",
     "redirect_uri": "http://localhost:{port}/oauth/callback?login_option={login_option}"
   }

6. 用 access_token 查询配额
   GET https://q.{region}.amazonaws.com/getUsageLimits
     ?origin=AI_EDITOR
     &profileArn={profile_arn}
     &resourceType=AGENTIC_REQUEST
     &isEmailRequired=true
   Authorization: Bearer {access_token}
```

### 登录方式（login_option）

| 值 | 说明 |
|---|---|
| `google` | Google 账号登录 |
| `github` | GitHub 账号登录 |
| `builderid` | AWS Builder ID（免费个人账号） |
| `enterprise` | 企业 SSO（AWS IAM Identity Center） |
| `external_idp` | 外部 IdP（不支持自动导入） |
| `internal` | Amazon 内部账号 |

---

## Token 刷新逻辑（两种路径）

### 路径选择逻辑（`should_prefer_idc_refresh`）

优先使用 AWS IAM Identity Center OIDC 刷新，当满足以下任一条件时：
- `authMethod == "idc"`
- `provider` 为 `enterprise`、`builderid`、`internal`、`awsidc`、`external_idp`
- `login_provider` 为 `enterprise`、`builderid`、`internal`、`awsidc`
- 同时具备 `idc_region`、`client_id`、`client_secret`

否则使用 Kiro Desktop Auth 刷新。

### 路径 A：Kiro Desktop Auth 刷新

```
POST https://prod.us-east-1.auth.desktop.kiro.dev/refreshToken
Content-Type: application/json

{"refreshToken": "{refresh_token}"}
```

响应：
```json
{
  "accessToken": "eyJ...",
  "refreshToken": "eyJ...",
  "expiresIn": 3600
}
```

### 路径 B：AWS IAM Identity Center OIDC 刷新

```
POST https://oidc.{idc_region}.amazonaws.com/token
Content-Type: application/x-www-form-urlencoded

grant_type=refresh_token
&refresh_token={refresh_token}
&client_id={client_id}
&client_secret={client_secret}
```

响应：
```json
{
  "access_token": "eyJ...",
  "refresh_token": "eyJ...",
  "expires_in": 28800
}
```

### 刷新后的配额查询

刷新 token 后，cockpit-tools 会调用 `getUsageLimits` 接口获取账号配额信息：

```
GET https://q.{region}.amazonaws.com/getUsageLimits
  ?origin=AI_EDITOR
  &profileArn={profile_arn}
  &resourceType=AGENTIC_REQUEST
  &isEmailRequired=true
Authorization: Bearer {access_token}
```

响应中包含：
- `userInfo.email`、`userInfo.userId`：用户信息
- `subscriptionInfo.subscriptionTitle`：套餐名称（如 "KIRO FREE"）
- `subscriptionInfo.type`：套餐类型（如 "Q_DEVELOPER_STANDALONE_FREE"）
- `usageBreakdownList`：用量明细（credits 总量/已用、bonus credits）
- `nextDateReset`：下次重置时间戳

**封禁检测**：如果 `getUsageLimits` 返回 403，响应体中包含 `reason` 字段，cockpit-tools 将账号标记为 `banned` 状态。

---

## 凭证文件格式（本地 Kiro IDE）

cockpit-tools 从以下路径读取 Kiro IDE 的本地凭证：

| 文件 | 路径 |
|---|---|
| auth token | `~/.aws/sso/cache/kiro-auth-token.json` |
| profile | `{Kiro数据目录}/User/globalStorage/kiro.kiroagent/profile.json` |
| usage DB | `{Kiro数据目录}/User/globalStorage/state.vscdb`（SQLite） |

**Kiro 数据目录**：
- macOS：`~/Library/Application Support/Kiro`
- Windows：`%APPDATA%\Kiro`
- Linux：`~/.config/Kiro`

**auth token JSON 格式**（`kiro-auth-token.json`）：

```json
{
  "accessToken": "eyJ...",
  "refreshToken": "eyJ...",
  "expiresAt": "2026-02-19T02:01:47Z",
  "provider": "Github",
  "userId": "user-123",
  "profileArn": "arn:aws:codewhisperer:us-east-1:699475941385:profile/EHGA3GRVQMUK",
  "email": "user@example.com",
  "login_option": "github",
  "tokenType": "Bearer"
}
```

**usage 数据库**：SQLite，表 `ItemTable`，key 为 `kiro.kiroAgent`，value 为 JSON 字符串。

---

## 账号数据模型（KiroAccount）

cockpit-tools 存储的账号字段揭示了 Kiro 账号的完整数据结构：

```rust
struct KiroAccount {
    id: String,                          // 账号唯一 ID（md5 of identity seed）
    email: String,                       // 用户邮箱
    user_id: Option<String>,             // 用户 ID（来自 JWT sub 或 profile）
    login_provider: Option<String>,      // 登录方式（Google/Github/Enterprise 等）
    access_token: String,                // 当前 access token
    refresh_token: Option<String>,       // refresh token
    token_type: Option<String>,          // 通常为 "Bearer"
    expires_at: Option<i64>,             // token 过期时间戳（秒）
    idc_region: Option<String>,          // AWS IAM Identity Center 区域
    issuer_url: Option<String>,          // OIDC issuer URL
    client_id: Option<String>,           // OIDC client ID
    scopes: Option<String>,              // OAuth scopes
    login_hint: Option<String>,          // 登录提示（通常为邮箱）
    plan_name: Option<String>,           // 套餐名称（如 "KIRO FREE"）
    plan_tier: Option<String>,           // 套餐类型
    credits_total: Option<f64>,          // 总 credits
    credits_used: Option<f64>,           // 已用 credits
    bonus_total: Option<f64>,            // 赠送 credits 总量
    bonus_used: Option<f64>,             // 赠送 credits 已用
    usage_reset_at: Option<i64>,         // 配额重置时间戳
    bonus_expire_days: Option<i64>,      // 赠送 credits 剩余天数
    kiro_auth_token_raw: Option<Value>,  // 原始 auth token JSON
    kiro_profile_raw: Option<Value>,     // 原始 profile JSON
    kiro_usage_raw: Option<Value>,       // 原始 usage JSON
    status: Option<String>,              // 账号状态（normal/banned/error）
    status_reason: Option<String>,       // 状态原因
    created_at: i64,                     // 创建时间戳
    last_used: i64,                      // 最后使用时间戳
}
```

---

## profileArn 的来源与格式

profileArn 是调用 Q API 的关键参数，cockpit-tools 从多个位置提取：

```
优先级（高→低）：
1. profile.json 中的 arn / profileArn 字段
2. kiro-auth-token.json 中的 profileArn / profile_arn / arn 字段
3. profile.profile.arn
4. profile.account.arn
```

**格式**：`arn:aws:codewhisperer:{region}:{account_id}:profile/{profile_id}`

**区域提取**：从 profileArn 的第 4 段（`:` 分隔）提取区域，用于确定 Q API 端点。

---

## 与 kiro-gateway 的对比

| 功能 | kiro-gateway | cockpit-tools |
|---|---|---|
| 语言 | Python | Rust |
| 用途 | API 代理（OpenAI/Anthropic → Kiro） | 账号管理桌面工具 |
| Token 刷新 | ✅ 两种路径 | ✅ 两种路径（逻辑相同） |
| OAuth 登录 | ❌ 不需要（用已有 token） | ✅ 完整 PKCE 流程 |
| 配额查询 | ❌ 未实现 | ✅ `getUsageLimits` API |
| 本地文件读取 | ✅ auth token JSON + SQLite | ✅ auth token + profile + SQLite |
| 多账号管理 | ✅ Account System | ✅ 核心功能 |
| 封禁检测 | ❌ 未实现 | ✅ 403 响应解析 |
| 区域支持 | us-east-1, eu-central-1 | 8 个区域（含 gov/iso） |

---

## 对 kiro-gateway 的启示

### 1. 配额查询 API（`getUsageLimits`）

cockpit-tools 揭示了一个 kiro-gateway 未使用的 API：

```
GET https://q.{region}.amazonaws.com/getUsageLimits
  ?origin=AI_EDITOR
  &profileArn={profile_arn}
  &resourceType=AGENTIC_REQUEST
  &isEmailRequired=true
Authorization: Bearer {access_token}
```

可用于：
- 验证 token 是否有效（403 = 封禁或过期）
- 获取账号配额信息（credits 剩余量）
- 获取用户邮箱（用于日志和调试）

### 2. 更多区域支持

cockpit-tools 支持 8 个区域，kiro-gateway 目前只支持 `us-east-1` 和 `eu-central-1`。可参考其区域映射表扩展支持。

### 3. 封禁检测

cockpit-tools 通过解析 `getUsageLimits` 的 403 响应体中的 `reason` 字段检测封禁。kiro-gateway 的 Account System 可以借鉴此逻辑，在 token 刷新时检测账号是否被封禁，避免持续重试。

### 4. `expiresIn` → `expiresAt` 转换

cockpit-tools 的 `ensure_expires_at_from_expires_in` 函数处理了 token 响应中 `expiresIn`（秒数）到 `expiresAt`（RFC3339 时间戳）的转换。kiro-gateway 的 `auth.py` 也有类似逻辑，两者处理方式一致。

### 5. OAuth 登录流程（未来功能）

如果 kiro-gateway 未来需要支持直接登录（而不是依赖已有 token），可参考 cockpit-tools 的 PKCE 流程：
- 端点：`https://prod.us-east-1.auth.desktop.kiro.dev/oauth/token`
- 需要本地 HTTP 服务器接收回调
- 支持 Google、GitHub 登录（不支持 BuilderID/Enterprise 的自动导入）
