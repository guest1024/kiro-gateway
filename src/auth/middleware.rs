use axum::{
    extract::Request,
    http::HeaderMap,
    middleware::Next,
    response::Response,
};
use crate::error::Error;

pub async fn verify_api_key(
    headers: HeaderMap,
    request: Request,
    next: Next,
) -> Result<Response, Error> {
    let expected_key = std::env::var("PROXY_API_KEY")
        .unwrap_or_else(|_| "my-super-secret-password-123".to_string());
    
    let auth_header = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    
    let api_key_header = headers
        .get("x-api-key")
        .and_then(|v| v.to_str().ok());
    
    let provided_key = auth_header.or(api_key_header);
    
    match provided_key {
        Some(key) if key == expected_key => Ok(next.run(request).await),
        Some(_) => Err(Error::Auth("Invalid API key".to_string())),
        None => Err(Error::Auth("Missing API key. Provide Authorization: Bearer <key> or x-api-key: <key>".to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn test_bearer_token_extraction() {
        let mut headers = HeaderMap::new();
        headers.insert("authorization", HeaderValue::from_static("Bearer test-key"));
        
        let auth = headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "));
        
        assert_eq!(auth, Some("test-key"));
    }
}
