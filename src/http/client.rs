use crate::auth::AuthManager;
use crate::error::{Error, Result};
use reqwest::{Client, Response, StatusCode};
use serde::Serialize;
use std::sync::Arc;
use std::time::Duration;

const MAX_RETRIES: u32 = 3;
const FIRST_TOKEN_MAX_RETRIES: u32 = 3;
const FIRST_TOKEN_TIMEOUT_SECS: u64 = 15;
const STREAMING_READ_TIMEOUT_SECS: u64 = 300;
const REQUEST_TIMEOUT_SECS: u64 = 120;

fn first_token_timeout_secs() -> u64 {
    std::env::var("FIRST_TOKEN_TIMEOUT")
        .ok()
        .and_then(|v| v.parse::<f64>().ok())
        .map(|v| v as u64)
        .unwrap_or(FIRST_TOKEN_TIMEOUT_SECS)
}

fn streaming_read_timeout_secs() -> u64 {
    std::env::var("STREAMING_READ_TIMEOUT")
        .ok()
        .and_then(|v| v.parse::<f64>().ok())
        .map(|v| v as u64)
        .unwrap_or(STREAMING_READ_TIMEOUT_SECS)
}

fn first_token_max_retries() -> u32 {
    std::env::var("FIRST_TOKEN_MAX_RETRIES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(FIRST_TOKEN_MAX_RETRIES)
}
const KIRO_API_BASE: &str = "https://q.{region}.amazonaws.com";

pub struct KiroHttpClient {
    shared_client: Client,
    auth_manager: Arc<AuthManager>,
    region: String,
    base_url_override: Option<String>,
    proxy_url: Option<String>,
    user_agent: String,
}

fn machine_fingerprint() -> String {
    use sha2::{Digest, Sha256};
    let hostname = std::env::var("HOSTNAME")
        .or_else(|_| std::fs::read_to_string("/etc/hostname").map(|s| s.trim().to_string()))
        .unwrap_or_else(|_| "unknown".to_string());
    let username = std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_else(|_| "kiro".to_string());
    let unique = format!("{}-{}-kiro-gateway", hostname, username);
    let digest = Sha256::digest(unique.as_bytes());
    format!("{:x}", digest)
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
        let fingerprint = machine_fingerprint();
        let user_agent = format!(
            "aws-sdk-js/1.0.27 ua/2.1 os/linux lang/rust api/codewhispererstreaming#1.0.27 m/E KiroIDE-0.7.45-{}",
            &fingerprint[..16]
        );

        Ok(Self {
            shared_client,
            auth_manager,
            region,
            base_url_override,
            proxy_url,
            user_agent,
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
            let invocation_id = uuid::Uuid::new_v4().to_string();

            let response = self
                .shared_client
                .post(&url)
                .bearer_auth(&token)
                .header("User-Agent", &self.user_agent)
                .header("x-amz-user-agent", &self.user_agent)
                .header("x-amzn-codewhisperer-optout", "true")
                .header("x-amzn-kiro-agent-mode", "vibe")
                .header("amz-sdk-invocation-id", &invocation_id)
                .header("amz-sdk-request", "attempt=1; max=3")
                .header("Content-Type", "application/json")
                .json(payload)
                .send()
                .await;

            match response {
                Ok(resp) => {
                    let status = resp.status();
                    if status.is_success() {
                        metrics::counter!(
                            crate::metrics::UPSTREAM_REQUESTS_TOTAL,
                            "status_class" => "2xx",
                            "mode" => "non_streaming",
                        )
                        .increment(1);
                        return Ok(resp);
                    }
                    match status {
                        StatusCode::FORBIDDEN => {
                            metrics::counter!(
                                crate::metrics::UPSTREAM_RETRIES_TOTAL,
                                "reason" => "403",
                                "mode" => "non_streaming",
                            )
                            .increment(1);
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
                            metrics::counter!(
                                crate::metrics::UPSTREAM_RETRIES_TOTAL,
                                "reason" => "429",
                                "mode" => "non_streaming",
                            )
                            .increment(1);
                            tracing::warn!(
                                "Got 429, backing off (attempt {}/{})",
                                attempt + 1,
                                MAX_RETRIES
                            );
                            tokio::time::sleep(exponential_backoff(attempt)).await;
                            continue;
                        }
                        s if s.is_server_error() => {
                            metrics::counter!(
                                crate::metrics::UPSTREAM_RETRIES_TOTAL,
                                "reason" => "5xx",
                                "mode" => "non_streaming",
                            )
                            .increment(1);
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
                            let status_u16 = status.as_u16();
                            let class = status_class(status_u16);
                            metrics::counter!(
                                crate::metrics::UPSTREAM_REQUESTS_TOTAL,
                                "status_class" => class,
                                "mode" => "non_streaming",
                            )
                            .increment(1);
                            let body = resp.text().await.unwrap_or_default();
                            return Err(crate::kiro_errors::enhance_kiro_error(status_u16, &body));
                        }
                    }
                }
                Err(e) if e.is_timeout() => {
                    metrics::counter!(
                        crate::metrics::UPSTREAM_RETRIES_TOTAL,
                        "reason" => "timeout",
                        "mode" => "non_streaming",
                    )
                    .increment(1);
                    tracing::warn!("Timeout (attempt {}/{}): {}", attempt + 1, MAX_RETRIES, e);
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

        Err(Error::Internal(format!(
            "Max retries ({}) exceeded",
            MAX_RETRIES
        )))
    }

    pub async fn post_streaming_with_first_token_retry<T: Serialize>(
        &self,
        endpoint: &str,
        payload: &T,
    ) -> Result<Response> {
        let url = self.build_url(endpoint);

        for attempt in 0..first_token_max_retries() {
            let token = self.auth_manager.get_valid_token().await?;

            let mut builder = Client::builder()
                .timeout(Duration::from_secs(streaming_read_timeout_secs()))
                .pool_max_idle_per_host(0);

            if let Some(ref p) = self.proxy_url {
                let proxy = reqwest::Proxy::all(p)
                    .map_err(|e| Error::Internal(format!("Invalid proxy URL '{}': {}", p, e)))?;
                builder = builder.proxy(proxy);
            }

            let per_request_client = builder
                .build()
                .map_err(|e| Error::Internal(format!("Failed to build streaming client: {}", e)))?;

            let invocation_id = uuid::Uuid::new_v4().to_string();
            let send_result = per_request_client
                .post(&url)
                .bearer_auth(&token)
                .header("User-Agent", &self.user_agent)
                .header("x-amz-user-agent", &self.user_agent)
                .header("x-amzn-codewhisperer-optout", "true")
                .header("x-amzn-kiro-agent-mode", "vibe")
                .header("amz-sdk-invocation-id", &invocation_id)
                .header("amz-sdk-request", "attempt=1; max=3")
                .header("Content-Type", "application/json")
                .json(payload)
                .send()
                .await;

            let response = match send_result {
                Ok(r) => r,
                Err(e) if e.is_timeout() => {
                    metrics::counter!(
                        crate::metrics::UPSTREAM_RETRIES_TOTAL,
                        "reason" => "timeout",
                        "mode" => "streaming",
                    )
                    .increment(1);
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
                    metrics::counter!(
                        crate::metrics::UPSTREAM_RETRIES_TOTAL,
                        "reason" => "403",
                        "mode" => "streaming",
                    )
                    .increment(1);
                    tracing::warn!("Stream got 403, refreshing token");
                    let _ = self.auth_manager.get_valid_token().await;
                    tokio::time::sleep(exponential_backoff(attempt)).await;
                    continue;
                }
                if status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
                    let reason = if status == StatusCode::TOO_MANY_REQUESTS {
                        "429"
                    } else {
                        "5xx"
                    };
                    metrics::counter!(
                        crate::metrics::UPSTREAM_RETRIES_TOTAL,
                        "reason" => reason,
                        "mode" => "streaming",
                    )
                    .increment(1);
                    tracing::warn!(
                        "Stream got {}, retrying (attempt {}/{})",
                        status,
                        attempt + 1,
                        FIRST_TOKEN_MAX_RETRIES
                    );
                    tokio::time::sleep(exponential_backoff(attempt)).await;
                    continue;
                }
                let class = status_class(status.as_u16());
                metrics::counter!(
                    crate::metrics::UPSTREAM_REQUESTS_TOTAL,
                    "status_class" => class,
                    "mode" => "streaming",
                )
                .increment(1);
                let body = response.text().await.unwrap_or_default();
                return Err(Error::KiroApi {
                    status: status.as_u16(),
                    message: body,
                });
            }

            metrics::counter!(
                crate::metrics::UPSTREAM_REQUESTS_TOTAL,
                "status_class" => "2xx",
                "mode" => "streaming",
            )
            .increment(1);
            return Ok(response);
        }

        Err(Error::Network(format!(
            "Streaming request failed after {} attempts",
            FIRST_TOKEN_MAX_RETRIES
        )))
    }

    pub fn first_token_timeout() -> Duration {
        Duration::from_secs(first_token_timeout_secs())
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

fn status_class(code: u16) -> &'static str {
    match code {
        100..=199 => "1xx",
        200..=299 => "2xx",
        300..=399 => "3xx",
        400..=499 => "4xx",
        500..=599 => "5xx",
        _ => "other",
    }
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
            AuthManager::new("test".into(), "us-east-1".into(), None, None, None).unwrap(),
        );
        let client = KiroHttpClient::new(auth, "us-east-1".into()).unwrap();
        assert_eq!(
            client.build_url("/generateAssistantResponse"),
            "https://q.us-east-1.amazonaws.com/generateAssistantResponse"
        );
    }
}
