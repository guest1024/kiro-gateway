use crate::models::kiro::{HistoryMessage, KiroPayload};

#[allow(dead_code)]
const KIRO_MAX_PAYLOAD_BYTES: usize = 600_000;

const DEFAULT_PRESERVE_HEAD: usize = 1;
const DEFAULT_PRESERVE_TAIL: usize = 4;

#[derive(Debug)]
#[allow(dead_code)]
pub struct TrimStats {
    pub original_bytes: usize,
    pub final_bytes: usize,
    pub original_entries: usize,
    pub final_entries: usize,
    pub original_tokens: u32,
    pub final_tokens: u32,
    pub trimmed: bool,
    pub strategy: &'static str,
}

#[allow(dead_code)]
pub fn check_payload_size(payload: &KiroPayload) -> usize {
    serde_json::to_vec(payload).map(|v| v.len()).unwrap_or(0)
}

/// Estimate the input-token cost of a Kiro payload using the same cl100k_base
/// + Claude correction factor as the rest of the gateway.
///
/// This means the `TOKEN_BUDGET` knob is in the same units as
/// `usage.input_tokens` from streaming responses and the
/// `/v1/messages/count_tokens` endpoint, so operators can set a single
/// number that means the same thing everywhere.
#[allow(dead_code)]
pub fn count_payload_tokens(payload: &KiroPayload) -> u32 {
    let mut pairs: Vec<(&str, String)> =
        Vec::with_capacity(payload.conversation_state.history.len() + 1);

    pairs.push((
        "user",
        payload
            .conversation_state
            .current_message
            .user_input_message
            .content
            .clone(),
    ));

    for msg in &payload.conversation_state.history {
        match msg {
            HistoryMessage::UserInput { user_input_message } => {
                pairs.push(("user", user_input_message.content.clone()));
            }
            HistoryMessage::AssistantResponse {
                assistant_response_message,
            } => {
                let mut text = assistant_response_message.content.clone();
                if let Some(uses) = &assistant_response_message.tool_uses {
                    for tu in uses {
                        let serialized = serde_json::to_string(&tu.input).unwrap_or_default();
                        text.push('\n');
                        text.push_str(&tu.name);
                        text.push('(');
                        text.push_str(&serialized);
                        text.push(')');
                    }
                }
                pairs.push(("assistant", text));
            }
        }
    }

    let pairs_ref: Vec<(&str, &str)> = pairs.iter().map(|(r, c)| (*r, c.as_str())).collect();
    crate::tokenizer::count_messages_tokens(&pairs_ref)
}

#[allow(dead_code)]
pub fn trim_payload_to_limit(payload: &mut KiroPayload, max_bytes: usize) -> TrimStats {
    let original_bytes = check_payload_size(payload);
    let original_tokens = count_payload_tokens(payload);
    let original_entries = payload.conversation_state.history.len();

    if original_bytes <= max_bytes || payload.conversation_state.history.len() <= 2 {
        return TrimStats {
            original_bytes,
            final_bytes: original_bytes,
            original_entries,
            final_entries: original_entries,
            original_tokens,
            final_tokens: original_tokens,
            trimmed: false,
            strategy: "bytes",
        };
    }

    while payload.conversation_state.history.len() > 2 && check_payload_size(payload) > max_bytes {
        payload.conversation_state.history.remove(0);
        payload.conversation_state.history.remove(0);
    }

    align_to_user_message(&mut payload.conversation_state.history);

    let final_bytes = check_payload_size(payload);
    let final_entries = payload.conversation_state.history.len();
    let final_tokens = count_payload_tokens(payload);

    if original_entries != final_entries {
        metrics::counter!(
            crate::metrics::PAYLOAD_TRIM_TOTAL,
            "strategy" => "bytes",
        )
        .increment(1);
        metrics::counter!(
            crate::metrics::PAYLOAD_TRIM_DROPPED_ENTRIES,
            "strategy" => "bytes",
        )
        .increment((original_entries - final_entries) as u64);
        tracing::warn!(
            original_entries = original_entries,
            final_entries = final_entries,
            original_bytes = original_bytes,
            final_bytes = final_bytes,
            "Payload trimmed to fit Kiro API byte limit"
        );
    }

    TrimStats {
        original_bytes,
        final_bytes,
        original_entries,
        final_entries,
        original_tokens,
        final_tokens,
        trimmed: original_entries != final_entries,
        strategy: "bytes",
    }
}

/// Trim history to fit within `budget` tokens while keeping the first
/// `preserve_head` entries (original task) and the last `preserve_tail`
/// entries (recent context). Drops two-at-a-time starting at index
/// `preserve_head` so that (assistant, user) tool-round-trip pairs stay
/// intact and the user/assistant alternation invariant survives.
#[allow(dead_code)]
pub fn trim_to_token_budget(
    payload: &mut KiroPayload,
    budget: u32,
    preserve_head: usize,
    preserve_tail: usize,
) -> TrimStats {
    let original_bytes = check_payload_size(payload);
    let original_tokens = count_payload_tokens(payload);
    let original_entries = payload.conversation_state.history.len();
    let min_keep = preserve_head + preserve_tail;

    if original_tokens <= budget || original_entries <= min_keep {
        return TrimStats {
            original_bytes,
            final_bytes: original_bytes,
            original_entries,
            final_entries: original_entries,
            original_tokens,
            final_tokens: original_tokens,
            trimmed: false,
            strategy: "tokens",
        };
    }

    while count_payload_tokens(payload) > budget
        && payload.conversation_state.history.len() > min_keep + 1
    {
        let history = &mut payload.conversation_state.history;
        let drop_at = preserve_head;
        history.remove(drop_at);
        history.remove(drop_at);
    }

    if count_payload_tokens(payload) > budget
        && payload.conversation_state.history.len() == min_keep + 1
    {
        let history = &mut payload.conversation_state.history;
        history.remove(preserve_head);
    }

    align_to_user_message(&mut payload.conversation_state.history);

    let final_bytes = check_payload_size(payload);
    let final_entries = payload.conversation_state.history.len();
    let final_tokens = count_payload_tokens(payload);

    if original_entries != final_entries {
        metrics::counter!(
            crate::metrics::PAYLOAD_TRIM_TOTAL,
            "strategy" => "tokens",
        )
        .increment(1);
        metrics::counter!(
            crate::metrics::PAYLOAD_TRIM_DROPPED_ENTRIES,
            "strategy" => "tokens",
        )
        .increment((original_entries - final_entries) as u64);
        tracing::warn!(
            original_entries = original_entries,
            final_entries = final_entries,
            original_tokens = original_tokens,
            final_tokens = final_tokens,
            budget = budget,
            "Payload trimmed to fit token budget"
        );
    }

    TrimStats {
        original_bytes,
        final_bytes,
        original_entries,
        final_entries,
        original_tokens,
        final_tokens,
        trimmed: original_entries != final_entries,
        strategy: "tokens",
    }
}

#[allow(dead_code)]
fn align_to_user_message(history: &mut Vec<HistoryMessage>) {
    while !history.is_empty() {
        if matches!(history[0], HistoryMessage::UserInput { .. }) {
            break;
        }
        history.remove(0);
    }
}

fn read_usize_env(key: &str, default: usize) -> usize {
    std::env::var(key)
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(default)
}

#[allow(dead_code)]
pub fn auto_trim_if_needed(payload: &mut KiroPayload) -> Option<TrimStats> {
    let enabled = std::env::var("AUTO_TRIM_PAYLOAD")
        .map(|v| v.to_lowercase() == "true" || v == "1")
        .unwrap_or(false);

    if !enabled {
        let size = check_payload_size(payload);
        if size > KIRO_MAX_PAYLOAD_BYTES {
            tracing::warn!(
                size_bytes = size,
                limit_bytes = KIRO_MAX_PAYLOAD_BYTES,
                "Payload exceeds Kiro API limit. Set AUTO_TRIM_PAYLOAD=true to auto-trim."
            );
        }
        return None;
    }

    if let Ok(budget_str) = std::env::var("TOKEN_BUDGET") {
        if let Ok(budget) = budget_str.parse::<u32>() {
            let head = read_usize_env("TRIM_PRESERVE_HEAD", DEFAULT_PRESERVE_HEAD);
            let tail = read_usize_env("TRIM_PRESERVE_TAIL", DEFAULT_PRESERVE_TAIL);
            let stats = trim_to_token_budget(payload, budget, head, tail);
            if stats.trimmed {
                return Some(stats);
            }
        }
    }

    let stats = trim_payload_to_limit(payload, KIRO_MAX_PAYLOAD_BYTES);
    if stats.trimmed {
        Some(stats)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::kiro::*;

    fn make_payload(history_len: usize) -> KiroPayload {
        let history: Vec<HistoryMessage> = (0..history_len)
            .map(|i| {
                if i % 2 == 0 {
                    HistoryMessage::UserInput {
                        user_input_message: UserInputMessage {
                            content: format!("User message {}", i),
                            model_id: "claude-sonnet-4.5".to_string(),
                            origin: "AI_EDITOR".to_string(),
                            images: None,
                            user_input_message_context: None,
                        },
                    }
                } else {
                    HistoryMessage::AssistantResponse {
                        assistant_response_message: AssistantResponseMessage {
                            content: format!("Assistant response {}", i),
                            tool_uses: None,
                        },
                    }
                }
            })
            .collect();

        KiroPayload {
            conversation_state: ConversationState {
                chat_trigger_type: "MANUAL".to_string(),
                conversation_id: "test-id".to_string(),
                current_message: CurrentMessage {
                    user_input_message: UserInputMessage {
                        content: "Current message".to_string(),
                        model_id: "claude-sonnet-4.5".to_string(),
                        origin: "AI_EDITOR".to_string(),
                        images: None,
                        user_input_message_context: None,
                    },
                },
                history,
            },
            profile_arn: None,
        }
    }

    #[test]
    fn test_check_payload_size() {
        let payload = make_payload(4);
        let size = check_payload_size(&payload);
        assert!(size > 0);
    }

    #[test]
    fn test_trim_small_payload_unchanged() {
        let mut payload = make_payload(4);
        let stats = trim_payload_to_limit(&mut payload, 1_000_000);
        assert!(!stats.trimmed);
        assert_eq!(stats.original_entries, 4);
        assert_eq!(stats.final_entries, 4);
        assert_eq!(stats.strategy, "bytes");
    }

    #[test]
    fn test_trim_large_payload() {
        let mut payload = make_payload(10);
        let original_size = check_payload_size(&payload);
        let limit = original_size / 2;
        let stats = trim_payload_to_limit(&mut payload, limit);
        assert!(stats.trimmed);
        assert!(stats.final_entries < stats.original_entries);
        assert!(stats.final_bytes <= limit || stats.final_entries <= 2);
    }

    #[test]
    fn test_align_to_user_message() {
        let mut history = vec![
            HistoryMessage::AssistantResponse {
                assistant_response_message: AssistantResponseMessage {
                    content: "orphaned".to_string(),
                    tool_uses: None,
                },
            },
            HistoryMessage::UserInput {
                user_input_message: UserInputMessage {
                    content: "user".to_string(),
                    model_id: "m".to_string(),
                    origin: "AI_EDITOR".to_string(),
                    images: None,
                    user_input_message_context: None,
                },
            },
        ];
        align_to_user_message(&mut history);
        assert_eq!(history.len(), 1);
        assert!(matches!(history[0], HistoryMessage::UserInput { .. }));
    }

    #[test]
    fn test_count_payload_tokens_grows_with_history() {
        let small = make_payload(2);
        let large = make_payload(10);
        let small_tokens = count_payload_tokens(&small);
        let large_tokens = count_payload_tokens(&large);
        assert!(
            large_tokens > small_tokens,
            "more history must mean more tokens (small={}, large={})",
            small_tokens,
            large_tokens
        );
    }

    #[test]
    fn test_count_payload_tokens_includes_tool_uses() {
        let mut payload = make_payload(2);
        let baseline = count_payload_tokens(&payload);

        if let HistoryMessage::AssistantResponse {
            ref mut assistant_response_message,
        } = payload.conversation_state.history[1]
        {
            assistant_response_message.tool_uses = Some(vec![ToolUse {
                tool_use_id: "tu_1".to_string(),
                name: "lookup_weather".to_string(),
                input: serde_json::json!({"city": "Shanghai", "units": "celsius"}),
            }]);
        }

        let with_tool = count_payload_tokens(&payload);
        assert!(
            with_tool > baseline,
            "tool_use must contribute tokens (baseline={}, with_tool={})",
            baseline,
            with_tool
        );
    }

    #[test]
    fn test_token_budget_no_op_under_budget() {
        let mut payload = make_payload(4);
        let stats = trim_to_token_budget(&mut payload, 1_000_000, 1, 4);
        assert!(!stats.trimmed);
        assert_eq!(stats.final_entries, 4);
    }

    #[test]
    fn test_token_budget_preserves_head_and_tail() {
        let mut payload = make_payload(20);
        let original_first = format!("{:?}", payload.conversation_state.history[0]);
        let original_last = format!("{:?}", payload.conversation_state.history[19]);

        let stats = trim_to_token_budget(&mut payload, 50, 1, 4);

        assert!(stats.trimmed);
        assert!(payload.conversation_state.history.len() <= 5);

        let new_first = format!("{:?}", payload.conversation_state.history[0]);
        assert_eq!(
            new_first, original_first,
            "first preserved entry must survive"
        );

        let last_idx = payload.conversation_state.history.len() - 1;
        let new_last = format!("{:?}", payload.conversation_state.history[last_idx]);
        assert_eq!(new_last, original_last, "last preserved entry must survive");
    }

    #[test]
    fn test_token_budget_never_drops_below_preserved_count() {
        let mut payload = make_payload(6);
        let stats = trim_to_token_budget(&mut payload, 0, 1, 4);
        assert!(payload.conversation_state.history.len() >= 5);
        assert!(stats.original_tokens > stats.final_tokens || !stats.trimmed);
    }

    #[test]
    fn test_token_budget_uses_tokens_label() {
        let mut payload = make_payload(4);
        let stats = trim_to_token_budget(&mut payload, 1_000_000, 1, 4);
        assert_eq!(stats.strategy, "tokens");
    }
}
