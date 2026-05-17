use std::sync::atomic::{AtomicBool, Ordering};

static TRUNCATION_RECOVERY_ENABLED: AtomicBool = AtomicBool::new(false);

pub fn init_from_env() {
    let enabled = std::env::var("TRUNCATION_RECOVERY")
        .map(|v| v.to_lowercase() == "true" || v == "1")
        .unwrap_or(false);
    TRUNCATION_RECOVERY_ENABLED.store(enabled, Ordering::Relaxed);
}

pub fn is_enabled() -> bool {
    TRUNCATION_RECOVERY_ENABLED.load(Ordering::Relaxed)
}

pub fn generate_truncation_tool_result(
    tool_name: &str,
    tool_use_id: &str,
    size_bytes: usize,
    reason: &str,
) -> String {
    tracing::warn!(
        tool = tool_name,
        id = tool_use_id,
        size_bytes = size_bytes,
        reason = reason,
        "Tool call truncated by upstream Kiro API"
    );

    "[API Limitation] Your tool call was truncated by the upstream API due to output size limits.\n\n\
        If the tool result below shows an error or unexpected behavior, this is likely a CONSEQUENCE \
        of the truncation, not the root cause. The tool call itself was cut off before it could be \
        fully transmitted.\n\n\
        Repeating the exact same operation will be truncated again. Consider adapting your approach.".to_string()
}

pub fn generate_truncation_user_message() -> &'static str {
    "[System Notice] Your previous response was truncated by the API due to \
    output size limitations. This is not an error on your part. \
    If you need to continue, please adapt your approach rather than repeating the same output."
}

pub fn diagnose_json_truncation(json_str: &str) -> Option<TruncationInfo> {
    let stripped = json_str.trim();
    if stripped.is_empty() {
        return None;
    }

    let open_braces = stripped.chars().filter(|&c| c == '{').count() as i64;
    let close_braces = stripped.chars().filter(|&c| c == '}').count() as i64;
    let open_brackets = stripped.chars().filter(|&c| c == '[').count() as i64;
    let close_brackets = stripped.chars().filter(|&c| c == ']').count() as i64;

    let size_bytes = json_str.len();

    if stripped.starts_with('{') && !stripped.ends_with('}') {
        let missing = open_braces - close_braces;
        return Some(TruncationInfo {
            is_truncated: true,
            reason: format!("missing {} closing brace(s)", missing),
            size_bytes,
        });
    }

    if stripped.starts_with('[') && !stripped.ends_with(']') {
        let missing = open_brackets - close_brackets;
        return Some(TruncationInfo {
            is_truncated: true,
            reason: format!("missing {} closing bracket(s)", missing),
            size_bytes,
        });
    }

    if open_braces != close_braces {
        return Some(TruncationInfo {
            is_truncated: true,
            reason: format!(
                "unbalanced braces ({} open, {} close)",
                open_braces, close_braces
            ),
            size_bytes,
        });
    }

    if open_brackets != close_brackets {
        return Some(TruncationInfo {
            is_truncated: true,
            reason: format!(
                "unbalanced brackets ({} open, {} close)",
                open_brackets, close_brackets
            ),
            size_bytes,
        });
    }

    None
}

#[derive(Debug, Clone)]
pub struct TruncationInfo {
    pub is_truncated: bool,
    pub reason: String,
    pub size_bytes: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_diagnose_missing_close_brace() {
        let json = r#"{"city": "Paris""#;
        let info = diagnose_json_truncation(json).unwrap();
        assert!(info.is_truncated);
        assert!(info.reason.contains("closing brace"));
    }

    #[test]
    fn test_diagnose_valid_json_returns_none() {
        let json = r#"{"city": "Paris"}"#;
        assert!(diagnose_json_truncation(json).is_none());
    }

    #[test]
    fn test_diagnose_missing_close_bracket() {
        let json = r#"[{"a": 1}"#;
        let info = diagnose_json_truncation(json).unwrap();
        assert!(info.is_truncated);
        assert!(info.reason.contains("closing bracket"));
    }

    #[test]
    fn test_truncation_tool_result_message() {
        let msg =
            generate_truncation_tool_result("Write", "call_123", 5000, "missing 2 closing braces");
        assert!(msg.contains("API Limitation"));
        assert!(msg.contains("truncated"));
        assert!(msg.contains("adapt"));
    }

    #[test]
    fn test_truncation_user_message() {
        let msg = generate_truncation_user_message();
        assert!(msg.contains("System Notice"));
        assert!(msg.contains("truncated"));
    }
}
