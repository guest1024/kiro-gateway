use std::sync::OnceLock;
use tiktoken_rs::{cl100k_base, CoreBPE};

#[allow(dead_code)]
const CLAUDE_CORRECTION_FACTOR: f64 = 1.15;

#[allow(dead_code)]
static ENCODING: OnceLock<Option<CoreBPE>> = OnceLock::new();

#[allow(dead_code)]
fn get_encoding() -> Option<&'static CoreBPE> {
    ENCODING
        .get_or_init(|| match cl100k_base() {
            Ok(enc) => Some(enc),
            Err(e) => {
                tracing::warn!(
                    "Failed to initialize tiktoken: {}. Token counts will be 0.",
                    e
                );
                None
            }
        })
        .as_ref()
}

#[allow(dead_code)]
pub fn count_text_tokens(text: &str) -> u32 {
    let Some(enc) = get_encoding() else {
        return 0;
    };
    let tokens = enc.encode_with_special_tokens(text);
    (tokens.len() as f64 * CLAUDE_CORRECTION_FACTOR) as u32
}

#[allow(dead_code)]
pub fn count_messages_tokens(messages: &[(&str, &str)]) -> u32 {
    let Some(enc) = get_encoding() else {
        return 0;
    };
    let mut total = 0usize;
    for (role, content) in messages {
        total += enc.encode_with_special_tokens(role).len();
        total += enc.encode_with_special_tokens(content).len();
        total += 4;
    }
    total += 2;
    (total as f64 * CLAUDE_CORRECTION_FACTOR) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_count_text_tokens_basic() {
        let count = count_text_tokens("Hello, world!");
        assert!(count > 0, "should count tokens");
        assert!(count < 20, "short text should have few tokens");
    }

    #[test]
    fn test_count_text_tokens_empty() {
        let count = count_text_tokens("");
        assert_eq!(count, 0);
    }

    #[test]
    fn test_count_messages_tokens() {
        let messages = vec![
            ("user", "Hello, how are you?"),
            ("assistant", "I'm doing well, thank you!"),
        ];
        let count = count_messages_tokens(&messages);
        assert!(count > 0, "should count tokens");
        assert!(count < 100, "short conversation should have few tokens");
    }

    #[test]
    fn test_correction_factor_applied() {
        let count = count_text_tokens("Hello world");
        let raw_count = {
            let enc = cl100k_base().unwrap();
            enc.encode_with_special_tokens("Hello world").len()
        };
        let expected = (raw_count as f64 * CLAUDE_CORRECTION_FACTOR) as u32;
        assert_eq!(count, expected);
    }
}
