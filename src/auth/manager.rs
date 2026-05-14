use crate::error::{Error, Result};
use super::types::{AuthType, Credentials};
use super::refresh;
use reqwest::Client;
use std::sync::Arc;
use tokio::sync::{RwLock, Mutex};
use std::path::PathBuf;

const TOKEN_REFRESH_THRESHOLD: u64 = 600;

pub struct AuthManager {
    auth_type: AuthType,
    credentials: Arc<RwLock<Credentials>>,
    refresh_lock: Arc<Mutex<()>>,
    http_client: Client,
    creds_file: Option<PathBuf>,
}

impl AuthManager {
    pub fn new(
        refresh_token: String,
        region: String,
        creds_file: Option<PathBuf>,
        client_id: Option<String>,
        client_secret: Option<String>,
    ) -> Result<Self> {
        let auth_type = if client_id.is_some() && client_secret.is_some() {
            AuthType::AwsSsoOidc
        } else {
            AuthType::KiroDesktop
        };
        
        let credentials = Credentials {
            refresh_token,
            access_token: None,
            expires_at: None,
            client_id,
            client_secret,
            region,
        };
        
        Ok(Self {
            auth_type,
            credentials: Arc::new(RwLock::new(credentials)),
            refresh_lock: Arc::new(Mutex::new(())),
            http_client: Client::new(),
            creds_file,
        })
    }
    
    pub async fn get_valid_token(&self) -> Result<String> {
        {
            let creds = self.credentials.read().await;
            if let Some(token) = &creds.access_token {
                if !creds.should_refresh(TOKEN_REFRESH_THRESHOLD) {
                    return Ok(token.clone());
                }
            }
        }
        
        self.refresh_token().await
    }
    
    async fn refresh_token(&self) -> Result<String> {
        let _lock = self.refresh_lock.lock().await;
        
        {
            let creds = self.credentials.read().await;
            if let Some(token) = &creds.access_token {
                if !creds.should_refresh(TOKEN_REFRESH_THRESHOLD) {
                    return Ok(token.clone());
                }
            }
        }
        
        let creds = self.credentials.read().await.clone();
        
        let (new_token, expires_at) = refresh::refresh_token(
            &self.http_client,
            self.auth_type,
            &creds,
        ).await?;
        
        {
            let mut creds = self.credentials.write().await;
            creds.access_token = Some(new_token.clone());
            creds.expires_at = Some(expires_at);
        }
        
        if let Some(ref path) = self.creds_file {
            if let Err(e) = self.save_credentials(path).await {
                tracing::warn!("Failed to save credentials: {}", e);
            }
        }
        
        Ok(new_token)
    }
    
    async fn save_credentials(&self, path: &PathBuf) -> Result<()> {
        let creds = self.credentials.read().await;
        let json = serde_json::to_string_pretty(&*creds)?;
        tokio::fs::write(path, json).await
            .map_err(|e| Error::Internal(format!("Failed to write credentials: {}", e)))?;
        Ok(())
    }
    
    pub async fn load_from_file(path: PathBuf, region: String) -> Result<Self> {
        let content = tokio::fs::read_to_string(&path).await
            .map_err(|e| Error::Config(format!("Failed to read credentials file: {}", e)))?;
        
        let mut credentials: Credentials = serde_json::from_str(&content)
            .map_err(|e| Error::Config(format!("Invalid credentials file: {}", e)))?;
        
        credentials.region = region;
        
        let auth_type = if credentials.client_id.is_some() && credentials.client_secret.is_some() {
            AuthType::AwsSsoOidc
        } else {
            AuthType::KiroDesktop
        };
        
        Ok(Self {
            auth_type,
            credentials: Arc::new(RwLock::new(credentials)),
            refresh_lock: Arc::new(Mutex::new(())),
            http_client: Client::new(),
            creds_file: Some(path),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_auth_manager_creation() {
        let manager = AuthManager::new(
            "test-refresh-token".to_string(),
            "us-east-1".to_string(),
            None,
            None,
            None,
        ).unwrap();
        
        assert_eq!(manager.auth_type, AuthType::KiroDesktop);
    }
    
    #[tokio::test]
    async fn test_auth_type_detection() {
        let manager = AuthManager::new(
            "test-refresh-token".to_string(),
            "us-east-1".to_string(),
            None,
            Some("client-id".to_string()),
            Some("client-secret".to_string()),
        ).unwrap();
        
        assert_eq!(manager.auth_type, AuthType::AwsSsoOidc);
    }
}
