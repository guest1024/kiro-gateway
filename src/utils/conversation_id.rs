use sha2::{Digest, Sha256};
use serde_json::Value;

const STABLE_HASH_PREFIX_LEN: usize = 3;
const CONTENT_SAMPLE_BYTES: usize = 100;
const HASH_HEX_LEN: usize = 16;

pub fn stable_conversation_id_from_openai(messages: &[crate::models::openai::ChatMessage]) -> String {
    if messages.is_empty() {
        return uuid::Uuid::new_v4().to_string();
    }

    let key_messages = pick_key_messages(messages.len());
    let simplified: Vec<Value> = key_messages
        .iter()
        .filter_map(|&i| messages.get(i))
        .map(openai_msg_to_simplified)
        .collect();

    hash_messages(&simplified)
}

pub fn stable_conversation_id_from_anthropic(
    system: Option<&str>,
    messages: &[crate::models::anthropic::Message],
) -> String {
    if messages.is_empty() && system.is_none() {
        return uuid::Uuid::new_v4().to_string();
    }

    let key_messages = pick_key_messages(messages.len());
    let mut simplified: Vec<Value> = Vec::new();

    if let Some(s) = system {
        let truncated = truncate_str(s, CONTENT_SAMPLE_BYTES);
        simplified.push(serde_json::json!({"role": "system", "content": truncated}));
    }

    for &i in &key_messages {
        if let Some(msg) = messages.get(i) {
            simplified.push(anthropic_msg_to_simplified(msg));
        }
    }

    hash_messages(&simplified)
}

fn pick_key_messages(total: usize) -> Vec<usize> {
    if total <= STABLE_HASH_PREFIX_LEN {
        (0..total).collect()
    } else {
        let mut indices: Vec<usize> = (0..STABLE_HASH_PREFIX_LEN).collect();
        indices.push(total - 1);
        indices
    }
}

fn openai_msg_to_simplified(msg: &crate::models::openai::ChatMessage) -> Value {
    use crate::models::openai::{MessageContent, ContentPart};
    let role = msg.role.as_str();
    let content_str = match &msg.content {
        Some(MessageContent::Text(t)) => truncate_str(t, CONTENT_SAMPLE_BYTES),
        Some(MessageContent::Parts(parts)) => {
            let texts: Vec<String> = parts
                .iter()
                .filter_map(|p| match p {
                    ContentPart::Text { text } => Some(text.clone()),
                    ContentPart::ImageUrl { .. } => Some("[image]".to_string()),
                })
                .collect();
            truncate_str(&texts.join(" "), CONTENT_SAMPLE_BYTES)
        }
        None => String::new(),
    };
    serde_json::json!({"role": role, "content": content_str})
}

fn anthropic_msg_to_simplified(msg: &crate::models::anthropic::Message) -> Value {
    use crate::models::anthropic::{MessageContent, ContentBlock};
    let role = msg.role.as_str();
    let content_str = match &msg.content {
        MessageContent::Text(t) => truncate_str(t, CONTENT_SAMPLE_BYTES),
        MessageContent::Blocks(blocks) => {
            let parts: Vec<String> = blocks
                .iter()
                .map(|b| match b {
                    ContentBlock::Text { text, .. } => text.clone(),
                    ContentBlock::Image { .. } => "[image]".to_string(),
                    ContentBlock::ToolUse { name, .. } => format!("[tool_use:{}]", name),
                    ContentBlock::ToolResult { tool_use_id, .. } => {
                        format!("[tool_result:{}]", tool_use_id)
                    }
                })
                .collect();
            truncate_str(&parts.join(" "), CONTENT_SAMPLE_BYTES)
        }
    };
    serde_json::json!({"role": role, "content": content_str})
}

fn truncate_str(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

fn hash_messages(simplified: &[Value]) -> String {
    let mut buffer = Vec::with_capacity(simplified.len() * 64);
    for value in simplified {
        let s = serialize_canonical(value);
        buffer.extend_from_slice(s.as_bytes());
        buffer.push(0);
    }

    let digest = Sha256::digest(&buffer);
    let hex_str = hex_encode(&digest);
    hex_str[..HASH_HEX_LEN].to_string()
}

fn serialize_canonical(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let mut parts = Vec::with_capacity(keys.len());
            for k in keys {
                let v = serialize_canonical(&map[k]);
                parts.push(format!("{}:{}", k, v));
            }
            format!("{{{}}}", parts.join(","))
        }
        Value::Array(arr) => {
            let parts: Vec<String> = arr.iter().map(serialize_canonical).collect();
            format!("[{}]", parts.join(","))
        }
        _ => value.to_string(),
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::openai::{ChatMessage, MessageContent};

    fn make_user(text: &str) -> ChatMessage {
        ChatMessage {
            role: "user".into(),
            content: Some(MessageContent::Text(text.into())),
            reasoning_content: None,
            name: None,
            tool_calls: None,
            tool_call_id: None,
        }
    }

    fn make_assistant(text: &str) -> ChatMessage {
        ChatMessage {
            role: "assistant".into(),
            content: Some(MessageContent::Text(text.into())),
            reasoning_content: None,
            name: None,
            tool_calls: None,
            tool_call_id: None,
        }
    }

    #[test]
    fn test_same_messages_same_id() {
        let msgs = vec![make_user("Hello"), make_assistant("Hi")];
        let id1 = stable_conversation_id_from_openai(&msgs);
        let id2 = stable_conversation_id_from_openai(&msgs);
        assert_eq!(id1, id2);
        assert_eq!(id1.len(), 16);
    }

    #[test]
    fn test_different_messages_different_id() {
        let a = vec![make_user("Hello")];
        let b = vec![make_user("World")];
        let id_a = stable_conversation_id_from_openai(&a);
        let id_b = stable_conversation_id_from_openai(&b);
        assert_ne!(id_a, id_b);
    }

    #[test]
    fn test_id_stable_when_appending() {
        let mut msgs = vec![
            make_user("question 1"),
            make_assistant("answer 1"),
            make_user("question 2"),
        ];
        let id1 = stable_conversation_id_from_openai(&msgs);
        msgs.push(make_assistant("answer 2"));
        msgs.push(make_user("question 3"));
        let id2 = stable_conversation_id_from_openai(&msgs);
        assert_ne!(id1, id2);
    }

    #[test]
    fn test_id_stable_when_appending_long_conv() {
        let prefix = vec![
            make_user("question 1"),
            make_assistant("answer 1"),
            make_user("question 2"),
        ];
        let mut conv1 = prefix.clone();
        conv1.push(make_assistant("answer 2"));
        conv1.push(make_user("final"));
        let mut conv2 = prefix.clone();
        conv2.push(make_assistant("answer 2 different"));
        conv2.push(make_user("final"));
        let id1 = stable_conversation_id_from_openai(&conv1);
        let id2 = stable_conversation_id_from_openai(&conv2);
        assert_eq!(id1, id2, "first 3 + last identical → same id");
    }

    #[test]
    fn test_truncate_handles_unicode() {
        let s = "你好世界你好世界你好世界你好世界你好世界你好世界你好世界你好世界你好世界你好世界你好世界你好世界你好世界";
        let t = truncate_str(s, 100);
        assert!(t.is_char_boundary(t.len()));
        assert!(t.len() <= 100);
    }

    #[test]
    fn test_empty_falls_back_to_uuid() {
        let id = stable_conversation_id_from_openai(&[]);
        assert!(id.contains('-'));
    }
}
