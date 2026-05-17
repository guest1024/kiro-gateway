use super::refresh;
use super::types::{AuthType, Credentials};
use crate::error::{Error, Result};
use reqwest::Client;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{Mutex, RwLock};

const TOKEN_REFRESH_THRESHOLD: u64 = 600;

/// Where credentials were loaded from, so refresh can persist back to the same place.
#[derive(Debug, Clone)]
enum CredsSink {
    None,
    JsonFile(PathBuf),
    Sqlite { db_path: PathBuf, token_key: String },
}

pub struct AuthManager {
    auth_type: AuthType,
    credentials: Arc<RwLock<Credentials>>,
    refresh_lock: Arc<Mutex<()>>,
    http_client: Client,
    sink: CredsSink,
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

        let sink = match creds_file {
            Some(p) => CredsSink::JsonFile(p),
            None => CredsSink::None,
        };

        Ok(Self {
            auth_type,
            credentials: Arc::new(RwLock::new(credentials)),
            refresh_lock: Arc::new(Mutex::new(())),
            http_client: Client::new(),
            sink,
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

        let auth_kind = match self.auth_type {
            AuthType::KiroDesktop => "kiro_desktop",
            AuthType::AwsSsoOidc => "aws_sso_oidc",
            AuthType::KiroCli => "kiro_cli",
        };

        let (new_token, expires_at) =
            match refresh::refresh_token(&self.http_client, self.auth_type, &creds).await {
                Ok(pair) => {
                    metrics::counter!(
                        crate::metrics::TOKEN_REFRESH_TOTAL,
                        "outcome" => "success",
                        "auth_type" => auth_kind,
                    )
                    .increment(1);
                    pair
                }
                Err(e) => {
                    metrics::counter!(
                        crate::metrics::TOKEN_REFRESH_TOTAL,
                        "outcome" => "failure",
                        "auth_type" => auth_kind,
                    )
                    .increment(1);
                    return Err(e);
                }
            };

        {
            let mut creds = self.credentials.write().await;
            creds.access_token = Some(new_token.clone());
            creds.expires_at = Some(expires_at);
        }

        if let Err(e) = self.persist_credentials().await {
            tracing::warn!(error = %e, "Failed to persist refreshed credentials");
        }

        Ok(new_token)
    }

    /// Persist refreshed access_token + expires_at back to whatever store we
    /// loaded them from. No-op if credentials came from a bare REFRESH_TOKEN env.
    async fn persist_credentials(&self) -> Result<()> {
        let creds = self.credentials.read().await.clone();
        match &self.sink {
            CredsSink::None => Ok(()),
            CredsSink::JsonFile(path) => {
                let json = serde_json::to_string_pretty(&creds)?;
                tokio::fs::write(path, json)
                    .await
                    .map_err(|e| Error::Internal(format!("Failed to write credentials: {}", e)))?;
                tracing::debug!(path = %path.display(), "Persisted credentials to JSON file");
                Ok(())
            }
            CredsSink::Sqlite { db_path, token_key } => {
                let db_path = db_path.clone();
                let token_key_for_log = token_key.clone();
                let token_key = token_key.clone();
                tokio::task::spawn_blocking(move || {
                    super::sqlite::save_to_sqlite(&db_path, &token_key, &creds)
                })
                .await
                .map_err(|e| Error::Internal(format!("SQLite write task panicked: {}", e)))??;
                tracing::debug!(key = %token_key_for_log, "Persisted credentials to SQLite");
                Ok(())
            }
        }
    }

    pub async fn load_from_file(path: PathBuf, region: String) -> Result<Self> {
        let content = tokio::fs::read_to_string(&path)
            .await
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
            sink: CredsSink::JsonFile(path),
        })
    }

    pub fn load_from_sqlite_sync(db_path: PathBuf, region: String) -> Result<Self> {
        let sqlite_creds = super::sqlite::load_from_sqlite(&db_path, &region)?;
        let auth_type = if sqlite_creds.credentials.client_id.is_some()
            && sqlite_creds.credentials.client_secret.is_some()
        {
            AuthType::AwsSsoOidc
        } else {
            AuthType::KiroDesktop
        };

        Ok(Self {
            auth_type,
            credentials: Arc::new(RwLock::new(sqlite_creds.credentials)),
            refresh_lock: Arc::new(Mutex::new(())),
            http_client: Client::new(),
            sink: CredsSink::Sqlite {
                db_path,
                token_key: sqlite_creds.token_key,
            },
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
        )
        .unwrap();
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
        )
        .unwrap();
        assert_eq!(manager.auth_type, AuthType::AwsSsoOidc);
    }

    #[tokio::test]
    async fn test_credentials_writeback_format() {
        use std::io::Write;
        use tempfile::NamedTempFile;

        let initial_json = r#"{"refreshToken":"rt_initial","accessToken":"at_old","expiresAt":"2020-01-01T00:00:00.000Z"}"#;
        let mut tmp = NamedTempFile::new().unwrap();
        tmp.write_all(initial_json.as_bytes()).unwrap();
        let path = tmp.path().to_path_buf();

        let manager = AuthManager::load_from_file(path.clone(), "us-east-1".to_string())
            .await
            .unwrap();

        {
            let mut creds = manager.credentials.write().await;
            creds.access_token = Some("at_new".to_string());
            creds.expires_at = Some("2030-01-01T00:00:00.000Z".to_string());
        }
        manager.persist_credentials().await.unwrap();

        let written = tokio::fs::read_to_string(&path).await.unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&written).unwrap();

        assert_eq!(
            parsed["refreshToken"], "rt_initial",
            "refreshToken must be preserved"
        );
        assert_eq!(
            parsed["accessToken"], "at_new",
            "accessToken must be updated"
        );
        assert_eq!(
            parsed["expiresAt"], "2030-01-01T00:00:00.000Z",
            "expiresAt must be updated"
        );
        assert!(
            parsed.get("region").is_none(),
            "region must not be written to file"
        );
    }

    #[tokio::test]
    async fn test_credentials_writeback_sqlite() {
        use tempfile::NamedTempFile;

        let tmp = NamedTempFile::new().unwrap();
        let db_path = tmp.path().to_path_buf();

        {
            let conn = rusqlite::Connection::open(&db_path).unwrap();
            conn.execute_batch("CREATE TABLE auth_kv (key TEXT PRIMARY KEY, value TEXT);")
                .unwrap();
            let initial = serde_json::json!({
                "refresh_token": "rt_seed",
                "access_token": "at_old",
                "expires_at": "2020-01-01T00:00:00.000000+00:00"
            });
            conn.execute(
                "INSERT INTO auth_kv (key, value) VALUES (?1, ?2)",
                rusqlite::params!["kirocli:social:token", initial.to_string()],
            )
            .unwrap();
        }

        let manager =
            AuthManager::load_from_sqlite_sync(db_path.clone(), "us-east-1".to_string()).unwrap();
        assert!(matches!(manager.sink, CredsSink::Sqlite { .. }));

        {
            let mut creds = manager.credentials.write().await;
            creds.access_token = Some("at_new".to_string());
            creds.expires_at = Some("2030-06-01T00:00:00.000000+00:00".to_string());
        }
        manager.persist_credentials().await.unwrap();

        let conn = rusqlite::Connection::open(&db_path).unwrap();
        let value: String = conn
            .query_row(
                "SELECT value FROM auth_kv WHERE key = ?1",
                rusqlite::params!["kirocli:social:token"],
                |row| row.get(0),
            )
            .unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&value).unwrap();

        assert_eq!(
            parsed["refresh_token"], "rt_seed",
            "refresh_token preserved"
        );
        assert_eq!(parsed["access_token"], "at_new", "access_token updated");
        assert_eq!(parsed["expires_at"], "2030-06-01T00:00:00.000000+00:00");
    }

    #[tokio::test]
    async fn test_credentials_writeback_noop_when_no_sink() {
        let manager =
            AuthManager::new("rt".to_string(), "us-east-1".to_string(), None, None, None).unwrap();
        manager
            .persist_credentials()
            .await
            .expect("noop must not error");
    }
}
