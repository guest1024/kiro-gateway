#![allow(dead_code)]
use axum::{
    body::Body,
    extract::Request,
    middleware::Next,
    response::Response,
};
use bytes::Bytes;
use http_body_util::BodyExt;
use std::sync::Arc;
use crate::debug_logger::DebugLogger;

const LOGGED_ENDPOINTS: &[&str] = &[
    "/v1/chat/completions",
    "/v1/messages",
];

pub async fn debug_logging_middleware(
    request: Request,
    next: Next,
) -> Response {
    next.run(request).await
}

pub async fn debug_logging_middleware_with_logger(
    logger: Arc<DebugLogger>,
    request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path().to_string();

    if !LOGGED_ENDPOINTS.contains(&path.as_str()) || !logger.is_enabled() {
        return next.run(request).await;
    }

    let request_id = format!("req_{}", uuid::Uuid::new_v4().simple());
    logger.prepare_request(&request_id).await;

    let (parts, body) = request.into_parts();
    let body_bytes = match body.collect().await {
        Ok(collected) => collected.to_bytes(),
        Err(_) => Bytes::new(),
    };

    if !body_bytes.is_empty() {
        logger.log_client_request(&body_bytes).await;
    }

    let request = Request::from_parts(parts, Body::from(body_bytes));
    let response = next.run(request).await;

    let status = response.status().as_u16();
    if status >= 400 {
        logger.flush_on_error(status).await;
    }

    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_logged_endpoints() {
        assert!(LOGGED_ENDPOINTS.contains(&"/v1/chat/completions"));
        assert!(LOGGED_ENDPOINTS.contains(&"/v1/messages"));
        assert!(!LOGGED_ENDPOINTS.contains(&"/health"));
        assert!(!LOGGED_ENDPOINTS.contains(&"/v1/models"));
    }
}
