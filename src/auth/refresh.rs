use crate::error::{Error, Result};
use super::types::{AuthType, Credentials, KiroDesktopTokenResponse, AwsSsoTokenResponse};
use reqwest::Client;
use std::time::{Duration, SystemTime};

const KIRO_DESKTOP_REFRESH_URL: &str = "https://prod.{region}.auth.desktop.kiro.dev/refreshToken";
const AWS_SSO_TOKEN_URL: &str = "https://oidc.{region}.amazonaws.com/token";

fn kiro_desktop_refresh_url(region: &str) -> String {
    if let Ok(base) = std::env::var("KIRO_AUTH_BASE_URL") {
        return format!("{}/refreshToken", base.trim_end_matches('/'));
    }
    KIRO_DESKTOP_REFRESH_URL.replace("{region}", region)
}

fn aws_sso_token_url(region: &str) -> String {
    if let Ok(base) = std::env::var("KIRO_AUTH_BASE_URL") {
        return format!("{}/token", base.trim_end_matches('/'));
    }
    AWS_SSO_TOKEN_URL.replace("{region}", region)
}

pub async fn refresh_kiro_desktop_token(
    client: &Client,
    refresh_token: &str,
    region: &str,
) -> Result<(String, SystemTime)> {
    let url = kiro_desktop_refresh_url(region);
    
    let response = client
        .post(&url)
        .json(&serde_json::json!({
            "refreshToken": refresh_token
        }))
        .send()
        .await?;
    
    if !response.status().is_success() {
        let status = response.status().as_u16();
        let body = response.text().await.unwrap_or_default();
        return Err(Error::Auth(format!(
            "Token refresh failed: {} - {}",
            status, body
        )));
    }
    
    let token_response: KiroDesktopTokenResponse = response.json().await?;
    let expires_at = SystemTime::now() + Duration::from_secs(token_response.expires_in);
    
    Ok((token_response.access_token, expires_at))
}

pub async fn refresh_aws_sso_token(
    client: &Client,
    credentials: &Credentials,
) -> Result<(String, SystemTime)> {
    let client_id = credentials.client_id.as_ref()
        .ok_or_else(|| Error::Auth("Missing client_id for AWS SSO".to_string()))?;
    
    let client_secret = credentials.client_secret.as_ref()
        .ok_or_else(|| Error::Auth("Missing client_secret for AWS SSO".to_string()))?;
    
    let url = aws_sso_token_url(&credentials.region);
    
    let response = client
        .post(&url)
        .form(&[
            ("grant_type", "refresh_token"),
            ("client_id", client_id),
            ("client_secret", client_secret),
            ("refresh_token", &credentials.refresh_token),
        ])
        .send()
        .await?;
    
    if !response.status().is_success() {
        let status = response.status().as_u16();
        let body = response.text().await.unwrap_or_default();
        return Err(Error::Auth(format!(
            "AWS SSO token refresh failed: {} - {}",
            status, body
        )));
    }
    
    let token_response: AwsSsoTokenResponse = response.json().await?;
    let expires_at = SystemTime::now() + Duration::from_secs(token_response.expires_in);
    
    Ok((token_response.access_token, expires_at))
}

pub async fn refresh_token(
    client: &Client,
    auth_type: AuthType,
    credentials: &Credentials,
) -> Result<(String, SystemTime)> {
    match auth_type {
        AuthType::KiroDesktop => {
            refresh_kiro_desktop_token(client, &credentials.refresh_token, &credentials.region).await
        }
        AuthType::AwsSsoOidc => {
            refresh_aws_sso_token(client, credentials).await
        }
        AuthType::KiroCli => {
            refresh_aws_sso_token(client, credentials).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_url_replacement() {
        let url = KIRO_DESKTOP_REFRESH_URL.replace("{region}", "us-east-1");
        assert_eq!(url, "https://prod.us-east-1.auth.desktop.kiro.dev/refreshToken");
    }
}
