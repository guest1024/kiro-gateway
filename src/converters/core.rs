use crate::error::Result;
use crate::models::{MessageContent, MessageRole, UnifiedMessage};

pub fn merge_adjacent_messages(messages: Vec<UnifiedMessage>) -> Vec<UnifiedMessage> {
    let mut result = Vec::new();
    let mut current: Option<UnifiedMessage> = None;

    for msg in messages {
        match current.take() {
            None => current = Some(msg),
            Some(mut prev) => {
                if prev.role == msg.role {
                    let prev_text = prev.extract_text();
                    let msg_text = msg.extract_text();
                    prev.content = MessageContent::Text(format!("{}\n\n{}", prev_text, msg_text));
                    current = Some(prev);
                } else {
                    result.push(prev);
                    current = Some(msg);
                }
            }
        }
    }

    if let Some(msg) = current {
        result.push(msg);
    }

    result
}

pub fn ensure_first_message_is_user(messages: Vec<UnifiedMessage>) -> Vec<UnifiedMessage> {
    if messages.is_empty() {
        return vec![UnifiedMessage::new_text(
            MessageRole::User,
            "(empty)".to_string(),
        )];
    }

    if messages[0].role != MessageRole::User {
        let mut result = vec![UnifiedMessage::new_text(
            MessageRole::User,
            "(empty)".to_string(),
        )];
        result.extend(messages);
        return result;
    }

    messages
}

pub fn normalize_roles(messages: Vec<UnifiedMessage>) -> Vec<UnifiedMessage> {
    messages
        .into_iter()
        .map(|mut msg| {
            if msg.role == MessageRole::System {
                msg.role = MessageRole::User;
            }
            msg
        })
        .collect()
}

pub fn ensure_alternating_roles(messages: Vec<UnifiedMessage>) -> Vec<UnifiedMessage> {
    let mut result = Vec::new();
    let mut last_role: Option<MessageRole> = None;

    for msg in messages {
        if let Some(ref prev_role) = last_role {
            if *prev_role == msg.role {
                result.push(UnifiedMessage::new_text(
                    if msg.role == MessageRole::User {
                        MessageRole::Assistant
                    } else {
                        MessageRole::User
                    },
                    "(empty)".to_string(),
                ));
            }
        }

        last_role = Some(msg.role.clone());
        result.push(msg);
    }

    result
}

pub fn inject_system_prompt(
    messages: Vec<UnifiedMessage>,
    system_prompt: Option<String>,
) -> Vec<UnifiedMessage> {
    if let Some(system) = system_prompt {
        if !system.is_empty() {
            let mut result = messages;
            if let Some(first) = result.first_mut() {
                if first.role == MessageRole::User {
                    let original_content = first.extract_text();
                    first.content =
                        MessageContent::Text(format!("{}\n\n{}", system, original_content));
                }
            }
            return result;
        }
    }
    messages
}

pub fn preprocess_messages(
    messages: Vec<UnifiedMessage>,
    system_prompt: Option<String>,
) -> Result<Vec<UnifiedMessage>> {
    let messages = normalize_roles(messages);
    let messages = merge_adjacent_messages(messages);
    let messages = ensure_first_message_is_user(messages);
    let messages = ensure_alternating_roles(messages);
    let messages = inject_system_prompt(messages, system_prompt);

    Ok(messages)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_merge_adjacent_messages() {
        let messages = vec![
            UnifiedMessage::new_text(MessageRole::User, "Hello".to_string()),
            UnifiedMessage::new_text(MessageRole::User, "World".to_string()),
        ];

        let result = merge_adjacent_messages(messages);
        assert_eq!(result.len(), 1);
        assert!(result[0].extract_text().contains("Hello"));
        assert!(result[0].extract_text().contains("World"));
    }

    #[test]
    fn test_ensure_first_message_is_user() {
        let messages = vec![UnifiedMessage::new_text(
            MessageRole::Assistant,
            "Hello".to_string(),
        )];

        let result = ensure_first_message_is_user(messages);
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].role, MessageRole::User);
    }

    #[test]
    fn test_ensure_alternating_roles() {
        let messages = vec![
            UnifiedMessage::new_text(MessageRole::User, "Q1".to_string()),
            UnifiedMessage::new_text(MessageRole::User, "Q2".to_string()),
        ];

        let result = ensure_alternating_roles(messages);
        assert_eq!(result.len(), 3);
        assert_eq!(result[1].role, MessageRole::Assistant);
    }

    #[test]
    fn test_inject_system_prompt() {
        let messages = vec![UnifiedMessage::new_text(
            MessageRole::User,
            "Hello".to_string(),
        )];

        let result = inject_system_prompt(messages, Some("You are helpful".to_string()));
        assert!(result[0].extract_text().contains("You are helpful"));
        assert!(result[0].extract_text().contains("Hello"));
    }
}
