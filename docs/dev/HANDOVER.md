# 开发交接文档

**日期：** 2026-05-10  
**范围：** Kiro Gateway 逆向工程分析、文档建设、代码优化

---

## 本次工作概述

本次工作分三个阶段：

1. **逆向分析** — 深入阅读源码，参考 cockpit-tools 项目，系统梳理 Kiro API 协议细节
2. **文档建设** — 在 `docs/dev/` 下建立完整的开发者文档体系
3. **代码优化** — 修复 Anthropic API 规范偏差，补充未覆盖功能

---

## 文档建设（`docs/dev/`）

| 文档 | 内容 |
|---|---|
| `README.md` | 目录索引与快速导航 |
| `architecture.md` | 整体架构、6 阶段请求流程、关键转换细节、开发注意事项 |
| `kiro-api-protocol.md` | Kiro 私有 API 协议（逆向）：端点、payload 结构、AWS Event Stream 格式、认证流程、已知限制 |
| `anthropic-api-response-format.md` | Anthropic API 响应格式完整参考：流式/非流式事件、字段说明 |
| `compatibility.md` | 生态兼容性：Claude Code、OpenCode、Cursor、Cline 接入方式与已知问题 |
| `compliance-plan.md` | API 规范合规性分析：3 个偏差的修复记录 |
| `cockpit_kiro.md` | cockpit-tools 项目 Kiro 实现分析：OAuth 流程、配额 API、区域映射 |

---

## 代码修改

### `kiro/streaming_anthropic.py`

**1. `message_start.usage.output_tokens` 0 → 1**

官方规范要求初始值为 1（BOS token）。

**2. thinking 块完整规范实现**

- `content_block_start` 中 `signature` 改为空字符串（规范要求初始为空）
- 所有 5 处关闭 thinking 块的路径，在 `content_block_stop` 前统一发送 `signature_delta` 事件
- Anthropic SDK 的 `accumulate_event` 依赖 `signature_delta` 来更新 `content.signature`

**3. `message_delta.usage` 补充 `input_tokens`**

Anthropic SDK 在处理 `message_delta` 时会用 `input_tokens` 覆盖 `message_start` 中的估算值。现在 `message_delta` 携带基于 Kiro `contextUsagePercentage` 修正后的更精确值，最终 `get_final_message().usage.input_tokens` 更准确。

### `kiro/config.py`

**`get_kiro_api_host()` 补充完整区域映射**

参考 cockpit-tools 逆向，添加 8 个区域的精确端点（含 gov/iso 特殊域名）：

| 区域 | 端点 |
|---|---|
| `us-gov-east-1` | `https://q-fips.us-gov-east-1.amazonaws.com` |
| `us-gov-west-1` | `https://q-fips.us-gov-west-1.amazonaws.com` |
| `us-iso-east-1` | `https://q.us-iso-east-1.c2s.ic.gov` |
| `us-isob-east-1` | `https://q.us-isob-east-1.sc2s.sgov.gov` |
| `us-isof-south-1` | `https://q.us-isof-south-1.csp.hci.ic.gov` |
| `us-isof-east-1` | `https://q.us-isof-east-1.csp.hci.ic.gov` |

### `kiro/auth.py`

**新增 `verify_account_status()` 方法**

调用 `GET /getUsageLimits` API（来自 cockpit-tools 逆向），返回：
- 账号是否封禁（403 = banned）
- 用户邮箱、套餐名称
- credits 总量/已用量

适用于 Account System 的健康检查和封禁检测。仅支持有 `profileArn` 的 Kiro Desktop Auth 账号。

---

## 关键发现（来自 cockpit-tools 逆向）

1. **OAuth PKCE 登录流程** — 端点 `https://prod.us-east-1.auth.desktop.kiro.dev/oauth/token`，支持 Google/GitHub，不支持 BuilderID/Enterprise 自动导入

2. **配额查询 API** — `GET /getUsageLimits?origin=AI_EDITOR&profileArn=...&resourceType=AGENTIC_REQUEST`，403 = 封禁

3. **Token 刷新路径选择** — 通过 `authMethod`/`provider`/`login_provider` 字段判断走 Kiro Desktop Auth 还是 AWS IAM Identity Center OIDC，与 kiro-gateway 现有逻辑完全一致

4. **本地文件路径** — Kiro IDE 数据目录：macOS `~/Library/Application Support/Kiro`，Windows `%APPDATA%\Kiro`，Linux `~/.config/Kiro`

---

## 测试状态

```
1684 passed, 1 failed (预先存在，与本次修改无关)
```

失败的测试：`test_kiro_cli_db_file_from_environment` — 测试环境中 `KIRO_CLI_DB_FILE` 已被设置，与本次修改无关。

---

## 后续建议

| 优先级 | 事项 |
|---|---|
| 中 | Account System 集成 `verify_account_status()` 做封禁检测，避免对封禁账号持续重试 |
| 低 | 修复 `test_kiro_cli_db_file_from_environment` 测试（环境隔离问题） |
| 低 | 补充 thinking 相关的流式测试（`signature_delta` 事件顺序验证） |
