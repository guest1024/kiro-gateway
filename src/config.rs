use serde::Deserialize;
use std::net::SocketAddr;
use std::path::PathBuf;

#[derive(Debug, Clone, Deserialize)]
#[allow(dead_code)]
pub struct Config {
    #[serde(default = "default_host")]
    pub host: String,

    #[serde(default = "default_port")]
    pub port: u16,

    pub proxy_api_key: String,

    #[serde(default = "default_region")]
    pub kiro_region: String,

    pub kiro_api_region: Option<String>,

    #[serde(default)]
    pub debug: bool,

    pub kiro_creds_file: Option<PathBuf>,

    pub refresh_token: Option<String>,

    pub kiro_cli_db_file: Option<PathBuf>,

    pub profile_arn: Option<String>,

    pub vpn_proxy_url: Option<String>,

    #[serde(default)]
    pub fake_reasoning_enabled: bool,

    #[serde(default = "default_fake_reasoning_max_tokens")]
    pub fake_reasoning_max_tokens: u32,

    #[serde(default)]
    pub account_system: bool,

    pub credentials_file: Option<std::path::PathBuf>,
}

impl Config {
    pub fn load() -> anyhow::Result<Self> {
        dotenvy::dotenv().ok();

        let config: Config =
            envy::from_env().map_err(|e| anyhow::anyhow!("Failed to load configuration: {}", e))?;

        config.validate()?;

        Ok(config)
    }

    fn validate(&self) -> anyhow::Result<()> {
        if self.proxy_api_key.is_empty() {
            anyhow::bail!("PROXY_API_KEY is required");
        }

        if self.port == 0 {
            anyhow::bail!("PORT must be greater than 0");
        }

        Ok(())
    }

    pub fn socket_addr(&self) -> anyhow::Result<SocketAddr> {
        let addr = format!("{}:{}", self.host, self.port);
        addr.parse()
            .map_err(|e| anyhow::anyhow!("Invalid socket address: {}", e))
    }
}

fn default_host() -> String {
    "0.0.0.0".to_string()
}

fn default_port() -> u16 {
    8000
}

fn default_region() -> String {
    "us-east-1".to_string()
}

fn default_fake_reasoning_max_tokens() -> u32 {
    16000
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Tests in this module mutate process-wide environment variables, so they
    /// must run serially to avoid clobbering each other under cargo's parallel
    /// test runner.
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn test_default_values() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        std::env::set_var("PROXY_API_KEY", "test-key");

        let config = Config::load().unwrap();

        assert_eq!(config.host, "0.0.0.0");
        assert_eq!(config.port, 8000);
        assert_eq!(config.kiro_region, "us-east-1");
        assert_eq!(config.proxy_api_key, "test-key");

        std::env::remove_var("PROXY_API_KEY");
    }

    #[test]
    fn test_missing_api_key() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        std::env::remove_var("PROXY_API_KEY");

        let result = Config::load();
        assert!(result.is_err());
    }
}
