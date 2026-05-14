use crate::auth::AuthManager;
use crate::error::{Error, Result};
use reqwest::{Client, Response, StatusCode};
use std::sync::Arc;
use std::time::Duration;
use serde::Serialize;

const MAX_RETRIES: u32 = 3;
const FIRST_TOKEN_MAX_RETRIES: u32 = 3;
const FIRST_TOKEN_TIMEOUT_SECS: u64 = 15;
const STREAMING_READ_TIMEOUT_SECS: u64 = 60;
const REQUEST_TIMEOUT_SECS: u64 = 120;
const KIRO_API_BASE: &str = "https://q.{region}.amazonaws.com";

pub struct KiroHttpClient {
    shared_client: Client,
    auth_manager: Arc<AuthManager>,
    region: String,
    base_url_override: Option<String>,
    proxy_url: Option<String>,
}

impl KiroHttpClient {
    pub fn new(auth_manager: Arc<AuthManager>, region: String) -> Result<Self> {
        Self::with_proxy(auth_manager, region, None)
    }

    pub fn with_proxy(
        auth_manager: Arc<AuthManager>,
        region: String,
        proxy_url: Option<String>,
    ) -> Result<Self> {
        let mut builder = Client::builder()
            .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
            .pool_idle_timeout(Duration::from_secs(30));

        if let Some(ref p) = proxy_url {
            let proxy = reqwest::Proxy::all(p)
                .map_err(|e| Error::Internal(format!("Invalid proxy URL '{}': {}", p, e)))?;
            builder = builder.proxy(proxy);
            tracing::info!(proxy = %p, "HTTP client using proxy");
        }

        let shared_client = builder
            .build()
            .map_err(|e| Error::Internal(format!("Failed to create HTTP client: {}", e)))?;

        let base_url_override = std::env::var("KIRO_API_BASE_URL").ok();

        Ok(Self {
            shared_client,
            auth_manager,
            region,
            base_url_override,
            proxy_url,
        })
    }

    pub async fn post_with_retry<T: Serialize>(
        &self,
        endpoint: &str,
        payload: &T,
    ) -> Result<Response> {
        let url = self.build_url(endpoint);

        for attempt in 0..MAX_RETRIES {
            let token = self.auth_manager.get_valid_token().await?;

            let response = self
                .shared_client
                .post(&url)
                .bearer_auth(&token)
                .header("x-amzn-codewhisperer-optout", "true")
                .header("Content-Type", "application/json")
                .json(payload)
                .send()
                .await;

            match response {
                Ok(resp) => {
                    let status = resp.status();
                    if status.is_success() {
                        return Ok(resp);
                    }
                    match status {
                        StatusCode::FORBIDDEN => {
                            tracing::warn!(
                                "Got 403, refreshing token (attempt {}/{})",
                                attempt + 1,
                                MAX_RETRIES
                            );
                            let _ = self.auth_manager.get_valid_token().await;
                            tokio::time::sleep(exponential_backoff(attempt)).await;
                            continue;
                        }
                        StatusCode::TOO_MANY_REQUESTS => {
                            tracing::warn!(
                                "Got 429, backing off (attempt {}/{})",
                                attempt + 1,
                                MAX_RETRIES
                            );
                            tokio::time::sleep(exponential_backoff(attempt)).await;
                            continue;
                        }
                        s if s.is_server_error() => {
                            tracing::warn!(
                                "Got {}, retrying (attempt {}/{})",
                                s,
                                attempt + 1,
                                MAX_RETRIES
                            );
                            tokio::time::sleep(exponential_backoff(attempt)).await;
                            continue;
                        }
                        _ => {
                            let body = resp.text().await.unwrap_or_default();
                            return Err(Error::KiroApi {
                                status: status.as_u16(),
                                message: body,
                            });
                        }
                    }
                }
                Err(e) if e.is_timeout() => {
                    tracing::warn!(
                        "Timeout (attempt {}/{}): {}",
                        attempt + 1,
                        MAX_RETRIES,
                        e
                    );
                    if attempt < MAX_RETRIES - 1 {
                        tokio::time::sleep(exponential_backoff(attempt)).await;
                        continue;
                    }
                    return Err(Error::Network(format!(
                        "Request timeout after {} attempts",
                        MAX_RETRIES
                    )));
                }
                Err(e) => return Err(Error::Network(e.to_string())),
            }
        }

        Err(Error::Internal(format!("Max retries ({}) exceeded", MAX_RETRIES)))
    }

    pub async fn post_streaming_with_first_token_retry<T: Serialize>(
        &self,
        endpoint: &str,
        payload: &T,
    ) -> Result<Response> {
        let url = self.build_url(endpoint);

        for attempt in 0..FIRST_TOKEN_MAX_RETRIES {
            let token = self.auth_manager.get_valid_token().await?;

            let mut builder = Client::builder()
                .timeout(Duration::from_secs(STREAMING_READ_TIMEOUT_SECS))
                .pool_max_idle_per_host(0);

            if let Some(ref p) = self.proxy_url {
                let proxy = reqwest::Proxy::all(p)
                    .map_err(|e| Error::Internal(format!("Invalid proxy URL '{}': {}", p, e)))?;
                builder = builder.proxy(proxy);
            }

            let per_request_client = builder
                .build()
                .map_err(|e| Error::Internal(format!("Failed to build streaming client: {}", e)))?;

            let send_result = per_request_client
                .post(&url)
                .bearer_auth(&token)
                .header("x-amzn-codewhisperer-optout", "true")
                .header("Content-Type", "application/json")
                .json(payload)
                .send()
                .await;

            let response = match send_result {
                Ok(r) => r,
                Err(e) if e.is_timeout() => {
                    tracing::warn!(
                        "Stream send timeout (attempt {}/{}): {}",
                        attempt + 1,
                        FIRST_TOKEN_MAX_RETRIES,
                        e
                    );
                    if attempt < FIRST_TOKEN_MAX_RETRIES - 1 {
                        tokio::time::sleep(exponential_backoff(attempt)).await;
                        continue;
                    }
                    return Err(Error::Network(format!(
                        "Stream send timeout after {} attempts",
                        FIRST_TOKEN_MAX_RETRIES
                    )));
                }
                Err(e) => return Err(Error::Network(e.to_string())),
            };

            let status = response.status();
            if !status.is_success() {
                if status == StatusCode::FORBIDDEN {
                    tracing::warn!("Stream got 403, refreshing token");
                    let _ = self.auth_manager.get_valid_token().await;
                    tokio::time::sleep(exponential_backoff(attempt)).await;
                    continue;
                }
                if status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
                    tracing::warn!(
                        "Stream got {}, retrying (attempt {}/{})",
                        status,
                        attempt + 1,
                        FIRST_TOKEN_MAX_RETRIES
                    );
                    tokio::time::sleep(exponential_backoff(attempt)).await;
                    continue;
                }
                let body = response.text().await.unwrap_or_default();
                return Err(Error::KiroApi {
                    status: status.as_u16(),
                    message: body,
                });
            }

            return Ok(response);
        }

        Err(Error::Network(format!(
            "Streaming request failed after {} attempts",
            FIRST_TOKEN_MAX_RETRIES
        )))
    }

    pub fn first_token_timeout() -> Duration {
        Duration::from_secs(FIRST_TOKEN_TIMEOUT_SECS)
    }

    fn build_url(&self, endpoint: &str) -> String {
        if let Some(ref base) = self.base_url_override {
            return format!("{}{}", base.trim_end_matches('/'), endpoint);
        }
        let base = KIRO_API_BASE.replace("{region}", &self.region);
        format!("{}{}", base, endpoint)
    }
}

fn exponential_backoff(attempt: u32) -> Duration {
    let base_ms = 1000u64;
    let delay = base_ms.saturating_mul(2u64.saturating_pow(attempt));
    Duration::from_millis(delay.min(10_000))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_exponential_backoff() {
        assert_eq!(exponential_backoff(0), Duration::from_millis(1000));
        assert_eq!(exponential_backoff(1), Duration::from_millis(2000));
        assert_eq!(exponential_backoff(4), Duration::from_millis(10_000));
    }

    #[test]
    fn test_build_url() {
        let auth = Arc::new(
            AuthManager::new(
                "test".into(),
                "us-east-1".into(),
                None,
                None,
                None,
            )
            .unwrap(),
        );
        let client = KiroHttpClient::new(auth, "us-east-1".into()).unwrap();
        assert_eq!(
            client.build_url("/generateAssistantResponse"),
            "https://q.us-east-1.amazonaws.com/generateAssistantResponse"
        );
    }
}
