use crate::auth::AuthManager;
use crate::error::Result;
use serde::Deserialize;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

const CACHE_TTL_SECS: u64 = 3600;
const LIST_MODELS_ENDPOINT: &str = "/ListAvailableModels";

const FALLBACK_MODELS: &[&str] = &[
    "auto",
    "claude-sonnet-4.5",
    "claude-haiku-4.5",
    "claude-sonnet-4",
    "claude-3.7-sonnet",
    "claude-opus-4.5",
];

const HIDDEN_MODELS: &[&str] = &[
    "glm-5",
    "deepseek-v3.2",
    "minimax-m2.5",
    "minimax-m2.1",
    "qwen3-coder-next",
];

#[allow(dead_code)]
const HIDDEN_MODELS_WITH_INTERNAL_ID: &[(&str, &str)] =
    &[("claude-3.7-sonnet", "CLAUDE_3_7_SONNET_20250219_V1_0")];

const HIDDEN_FROM_LIST: &[&str] = &["auto"];

const MODEL_ALIASES: &[(&str, &str)] = &[("auto-kiro", "auto")];

#[derive(Debug, Deserialize)]
struct ListModelsResponse {
    models: Vec<ModelEntry>,
}

#[derive(Debug, Deserialize)]
struct ModelEntry {
    #[serde(rename = "modelId")]
    model_id: String,
}

#[derive(Debug, Clone)]
pub struct ModelInfo {
    pub model_id: String,
}

struct CacheState {
    models: Vec<ModelInfo>,
    fetched_at: Option<Instant>,
}

pub struct ModelResolver {
    cache: Arc<RwLock<CacheState>>,
    auth_manager: Arc<AuthManager>,
    region: String,
    profile_arn: Option<String>,
}

impl ModelResolver {
    pub fn new(auth_manager: Arc<AuthManager>, region: String) -> Self {
        Self::with_profile_arn(auth_manager, region, None)
    }

    pub fn with_profile_arn(
        auth_manager: Arc<AuthManager>,
        region: String,
        profile_arn: Option<String>,
    ) -> Self {
        let initial_models: Vec<ModelInfo> = FALLBACK_MODELS
            .iter()
            .chain(HIDDEN_MODELS.iter())
            .map(|id| ModelInfo {
                model_id: id.to_string(),
            })
            .chain(
                HIDDEN_MODELS_WITH_INTERNAL_ID
                    .iter()
                    .map(|(display, _)| ModelInfo {
                        model_id: display.to_string(),
                    }),
            )
            .collect();

        Self {
            cache: Arc::new(RwLock::new(CacheState {
                models: initial_models,
                fetched_at: None,
            })),
            auth_manager,
            region,
            profile_arn,
        }
    }

    pub async fn resolve(&self, name: &str) -> String {
        let resolved = resolve_alias(name);
        let normalized = normalize_model_name(resolved);

        for (display, internal) in HIDDEN_MODELS_WITH_INTERNAL_ID {
            if *display == normalized {
                return internal.to_string();
            }
        }

        normalized
    }

    pub async fn list_models(&self) -> Vec<ModelInfo> {
        self.refresh_if_stale().await;
        let cache = self.cache.read().await;
        cache
            .models
            .iter()
            .filter(|m| !is_hidden_from_list(&m.model_id))
            .cloned()
            .collect()
    }

    async fn refresh_if_stale(&self) {
        let needs_refresh = {
            let cache = self.cache.read().await;
            match cache.fetched_at {
                None => true,
                Some(t) => t.elapsed() > Duration::from_secs(CACHE_TTL_SECS),
            }
        };

        if needs_refresh {
            if let Err(e) = self.fetch_and_update().await {
                tracing::warn!(
                    "Failed to refresh model list: {}. Using cached/fallback.",
                    e
                );
            }
        }
    }

    async fn fetch_and_update(&self) -> Result<()> {
        let token = self.auth_manager.get_valid_token().await?;
        let base_url = std::env::var("KIRO_API_BASE_URL")
            .unwrap_or_else(|_| format!("https://q.{}.amazonaws.com", self.region));
        let url = format!("{}{}", base_url.trim_end_matches('/'), LIST_MODELS_ENDPOINT);

        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .map_err(|e| crate::error::Error::Internal(e.to_string()))?;

        let mut query_params = vec![("origin", "AI_EDITOR".to_string())];
        if let Some(ref arn) = self.profile_arn {
            query_params.push(("profileArn", arn.clone()));
        }

        let response = client
            .get(&url)
            .bearer_auth(&token)
            .query(&query_params)
            .send()
            .await
            .map_err(|e| crate::error::Error::Network(e.to_string()))?;

        if !response.status().is_success() {
            return Err(crate::error::Error::KiroApi {
                status: response.status().as_u16(),
                message: response.text().await.unwrap_or_default(),
            });
        }

        let data: ListModelsResponse = response
            .json()
            .await
            .map_err(|e| crate::error::Error::Internal(format!("Failed to parse models: {}", e)))?;

        let mut models: Vec<ModelInfo> = data
            .models
            .into_iter()
            .map(|m| ModelInfo {
                model_id: normalize_model_name(&m.model_id),
            })
            .collect();

        for hidden in HIDDEN_MODELS {
            let id = hidden.to_string();
            if !models.iter().any(|m| m.model_id == id) {
                models.push(ModelInfo { model_id: id });
            }
        }

        for (display, _) in HIDDEN_MODELS_WITH_INTERNAL_ID {
            let id = display.to_string();
            if !models.iter().any(|m| m.model_id == id) {
                models.push(ModelInfo { model_id: id });
            }
        }

        let count = models.len();
        {
            let mut cache = self.cache.write().await;
            cache.models = models;
            cache.fetched_at = Some(Instant::now());
        }

        tracing::info!("Model list refreshed: {} models", count);
        Ok(())
    }

    pub fn spawn_background_refresh(self: Arc<Self>) {
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(CACHE_TTL_SECS)).await;
                if let Err(e) = self.fetch_and_update().await {
                    tracing::warn!("Background model refresh failed: {}", e);
                }
            }
        });
    }
}

pub fn resolve_alias(name: &str) -> &str {
    let env_aliases = std::env::var("MODEL_ALIASES").unwrap_or_default();
    if !env_aliases.is_empty() {
        for pair in env_aliases.split(',') {
            let parts: Vec<&str> = pair.trim().splitn(2, '=').collect();
            if parts.len() == 2 && parts[0].trim() == name {
                return Box::leak(parts[1].trim().to_string().into_boxed_str());
            }
        }
    }

    for (alias, target) in MODEL_ALIASES {
        if *alias == name {
            return target;
        }
    }
    name
}

fn is_hidden_from_list(model_id: &str) -> bool {
    let env_hidden = std::env::var("HIDDEN_FROM_LIST").unwrap_or_default();
    if !env_hidden.is_empty() {
        return env_hidden.split(',').any(|h| h.trim() == model_id);
    }
    HIDDEN_FROM_LIST.contains(&model_id)
}

pub fn normalize_model_name(name: &str) -> String {
    let mut result = name.to_string();
    let lower = result.to_lowercase();

    // Pattern: inverted format with suffix - claude-{major}.{minor}-{family}-{suffix}
    // e.g. claude-4.5-opus-high → claude-opus-4.5
    // Requires suffix to avoid matching claude-3.7-sonnet (already normalized)
    let parts: Vec<&str> = lower.splitn(5, '-').collect();
    if parts.len() >= 4 && parts[0] == "claude" {
        let version_part = parts[1];
        let family = parts[2];
        if version_part.contains('.') && matches!(family, "haiku" | "sonnet" | "opus") {
            return format!("claude-{}-{}", family, version_part);
        }
    }

    // Strip 8-digit date suffix: claude-haiku-4-5-20251001 → claude-haiku-4-5
    if let Some(pos) = result.rfind('-') {
        if let Some(after) = result.get(pos + 1..) {
            if after.len() == 8 && after.chars().all(|c| c.is_ascii_digit()) {
                result = result[..pos].to_string();
            }
        }
    }

    // Convert X-Y minor version ONLY when last two segments are both single digits
    // e.g. claude-haiku-4-5 → claude-haiku-4.5
    // but NOT claude-sonnet-4 → claude-sonnet.4 (only one digit at end)
    let parts: Vec<&str> = result.rsplitn(3, '-').collect();
    if parts.len() >= 2 {
        let last = parts[0];
        let second_last = parts[1];
        if last.len() == 1
            && last.chars().all(|c| c.is_ascii_digit())
            && second_last.len() == 1
            && second_last.chars().all(|c| c.is_ascii_digit())
        {
            let prefix_end = result.len() - last.len() - second_last.len() - 2;
            result = format!("{}-{}.{}", &result[..prefix_end], second_last, last);
        }
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_strips_date() {
        assert_eq!(
            normalize_model_name("claude-haiku-4-5-20251001"),
            "claude-haiku-4.5"
        );
    }

    #[test]
    fn test_normalize_dash_to_dot() {
        assert_eq!(normalize_model_name("claude-haiku-4-5"), "claude-haiku-4.5");
    }

    #[test]
    fn test_normalize_already_dot() {
        assert_eq!(
            normalize_model_name("claude-sonnet-4.5"),
            "claude-sonnet-4.5"
        );
    }

    #[test]
    fn test_normalize_no_change() {
        assert_eq!(
            normalize_model_name("claude-3.7-sonnet"),
            "claude-3.7-sonnet"
        );
    }

    #[test]
    fn test_normalize_auto() {
        assert_eq!(normalize_model_name("auto"), "auto");
    }

    #[test]
    fn test_normalize_single_digit_no_change() {
        assert_eq!(normalize_model_name("claude-sonnet-4"), "claude-sonnet-4");
    }

    #[test]
    fn test_normalize_inverted_with_suffix() {
        assert_eq!(
            normalize_model_name("claude-4.5-opus-high"),
            "claude-opus-4.5"
        );
        assert_eq!(
            normalize_model_name("claude-4.5-sonnet-low"),
            "claude-sonnet-4.5"
        );
        assert_eq!(
            normalize_model_name("claude-4.5-haiku-fast"),
            "claude-haiku-4.5"
        );
    }

    #[test]
    fn test_normalize_inverted_no_suffix_unchanged() {
        assert_eq!(
            normalize_model_name("claude-3.7-sonnet"),
            "claude-3.7-sonnet"
        );
    }

    #[test]
    fn test_resolve_alias() {
        assert_eq!(resolve_alias("auto-kiro"), "auto");
        assert_eq!(resolve_alias("claude-sonnet-4.5"), "claude-sonnet-4.5");
        assert_eq!(resolve_alias("unknown"), "unknown");
    }

    #[tokio::test]
    async fn test_model_resolver_alias() {
        let auth = Arc::new(
            crate::auth::AuthManager::new("test".into(), "us-east-1".into(), None, None, None)
                .unwrap(),
        );
        let resolver = ModelResolver::new(auth, "us-east-1".into());
        let resolved = resolver.resolve("auto-kiro").await;
        assert_eq!(resolved, "auto");
    }
}
