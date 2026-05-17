# 开发者文档

面向 **要读懂代码、改代码、贡献 PR、做技术决策** 的同学。

## 入门顺序

1. 先在根目录 [README](../../README.md) 跑通本地服务
2. 读 [架构](./架构.md) 建立全局视角
3. 读 [Kiro 协议](./Kiro-协议.md) 理解上游 API 的所有怪癖
4. 读 [复刻思路](./复刻思路.md) 知道为什么这样设计
5. 想动哪个模块就翻对应文档

## 索引

### 架构与协议（**必读**）

| 文档 | 内容 |
|------|------|
| [架构](./架构.md) | 整体架构、请求流程、关键转换点 |
| [Kiro 协议](./Kiro-协议.md) | Kiro 私有 API 协议（逆向工程结果）：端点、格式、认证、限制 |
| [Anthropic 响应格式](./Anthropic-响应格式.md) | Anthropic API 响应格式完整参考（Anthropic 客户端兼容性的真理之源） |
| [cockpit 逆向分析](./cockpit-逆向分析.md) | 从 cockpit-tools 项目交叉验证的 Kiro 认证细节 |

### 设计决策（**改代码前看**）

| 文档 | 内容 |
|------|------|
| [技术选型](./技术选型.md) | 为什么是 axum + tokio + reqwest + serde |
| [重写设计](./重写设计.md) | Rust 架构设计（启动时的规划文档） |
| [实施计划](./实施计划.md) | 6 阶段实施计划（启动时的路线图） |
| [复刻思路](./复刻思路.md) | 关键发现、设计决策、给后来者的建议 |
| [Python 到 Rust 映射](./Python到Rust映射.md) | 两份代码的概念对照（Python 时代的逻辑映射到哪了） |

### 专题

| 文档 | 内容 |
|------|------|
| [Prompt Caching](./Prompt-Caching.md) | Prompt caching 三个 bug 的根因分析、稳定 ID 算法、缓存命中转发、使用指南 |
| [合规性计划](./合规性计划.md) | API 规范合规性分析 |

## 我要改 X，应该看哪份？

| 你想改什么 | 必看文档 |
|----------|---------|
| 流式解析 / SSE | [架构](./架构.md) → [Kiro 协议](./Kiro-协议.md) → [Anthropic 响应格式](./Anthropic-响应格式.md) |
| 工具调用 / function calling | [Kiro 协议](./Kiro-协议.md)（看 JSON Schema 限制） → [复刻思路](./复刻思路.md) |
| 认证 / token 刷新 | [cockpit 逆向分析](./cockpit-逆向分析.md) → [Kiro 协议 · 认证](./Kiro-协议.md) |
| Prompt caching | [Prompt Caching](./Prompt-Caching.md) |
| 加新模型 / 模型解析 | [架构 · 模型解析](./架构.md) |
| 重构 / 添加新模块 | [技术选型](./技术选型.md) → [重写设计](./重写设计.md) |

## 关键文件地图（速查）

完整地图见 [Rust 总交接](../交接/Rust总交接.md)，下面是高频查的几个：

| 文件 | 它做什么 |
|------|---------|
| `src/main.rs` | 启动入口、AppState 装配、graceful shutdown |
| `src/streaming/parser.rs` | AWS Event Stream 解析（**关键**，改前必跑 mock） |
| `src/http/client.rs` | HTTP 客户端 + 首 token 超时 + per-request streaming client |
| `src/converters/core.rs` | 消息预处理流水线 |
| `src/utils/thinking.rs` | 思考块 FSM 解析器 |
| `src/routes/openai.rs` | OpenAI 端点 streaming 编排（**最复杂**） |
| `src/routes/anthropic.rs` | Anthropic 端点 + content_block 索引管理 |
| `src/auth/manager.rs` | AuthManager + token 持久化 |
| `src/auth/sqlite.rs` | kiro-cli SQLite 凭证读写 |

## 测试 / CI

```bash
cargo fmt --all -- --check
cargo clippy --bin kiro-gateway --all-targets -- -D warnings
cargo test --bin kiro-gateway          # 期望 126 passed
cargo build --release                  # 0 warnings
```

CI 强制全部通过才能 merge。`tests/mock_kiro_server.py` 是 E2E 测试桩，按需手工启动。

## 还需要别的？

- 接手项目 / 跨会话续作 → [交接文档](../交接/)
- 用法文档 → [使用者文档](../使用者/)
- 项目总索引 → [docs/README.md](../README.md)
