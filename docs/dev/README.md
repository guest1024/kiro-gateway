# Kiro Gateway 开发文档

本目录包含面向开发者的技术文档，记录网关的内部架构、中转原理和对接细节。

## 文档列表

| 文档 | 内容 |
|---|---|
| [HANDOVER.md](./HANDOVER.md) | **交接文档** — 本次工作概述、代码修改说明、关键发现、后续建议 |
| [architecture.md](./architecture.md) | 整体架构、请求完整流程、关键转换细节、开发注意事项 |
| [kiro-api-protocol.md](./kiro-api-protocol.md) | Kiro 私有 API 协议（逆向工程）：端点、请求/响应格式、认证流程、已知限制 |
| [anthropic-api-response-format.md](./anthropic-api-response-format.md) | Anthropic API 响应格式完整参考：流式/非流式事件、字段说明、与官方规范对比 |
| [compatibility.md](./compatibility.md) | 生态兼容性分析：Claude Code、OpenCode、Cursor、Cline 等工具的接入方式和已知问题 |
| [compliance-plan.md](./compliance-plan.md) | API 规范合规性分析：3 个偏差的修复记录（全部已完成） |
| [cockpit_kiro.md](./cockpit_kiro.md) | cockpit-tools 项目的 Kiro 实现分析：OAuth 登录流程、配额 API、区域映射、账号数据模型 |

## 快速导航

- **接手项目，了解全貌** → [HANDOVER.md](./HANDOVER.md)
- **了解整体工作原理** → [architecture.md](./architecture.md)
- **对接 Kiro API** → [kiro-api-protocol.md](./kiro-api-protocol.md)
- **接入 OpenCode / Claude Code / Cursor** → [compatibility.md](./compatibility.md)
- **Anthropic API 响应格式细节** → [anthropic-api-response-format.md](./anthropic-api-response-format.md)
- **规范合规状态** → [compliance-plan.md](./compliance-plan.md)
