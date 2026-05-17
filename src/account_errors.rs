#![allow(dead_code)]
use crate::error::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorType {
    Fatal,
    Recoverable,
}

pub fn classify_error(status: u16, reason: Option<&str>) -> ErrorType {
    match status {
        402 | 403 | 429 => ErrorType::Recoverable,
        400 => match reason {
            Some("CONTENT_LENGTH_EXCEEDS_THRESHOLD") => ErrorType::Fatal,
            Some("MONTHLY_REQUEST_COUNT") => ErrorType::Recoverable,
            _ => ErrorType::Fatal,
        },
        500..=599 => ErrorType::Recoverable,
        _ => ErrorType::Fatal,
    }
}

pub fn classify_gateway_error(err: &Error) -> ErrorType {
    match err {
        Error::Auth(_) => ErrorType::Recoverable,
        Error::KiroApi { status, message } => {
            let reason = extract_reason_from_message(message);
            classify_error(*status, reason.as_deref())
        }
        Error::Network(_) => ErrorType::Recoverable,
        Error::InvalidRequest(_) => ErrorType::Fatal,
        Error::Internal(_) | Error::Config(_) | Error::Validation(_) => ErrorType::Fatal,
    }
}

fn extract_reason_from_message(message: &str) -> Option<String> {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(message) {
        return v
            .get("reason")
            .and_then(|r| r.as_str())
            .map(|s| s.to_string());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_classify_recoverable() {
        assert_eq!(classify_error(402, None), ErrorType::Recoverable);
        assert_eq!(classify_error(403, None), ErrorType::Recoverable);
        assert_eq!(classify_error(429, None), ErrorType::Recoverable);
        assert_eq!(classify_error(500, None), ErrorType::Recoverable);
        assert_eq!(classify_error(503, None), ErrorType::Recoverable);
    }

    #[test]
    fn test_classify_fatal() {
        assert_eq!(classify_error(400, None), ErrorType::Fatal);
        assert_eq!(classify_error(422, None), ErrorType::Fatal);
        assert_eq!(classify_error(404, None), ErrorType::Fatal);
    }

    #[test]
    fn test_classify_400_with_reason() {
        assert_eq!(
            classify_error(400, Some("CONTENT_LENGTH_EXCEEDS_THRESHOLD")),
            ErrorType::Fatal
        );
        assert_eq!(
            classify_error(400, Some("MONTHLY_REQUEST_COUNT")),
            ErrorType::Recoverable
        );
    }

    #[test]
    fn test_classify_gateway_error() {
        let auth_err = Error::Auth("expired".to_string());
        assert_eq!(classify_gateway_error(&auth_err), ErrorType::Recoverable);

        let invalid_err = Error::InvalidRequest("bad tool name".to_string());
        assert_eq!(classify_gateway_error(&invalid_err), ErrorType::Fatal);

        let kiro_err = Error::KiroApi {
            status: 429,
            message: "rate limit".to_string(),
        };
        assert_eq!(classify_gateway_error(&kiro_err), ErrorType::Recoverable);
    }
}
