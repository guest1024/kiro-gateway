use crate::models::kiro::{KiroPayload, HistoryMessage};
use serde_json;

#[allow(dead_code)]
const KIRO_MAX_PAYLOAD_BYTES: usize = 600_000;

#[derive(Debug)]
#[allow(dead_code)]
pub struct TrimStats {
    pub original_bytes: usize,
    pub final_bytes: usize,
    pub original_entries: usize,
    pub final_entries: usize,
    pub trimmed: bool,
}

#[allow(dead_code)]
pub fn check_payload_size(payload: &KiroPayload) -> usize {
    serde_json::to_vec(payload)
        .map(|v| v.len())
        .unwrap_or(0)
}

#[allow(dead_code)]
pub fn trim_payload_to_limit(payload: &mut KiroPayload, max_bytes: usize) -> TrimStats {
    let original_bytes = check_payload_size(payload);
    let history = &mut payload.conversation_state.history;
    let original_entries = history.len();

    if original_bytes <= max_bytes || history.len() <= 2 {
        return TrimStats {
            original_bytes,
            final_bytes: original_bytes,
            original_entries,
            final_entries: original_entries,
            trimmed: false,
        };
    }

    while payload.conversation_state.history.len() > 2
        && check_payload_size(payload) > max_bytes
    {
        payload.conversation_state.history.remove(0);
        payload.conversation_state.history.remove(0);
    }

    align_to_user_message(&mut payload.conversation_state.history);

    let final_bytes = check_payload_size(payload);
    let final_entries = payload.conversation_state.history.len();

    if original_entries != final_entries {
        tracing::warn!(
            original_entries = original_entries,
            final_entries = final_entries,
            original_bytes = original_bytes,
            final_bytes = final_bytes,
            "Payload trimmed to fit Kiro API limit"
        );
    }

    TrimStats {
        original_bytes,
        final_bytes,
        original_entries,
        final_entries,
        trimmed: original_entries != final_entries,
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
}
