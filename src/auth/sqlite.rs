#![allow(dead_code, unused_imports)]
use crate::auth::types::{parse_iso8601, Credentials};
use crate::error::{Error, Result};
use std::path::Path;

const SQLITE_TOKEN_KEYS: &[&str] = &[
    "kirocli:social:token",
    "kirocli:odic:token",
    "codewhisperer:odic:token",
];

const SQLITE_REGISTRATION_KEYS: &[&str] = &[
    "kirocli:odic:device-registration",
    "codewhisperer:odic:device-registration",
];

#[derive(Debug)]
pub struct SqliteCredentials {
    pub credentials: Credentials,
    pub token_key: String,
    pub db_path: String,
}

pub fn load_from_sqlite(db_path: &Path, region: &str) -> Result<SqliteCredentials> {
    let conn = rusqlite::Connection::open(db_path)
        .map_err(|e| Error::Config(format!("Failed to open SQLite database: {}", e)))?;

    let mut refresh_token = String::new();
    let mut access_token: Option<String> = None;
    let mut expires_at: Option<String> = None;
    let mut client_id: Option<String> = None;
    let mut client_secret: Option<String> = None;
    let mut sso_region = region.to_string();
    let mut used_token_key = String::new();

    for key in SQLITE_TOKEN_KEYS {
        let result: rusqlite::Result<String> = conn.query_row(
            "SELECT value FROM auth_kv WHERE key = ?1",
            rusqlite::params![key],
            |row| row.get(0),
        );

        match result {
            Ok(value) => {
                if let Ok(data) = serde_json::from_str::<serde_json::Value>(&value) {
                    if let Some(rt) = data.get("refresh_token").and_then(|v| v.as_str()) {
                        refresh_token = rt.to_string();
                    }
                    if let Some(at) = data.get("access_token").and_then(|v| v.as_str()) {
                        access_token = Some(at.to_string());
                    }
                    if let Some(ea) = data.get("expires_at").and_then(|v| v.as_str()) {
                        let normalized = normalize_iso8601(ea);
                        if parse_iso8601(&normalized).is_some() {
                            expires_at = Some(normalized);
                        }
                    }
                    if let Some(r) = data.get("region").and_then(|v| v.as_str()) {
                        sso_region = r.to_string();
                    }
                    used_token_key = key.to_string();
                    tracing::debug!(key = key, "Loaded credentials from SQLite");
                    break;
                }
            }
            Err(rusqlite::Error::QueryReturnedNoRows) => continue,
            Err(e) => {
                tracing::warn!(key = key, error = %e, "Failed to query SQLite key");
                continue;
            }
        }
    }

    if refresh_token.is_empty() {
        return Err(Error::Config(format!(
            "No valid credentials found in SQLite database: {}",
            db_path.display()
        )));
    }

    for key in SQLITE_REGISTRATION_KEYS {
        let result: rusqlite::Result<String> = conn.query_row(
            "SELECT value FROM auth_kv WHERE key = ?1",
            rusqlite::params![key],
            |row| row.get(0),
        );

        match result {
            Ok(value) => {
                if let Ok(data) = serde_json::from_str::<serde_json::Value>(&value) {
                    if let Some(cid) = data.get("client_id").and_then(|v| v.as_str()) {
                        client_id = Some(cid.to_string());
                    }
                    if let Some(cs) = data.get("client_secret").and_then(|v| v.as_str()) {
                        client_secret = Some(cs.to_string());
                    }
                    if let Some(r) = data.get("region").and_then(|v| v.as_str()) {
                        if sso_region == region {
                            sso_region = r.to_string();
                        }
                    }
                    tracing::debug!(key = key, "Loaded device registration from SQLite");
                    break;
                }
            }
            Err(rusqlite::Error::QueryReturnedNoRows) => continue,
            Err(_) => continue,
        }
    }

    let credentials = Credentials {
        refresh_token,
        access_token,
        expires_at,
        client_id,
        client_secret,
        region: sso_region,
    };

    tracing::info!(
        db = %db_path.display(),
        key = %used_token_key,
        "Loaded credentials from kiro-cli SQLite database"
    );

    Ok(SqliteCredentials {
        credentials,
        token_key: used_token_key,
        db_path: db_path.to_string_lossy().to_string(),
    })
}

pub fn save_to_sqlite(db_path: &Path, token_key: &str, credentials: &Credentials) -> Result<()> {
    let conn = rusqlite::Connection::open(db_path)
        .map_err(|e| Error::Internal(format!("Failed to open SQLite for write: {}", e)))?;

    let existing: rusqlite::Result<String> = conn.query_row(
        "SELECT value FROM auth_kv WHERE key = ?1",
        rusqlite::params![token_key],
        |row| row.get(0),
    );

    let mut data: serde_json::Value = match existing {
        Ok(v) => serde_json::from_str(&v).unwrap_or(serde_json::json!({})),
        Err(_) => serde_json::json!({}),
    };

    if let Some(obj) = data.as_object_mut() {
        if let Some(ref at) = credentials.access_token {
            obj.insert("access_token".to_string(), serde_json::json!(at));
        }
        if let Some(ref ea) = credentials.expires_at {
            obj.insert("expires_at".to_string(), serde_json::json!(ea));
        }
    }

    let json = serde_json::to_string(&data)
        .map_err(|e| Error::Internal(format!("Failed to serialize credentials: {}", e)))?;

    conn.execute(
        "INSERT OR REPLACE INTO auth_kv (key, value) VALUES (?1, ?2)",
        rusqlite::params![token_key, json],
    )
    .map_err(|e| Error::Internal(format!("Failed to write to SQLite: {}", e)))?;

    tracing::debug!(key = token_key, "Saved credentials to SQLite");
    Ok(())
}

fn normalize_iso8601(s: &str) -> String {
    let s = s.replace('Z', "+00:00");
    let re = regex::Regex::new(r"(\.\d{6})\d+").unwrap();
    re.replace(&s, "$1").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::NamedTempFile;

    fn create_test_db() -> NamedTempFile {
        let tmp = NamedTempFile::new().unwrap();
        let conn = rusqlite::Connection::open(tmp.path()).unwrap();
        conn.execute_batch(
            "
            CREATE TABLE auth_kv (key TEXT PRIMARY KEY, value TEXT);
            CREATE TABLE state (key TEXT PRIMARY KEY, value TEXT);
        ",
        )
        .unwrap();
        tmp
    }

    #[test]
    fn test_load_from_sqlite_no_credentials() {
        let tmp = create_test_db();
        let result = load_from_sqlite(tmp.path(), "us-east-1");
        assert!(result.is_err(), "should fail with no credentials");
    }

    #[test]
    fn test_load_from_sqlite_with_credentials() {
        let tmp = create_test_db();
        let conn = rusqlite::Connection::open(tmp.path()).unwrap();
        let token_data = serde_json::json!({
            "refresh_token": "rt_test",
            "access_token": "at_test",
            "expires_at": "2030-01-01T00:00:00.000000+00:00",
            "region": "us-east-1"
        });
        conn.execute(
            "INSERT INTO auth_kv (key, value) VALUES (?1, ?2)",
            rusqlite::params!["kirocli:social:token", token_data.to_string()],
        )
        .unwrap();

        let result = load_from_sqlite(tmp.path(), "us-east-1").unwrap();
        assert_eq!(result.credentials.refresh_token, "rt_test");
        assert_eq!(result.credentials.access_token.as_deref(), Some("at_test"));
        assert_eq!(result.token_key, "kirocli:social:token");
    }

    #[test]
    fn test_load_with_device_registration() {
        let tmp = create_test_db();
        let conn = rusqlite::Connection::open(tmp.path()).unwrap();
        let token_data = serde_json::json!({"refresh_token": "rt_test"});
        let reg_data = serde_json::json!({
            "client_id": "cid_test",
            "client_secret": "cs_test",
            "region": "eu-west-1"
        });
        conn.execute(
            "INSERT INTO auth_kv (key, value) VALUES (?1, ?2)",
            rusqlite::params!["kirocli:odic:token", token_data.to_string()],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO auth_kv (key, value) VALUES (?1, ?2)",
            rusqlite::params!["kirocli:odic:device-registration", reg_data.to_string()],
        )
        .unwrap();

        let result = load_from_sqlite(tmp.path(), "us-east-1").unwrap();
        assert_eq!(result.credentials.client_id.as_deref(), Some("cid_test"));
        assert_eq!(result.credentials.client_secret.as_deref(), Some("cs_test"));
        assert_eq!(result.credentials.region, "eu-west-1");
    }

    #[test]
    fn test_normalize_iso8601() {
        let s = "2030-01-01T00:00:00.123456789Z";
        let normalized = normalize_iso8601(s);
        assert!(normalized.contains("+00:00"));
        assert!(!normalized.contains('Z'));
        let digits_after_dot = normalized.split('.').nth(1).unwrap_or("");
        let digit_count = digits_after_dot
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .count();
        assert!(digit_count <= 6, "should truncate to 6 decimal places");
    }
}
