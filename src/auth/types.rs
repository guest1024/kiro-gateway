use serde::{Deserialize, Serialize};
use std::time::SystemTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthType {
    KiroDesktop,
    AwsSsoOidc,
    KiroCli,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Credentials {
    pub refresh_token: String,
    pub access_token: Option<String>,
    pub expires_at: Option<SystemTime>,
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
    pub region: String,
}

impl Credentials {
    pub fn is_expired(&self) -> bool {
        match self.expires_at {
            Some(expires_at) => SystemTime::now() >= expires_at,
            None => true,
        }
    }
    
    pub fn should_refresh(&self, threshold_secs: u64) -> bool {
        match self.expires_at {
            Some(expires_at) => {
                let now = SystemTime::now();
                let threshold = std::time::Duration::from_secs(threshold_secs);
                
                match expires_at.duration_since(now) {
                    Ok(remaining) => remaining < threshold,
                    Err(_) => true,
                }
            }
            None => true,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct KiroDesktopTokenResponse {
    #[serde(rename = "accessToken")]
    pub access_token: String,
    
    #[serde(rename = "expiresIn")]
    pub expires_in: u64,
}

#[derive(Debug, Deserialize)]
pub struct AwsSsoTokenResponse {
    pub access_token: String,
    pub expires_in: u64,
    pub token_type: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn test_is_expired() {
        let mut creds = Credentials {
            refresh_token: "test".to_string(),
            access_token: None,
            expires_at: None,
            client_id: None,
            client_secret: None,
            region: "us-east-1".to_string(),
        };
        
        assert!(creds.is_expired());
        
        creds.expires_at = Some(SystemTime::now() + Duration::from_secs(3600));
        assert!(!creds.is_expired());
        
        creds.expires_at = Some(SystemTime::now() - Duration::from_secs(10));
        assert!(creds.is_expired());
    }
    
    #[test]
    fn test_should_refresh() {
        let creds = Credentials {
            refresh_token: "test".to_string(),
            access_token: None,
            expires_at: Some(SystemTime::now() + Duration::from_secs(300)),
            client_id: None,
            client_secret: None,
            region: "us-east-1".to_string(),
        };
        
        assert!(creds.should_refresh(600));
        assert!(!creds.should_refresh(60));
    }
}
