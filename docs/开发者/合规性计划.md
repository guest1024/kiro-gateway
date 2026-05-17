# API 规范合规性分析与修复计划

> **状态：全部已完成** — 2026-05-10

## 结论摘要

Kiro Gateway 的 Anthropic API 实现**整体合规**，主流客户端（Claude Code、Cursor、Cline、OpenCode）均可正常使用。原有 **3 个与官方规范的偏差**已全部修复或改进。

---

## 偏差修复记录

### ✅ 偏差 1：`message_start.usage.output_tokens` 应为 1（已修复）

**官方规范：** `output_tokens: 1`（BOS token）

**修复：** `streaming_anthropic.py` 第 218 行，`0` → `1`

```python
"usage": {"input_tokens": input_tokens, "output_tokens": 1}
```

---

### ✅ 偏差 2：thinking 块缺少 `signature_delta` 事件（已修复）

**官方规范：** thinking 块关闭前必须发送 `signature_delta` 事件，`content_block_start` 中 `signature` 初始为空字符串。

**修复：** `streaming_anthropic.py` 中所有 5 处关闭 thinking 块的代码路径均已添加 `signature_delta`：
- 正文内容触发关闭（第 228 行）
- `include_as_text` 模式触发关闭（第 301 行）
- `tool_use` 事件触发关闭（第 335 行）
- bracket tool calls 触发关闭（第 540 行）
- 流结束时关闭（第 594 行）

`content_block_start` 中 `signature` 字段改为 `""`（初始为空，最终签名通过 `signature_delta` 提供）。

---

### ✅ 偏差 3：token 计数精度（已改进至最大程度）

**架构性限制：** Kiro API 只在流结束时提供 `contextUsagePercentage`，无法在流开始时给出精确 input_tokens。

**改进：** `message_delta.usage` 现在同时包含 `output_tokens` 和修正后的 `input_tokens`：

```python
usage_payload = {
    "output_tokens": output_tokens,
    "input_tokens": input_tokens,   # 基于 contextUsagePercentage 修正后的值
}
```

Anthropic SDK 的 `accumulate_event` 在处理 `message_delta` 时会用此值覆盖 `message_start` 中的 tiktoken 估算，最终 `get_final_message().usage.input_tokens` 更准确。

---

## 不计划修复的项目

以下偏差因 Kiro API 本身不支持，无法修复：

| 项目 | 原因 |
|---|---|
| `stop_sequences` 不生效 | Kiro API 不支持自定义停止序列 |
| `temperature`/`top_p` 不生效 | Kiro API 不暴露采样参数 |
| `tool_choice` 不生效 | Kiro API 不支持强制工具选择 |
| Prompt caching 不生效 | Kiro API 不支持 prompt caching |
| `ping` 事件缺失 | 非必需，客户端应忽略缺失 |
| `max_tokens` 不生效 | Kiro API 自行决定输出长度 |
