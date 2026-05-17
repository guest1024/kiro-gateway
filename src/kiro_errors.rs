use crate::error::Error;

#[allow(dead_code)]
pub fn enhance_kiro_error(status: u16, body: &str) -> Error {
    let (reason, original_message) = parse_kiro_error_body(body);

    let user_message = match reason.as_deref() {
        Some("CONTENT_LENGTH_EXCEEDS_THRESHOLD") => {
            "Model context limit reached. Conversation size exceeds model capacity. \
            Try reducing the conversation history or use AUTO_TRIM_PAYLOAD=true."
                .to_string()
        }
        Some("MONTHLY_REQUEST_COUNT") => {
            "Monthly request limit exceeded. Account has reached its monthly quota.".to_string()
        }
        _ if original_message.as_deref() == Some("Improperly formed request.") => {
            "Kiro API rejected the request (Improperly formed request). \
            Common causes: tool name > 64 chars, empty required[] in JSON schema, \
            additionalProperties in schema, or non-alternating message roles. \
            Enable DEBUG_MODE=errors to capture the full request for inspection."
                .to_string()
        }
        Some(r) if r != "UNKNOWN" => {
            format!(
                "{} (reason: {})",
                original_message.as_deref().unwrap_or("Kiro API error"),
                r
            )
        }
        _ => original_message.unwrap_or_else(|| format!("Kiro API error (HTTP {})", status)),
    };

    tracing::error!(
        status = status,
        reason = ?reason,
        message = %user_message,
        "Kiro API error"
    );

    Error::KiroApi {
        status,
        message: user_message,
    }
}

#[allow(dead_code)]
fn parse_kiro_error_body(body: &str) -> (Option<String>, Option<String>) {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
        let message = v
            .get("message")
            .and_then(|m| m.as_str())
            .map(|s| s.to_string());
        let reason = v
            .get("reason")
            .and_then(|r| r.as_str())
            .filter(|r| !r.is_empty() && *r != "null")
            .map(|s| s.to_string());
        return (reason, message);
    }
    (None, Some(body.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_content_length_error() {
        let err = enhance_kiro_error(
            400,
            r#"{"message":"Input is too long.","reason":"CONTENT_LENGTH_EXCEEDS_THRESHOLD"}"#,
        );
        let msg = err.to_string();
        assert!(
            msg.contains("context limit"),
            "should mention context limit"
        );
    }

    #[test]
    fn test_monthly_quota_error() {
        let err = enhance_kiro_error(
            429,
            r#"{"message":"Quota exceeded.","reason":"MONTHLY_REQUEST_COUNT"}"#,
        );
        let msg = err.to_string();
        assert!(msg.contains("Monthly"), "should mention monthly limit");
    }

    #[test]
    fn test_improperly_formed_request() {
        let err = enhance_kiro_error(
            400,
            r#"{"message":"Improperly formed request.","reason":null}"#,
        );
        let msg = err.to_string();
        assert!(
            msg.contains("Improperly formed"),
            "should mention improperly formed"
        );
        assert!(
            msg.contains("tool name"),
            "should give troubleshooting hints"
        );
    }

    #[test]
    fn test_unknown_error_with_reason() {
        let err = enhance_kiro_error(
            400,
            r#"{"message":"Something failed.","reason":"SOME_REASON"}"#,
        );
        let msg = err.to_string();
        assert!(msg.contains("SOME_REASON"), "should include reason code");
    }

    #[test]
    fn test_plain_text_error() {
        let err = enhance_kiro_error(500, "Internal server error");
        let msg = err.to_string();
        assert!(
            msg.contains("Internal server error"),
            "should include original message"
        );
    }

    #[test]
    fn test_parse_kiro_error_body() {
        let (reason, message) =
            parse_kiro_error_body(r#"{"message":"Test","reason":"TEST_REASON"}"#);
        assert_eq!(reason.as_deref(), Some("TEST_REASON"));
        assert_eq!(message.as_deref(), Some("Test"));
    }

    #[test]
    fn test_parse_kiro_error_body_null_reason() {
        let (reason, message) = parse_kiro_error_body(r#"{"message":"Test","reason":null}"#);
        assert!(reason.is_none(), "null reason should be None");
        assert_eq!(message.as_deref(), Some("Test"));
    }
}
