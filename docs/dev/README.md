# Kiro Gateway 开发文档

本目录包含面向开发者的技术文档，记录网关的内部架构、中转原理和对接细节。

## 文档列表

### 🦀 Rust 重写专区（新）

| 文档 | 内容 |
|---|---|
| [rust-usage-guide.md](./rust-usage-guide.md) | **使用教程** — 从零开始 5 分钟启动，30 分钟接入工具链；含故障排查、性能调优、FAQ |
| [rust-handoff.md](./rust-handoff.md) | **Rust 版本交接文档** — 当前状态、关键文件地图、踩过的坑、紧急排错指南、技术债 |
| [rust-session-handoff-2026-05-17.md](./rust-session-handoff-2026-05-17.md) | **本次会话交接** — Python 移除 + P0/P1 加固的变更记录、待办清单、推荐执行顺序 |
| [rust-replication-journey.md](./rust-replication-journey.md) | **复刻思路记录** — 关键发现、设计决策、为什么这么实现、给后来者的建议 |
| [rust-prompt-caching.md](./rust-prompt-caching.md) | **Prompt Caching 研究与修复** — 根因分析（3个bug）、稳定ID算法、cache stats转发、使用指南 |
| [rust-rewrite-design.md](./rust-rewrite-design.md) | Rust 架构设计（启动时的规划文档） |
| [rust-implementation-plan.md](./rust-implementation-plan.md) | 6 阶段实施计划（启动时的规划文档） |
| [rust-tech-stack.md](./rust-tech-stack.md) | 技术栈选型（axum / tokio / serde / reqwest 等） |
| [rust-migration-guide.md](./rust-migration-guide.md) | Python → Rust 概念映射表 |
| [rust-getting-started.md](./rust-getting-started.md) | Rust 新手入门指引 |

### 📜 Python 原版与协议

| 文档 | 内容 |
|---|---|
| [HANDOVER.md](./HANDOVER.md) | Python 版本交接文档 — 工作概述、代码修改说明、关键发现 |
| [architecture.md](./architecture.md) | Python 版本整体架构、请求流程、关键转换细节 |
| [kiro-api-protocol.md](./kiro-api-protocol.md) | Kiro 私有 API 协议（逆向工程）：端点、格式、认证、限制 |
| [anthropic-api-response-format.md](./anthropic-api-response-format.md) | Anthropic API 响应格式完整参考 |
| [compatibility.md](./compatibility.md) | 生态兼容性分析：Claude Code、OpenCode、Cursor、Cline 等 |
| [compliance-plan.md](./compliance-plan.md) | API 规范合规性分析 |
| [cockpit_kiro.md](./cockpit_kiro.md) | cockpit-tools 项目的 Kiro 实现分析：OAuth、配额、区域映射 |

## 快速导航

### 我想用 Rust 版本
1. 先读 [rust-usage-guide.md](./rust-usage-guide.md) — 5 分钟启动
2. 想接入 Cursor/Cline/Claude Code → 同上的"第 3 步"
3. 卡住了 → 同上的"第 6 步：故障排查"

### 我想改 Rust 代码
1. 先读 [rust-handoff.md](./rust-handoff.md) — 关键文件地图、踩过的坑
2. 想理解为什么这么写 → [rust-replication-journey.md](./rust-replication-journey.md)
3. 想看协议细节 → [kiro-api-protocol.md](./kiro-api-protocol.md)
4. 想看 Python 原版 → [architecture.md](./architecture.md)

### 我想理解 Kiro API 本身
1. [kiro-api-protocol.md](./kiro-api-protocol.md) — 端点、格式、认证
2. [cockpit_kiro.md](./cockpit_kiro.md) — OAuth 登录流程
3. [anthropic-api-response-format.md](./anthropic-api-response-format.md) — Anthropic 响应格式

### 我在维护 Python 版本
1. [HANDOVER.md](./HANDOVER.md) — 上次交接状态
2. [architecture.md](./architecture.md) — 整体设计
3. [compliance-plan.md](./compliance-plan.md) — 规范合规

## Rust vs Python 版本对比

| 维度 | Python | Rust |
|------|--------|------|
| 代码行数 | ~18000 | ~4300 |
| 启动速度 | ~2s | ~0.3s |
| 闲置内存 | ~80 MB | ~10 MB |
| 4 套认证 | ✅ | ⚠️（缺 SQLite） |
| OpenAI/Anthropic API | ✅ | ✅ |
| 流式 + 工具调用 | ✅ | ✅ |
| 扩展思考 FSM | ✅ | ✅ |
| 首 token 超时 + 重试 | ✅ | ✅ |
| Per-request streaming client | ✅ | ✅ |
| Debug 日志写文件 | ✅ | ❌ |
| 多账号系统 | ✅ | ❌ |
| 截断恢复 | ✅ | ❌ |
| Tokenizer | ✅ | ❌ |
| Docker 镜像 | ✅ | ⚠️（待补） |
| 生产可用度 | 100% | 75%（覆盖 99% 日常使用） |

详细对比见 [rust-replication-journey.md](./rust-replication-journey.md) 第 11 节。
