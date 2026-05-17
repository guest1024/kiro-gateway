use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct ToolTruncationEntry {
    pub tool_call_id: String,
    pub tool_name: String,
    pub size_bytes: usize,
    pub reason: String,
    pub timestamp: u64,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct ContentTruncationEntry {
    pub message_hash: String,
    pub content_preview: String,
    pub timestamp: u64,
}

#[allow(dead_code)]
pub struct TruncationStateCache {
    tool_cache: Mutex<HashMap<String, ToolTruncationEntry>>,
    content_cache: Mutex<HashMap<String, ContentTruncationEntry>>,
}

#[allow(dead_code)]
impl TruncationStateCache {
    #[allow(dead_code)]
    #[allow(dead_code)]
    pub fn new() -> Self {
        Self {
            tool_cache: Mutex::new(HashMap::new()),
            content_cache: Mutex::new(HashMap::new()),
        }
    }

    pub fn record_tool_truncation(
        &self,
        tool_call_id: &str,
        tool_name: &str,
        size_bytes: usize,
        reason: &str,
    ) {
        let entry = ToolTruncationEntry {
            tool_call_id: tool_call_id.to_string(),
            tool_name: tool_name.to_string(),
            size_bytes,
            reason: reason.to_string(),
            timestamp: now_secs(),
        };
        if let Ok(mut cache) = self.tool_cache.lock() {
            cache.insert(tool_call_id.to_string(), entry);
        }
    }

    pub fn take_tool_truncation(&self, tool_call_id: &str) -> Option<ToolTruncationEntry> {
        self.tool_cache.lock().ok()?.remove(tool_call_id)
    }

    pub fn record_content_truncation(&self, message_hash: &str, content_preview: &str) {
        let entry = ContentTruncationEntry {
            message_hash: message_hash.to_string(),
            content_preview: content_preview.to_string(),
            timestamp: now_secs(),
        };
        if let Ok(mut cache) = self.content_cache.lock() {
            cache.insert(message_hash.to_string(), entry);
        }
    }

    pub fn take_content_truncation(&self, message_hash: &str) -> Option<ContentTruncationEntry> {
        self.content_cache.lock().ok()?.remove(message_hash)
    }

    pub fn has_tool_truncation(&self, tool_call_id: &str) -> bool {
        self.tool_cache
            .lock()
            .map(|c| c.contains_key(tool_call_id))
            .unwrap_or(false)
    }
}

impl Default for TruncationStateCache {
    fn default() -> Self {
        Self::new()
    }
}

#[allow(dead_code)]
pub fn compute_message_hash(content: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(content.as_bytes());
    let hex: String = digest.iter().map(|b| format!("{:02x}", b)).collect();
    hex[..16].to_string()
}

#[allow(dead_code)]
fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_record_and_take_tool_truncation() {
        let cache = TruncationStateCache::new();
        cache.record_tool_truncation("id1", "get_weather", 5000, "missing brace");
        assert!(cache.has_tool_truncation("id1"));
        let entry = cache.take_tool_truncation("id1").unwrap();
        assert_eq!(entry.tool_name, "get_weather");
        assert!(!cache.has_tool_truncation("id1"), "should be consumed");
    }

    #[test]
    fn test_take_nonexistent_returns_none() {
        let cache = TruncationStateCache::new();
        assert!(cache.take_tool_truncation("nonexistent").is_none());
    }

    #[test]
    fn test_record_and_take_content_truncation() {
        let cache = TruncationStateCache::new();
        let hash = compute_message_hash("some content");
        cache.record_content_truncation(&hash, "some content...");
        let entry = cache.take_content_truncation(&hash).unwrap();
        assert_eq!(entry.message_hash, hash);
        assert!(
            cache.take_content_truncation(&hash).is_none(),
            "one-time retrieval"
        );
    }

    #[test]
    fn test_compute_message_hash_stable() {
        let h1 = compute_message_hash("hello world");
        let h2 = compute_message_hash("hello world");
        assert_eq!(h1, h2);
        assert_eq!(h1.len(), 16);
    }

    #[test]
    fn test_compute_message_hash_different() {
        let h1 = compute_message_hash("hello");
        let h2 = compute_message_hash("world");
        assert_ne!(h1, h2);
    }
}
