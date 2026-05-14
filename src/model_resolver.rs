use std::sync::Arc;
use tokio::sync::RwLock;
use std::collections::HashSet;

pub struct ModelResolver {
    cache: Arc<RwLock<HashSet<String>>>,
    hidden_models: Vec<String>,
}

impl ModelResolver {
    pub fn new() -> Self {
        Self {
            cache: Arc::new(RwLock::new(HashSet::new())),
            hidden_models: vec![
                "claude-sonnet-4.5".to_string(),
                "claude-haiku-4.5".to_string(),
                "claude-sonnet-4".to_string(),
                "claude-3.7-sonnet".to_string(),
            ],
        }
    }
    
    pub async fn resolve(&self, name: &str) -> String {
        let normalized = normalize_model_name(name);
        
        let cache = self.cache.read().await;
        if cache.contains(&normalized) {
            return normalized;
        }
        drop(cache);
        
        if self.hidden_models.contains(&normalized) {
            return normalized;
        }
        
        normalized
    }
    
    pub async fn add_to_cache(&self, models: Vec<String>) {
        let mut cache = self.cache.write().await;
        for model in models {
            cache.insert(normalize_model_name(&model));
        }
    }
}

pub fn normalize_model_name(name: &str) -> String {
    let mut result = name.to_string();
    
    if let Some(pos) = result.rfind('-') {
        if let Some(after_dash) = result.get(pos + 1..) {
            if after_dash.len() == 8 && after_dash.chars().all(|c| c.is_ascii_digit()) {
                result = result[..pos].to_string();
            }
        }
    }
    
    if let Some(last_dash) = result.rfind('-') {
        let before = &result[..last_dash];
        let after = &result[last_dash + 1..];
        
        if after.len() == 1 && after.chars().all(|c| c.is_ascii_digit()) {
            result = format!("{}.{}", before, after);
        }
    }
    
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_model_name() {
        assert_eq!(
            normalize_model_name("claude-haiku-4-5-20251001"),
            "claude-haiku-4.5"
        );
        
        assert_eq!(
            normalize_model_name("claude-haiku-4-5"),
            "claude-haiku-4.5"
        );
        
        assert_eq!(
            normalize_model_name("claude-sonnet-4.5"),
            "claude-sonnet-4.5"
        );
        
        assert_eq!(
            normalize_model_name("claude-3.7-sonnet"),
            "claude-3.7-sonnet"
        );
    }
    
    #[tokio::test]
    async fn test_model_resolver() {
        let resolver = ModelResolver::new();
        
        let resolved = resolver.resolve("claude-haiku-4-5-20251001").await;
        assert_eq!(resolved, "claude-haiku-4.5");
        
        let resolved = resolver.resolve("claude-sonnet-4.5").await;
        assert_eq!(resolved, "claude-sonnet-4.5");
    }
}
