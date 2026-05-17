# 交接文档

接手维护、跨会话续作时**第一份要看**的文档。

## 阅读顺序

| 优先级 | 文档 | 何时看 |
|-------|------|-------|
| 🔴 必读 | [Rust 总交接](./Rust总交接.md) | 接手项目第一份。当前状态、关键文件地图、踩过的坑、紧急排错指南、技术债 |
| 🟡 续作 | [2026-05-17](./2026-05-17.md) | 续接前一会话的工作。Python 全量移除 + P0/P1 加固，含完整 P2/P3 待办清单 |
| 🟢 历史 | [Python 版本](./Python版本.md) | Python 时代的交接（项目已切到 Rust，作为档案保留） |

## 接手第一件事

```bash
git clone https://github.com/Jwadow/kiro-gateway.git
cd kiro-gateway

# 一键验证当前是否健康
cargo fmt --all -- --check && \
cargo clippy --bin kiro-gateway --all-targets -- -D warnings && \
cargo test --bin kiro-gateway && \
cargo build --release

# 期望:全绿,150 tests passed,0 warnings
```

跑通就读 [Rust 总交接](./Rust总交接.md)。

## 文档新增规则

每次大的会话工作结束，建议新增一份 `YYYY-MM-DD.md` 形式的会话交接，记录：
- 本次会话的提交列表（commit hash + 一句话说明）
- 主要变更（按文件 / 模块组织）
- 卡点和绕过方案
- 剩余待办（按 P0/P1/P2/P3 排序）
- 一键验证菜谱

然后在本目录的 README 表格里加一行链接。这样下一次接手就能从最新会话读起。

## 还需要别的？

- 项目用法 → [使用者文档](../使用者/)
- 改代码 → [开发者文档](../开发者/)
- 完整索引 → [docs/README.md](../README.md)
