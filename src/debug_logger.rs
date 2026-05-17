use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::AsyncWriteExt;
use tokio::sync::Mutex;

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DebugMode {
    Off,
    Errors,
    All,
}

#[allow(dead_code)]
impl DebugMode {
    pub fn from_env() -> Self {
        match std::env::var("DEBUG_MODE").as_deref() {
            Ok("errors") => DebugMode::Errors,
            Ok("all") => DebugMode::All,
            _ => DebugMode::Off,
        }
    }

    pub fn is_enabled(self) -> bool {
        self != DebugMode::Off
    }
}

#[derive(Debug, Default)]
#[allow(dead_code)]
struct RequestBuffer {
    client_request: Option<Vec<u8>>,
    kiro_request: Option<Vec<u8>>,
    raw_response: Vec<u8>,
    request_id: String,
}

#[allow(dead_code)]
pub struct DebugLogger {
    mode: DebugMode,
    debug_dir: PathBuf,
    buffer: Arc<Mutex<RequestBuffer>>,
}

#[allow(dead_code)]
impl DebugLogger {
    pub fn new(mode: DebugMode) -> Self {
        Self {
            mode,
            debug_dir: PathBuf::from("debug_logs"),
            buffer: Arc::new(Mutex::new(RequestBuffer::default())),
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.mode.is_enabled()
    }

    pub async fn prepare_request(&self, request_id: &str) {
        if !self.mode.is_enabled() {
            return;
        }
        let mut buf = self.buffer.lock().await;
        *buf = RequestBuffer {
            request_id: request_id.to_string(),
            ..Default::default()
        };

        if self.mode == DebugMode::All {
            let dir = self.debug_dir.join(sanitize_id(request_id));
            let _ = tokio::fs::create_dir_all(&dir).await;
        }
    }

    pub async fn log_client_request(&self, body: &[u8]) {
        if !self.mode.is_enabled() {
            return;
        }
        if self.mode == DebugMode::All {
            let buf = self.buffer.lock().await;
            let path = self
                .debug_dir
                .join(sanitize_id(&buf.request_id))
                .join("1_client_request.json");
            drop(buf);
            let _ = write_pretty_json(&path, body).await;
        } else {
            self.buffer.lock().await.client_request = Some(body.to_vec());
        }
    }

    pub async fn log_kiro_request(&self, body: &[u8]) {
        if !self.mode.is_enabled() {
            return;
        }
        if self.mode == DebugMode::All {
            let buf = self.buffer.lock().await;
            let path = self
                .debug_dir
                .join(sanitize_id(&buf.request_id))
                .join("2_kiro_request.json");
            drop(buf);
            let _ = write_pretty_json(&path, body).await;
        } else {
            self.buffer.lock().await.kiro_request = Some(body.to_vec());
        }
    }

    pub async fn log_response_chunk(&self, chunk: &[u8]) {
        if !self.mode.is_enabled() {
            return;
        }
        if self.mode == DebugMode::All {
            let buf = self.buffer.lock().await;
            let path = self
                .debug_dir
                .join(sanitize_id(&buf.request_id))
                .join("3_kiro_response.bin");
            drop(buf);
            let _ = append_bytes(&path, chunk).await;
        } else {
            self.buffer
                .lock()
                .await
                .raw_response
                .extend_from_slice(chunk);
        }
    }

    pub async fn flush_on_error(&self, status: u16) {
        if self.mode != DebugMode::Errors {
            return;
        }
        if status < 400 {
            return;
        }

        let buf = self.buffer.lock().await;
        let dir = self
            .debug_dir
            .join(format!("error_{}", sanitize_id(&buf.request_id)));
        drop(buf);

        if let Err(e) = tokio::fs::create_dir_all(&dir).await {
            tracing::warn!("DebugLogger: failed to create dir: {}", e);
            return;
        }

        let buf = self.buffer.lock().await;

        if let Some(ref body) = buf.client_request {
            let _ = write_pretty_json(&dir.join("1_client_request.json"), body).await;
        }
        if let Some(ref body) = buf.kiro_request {
            let _ = write_pretty_json(&dir.join("2_kiro_request.json"), body).await;
        }
        if !buf.raw_response.is_empty() {
            let _ = append_bytes(&dir.join("3_kiro_response.bin"), &buf.raw_response).await;
        }

        tracing::info!(
            request_id = %buf.request_id,
            status = status,
            dir = %dir.display(),
            "Debug logs saved for failed request"
        );
    }
}

#[allow(dead_code)]
fn sanitize_id(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

#[allow(dead_code)]
async fn write_pretty_json(path: &PathBuf, body: &[u8]) -> std::io::Result<()> {
    let content = if let Ok(v) = serde_json::from_slice::<serde_json::Value>(body) {
        serde_json::to_vec_pretty(&v).unwrap_or_else(|_| body.to_vec())
    } else {
        body.to_vec()
    };
    tokio::fs::write(path, content).await
}

#[allow(dead_code)]
async fn append_bytes(path: &PathBuf, data: &[u8]) -> std::io::Result<()> {
    let mut file = tokio::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .await?;
    file.write_all(data).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_debug_mode_from_env() {
        std::env::set_var("DEBUG_MODE", "errors");
        assert_eq!(DebugMode::from_env(), DebugMode::Errors);

        std::env::set_var("DEBUG_MODE", "all");
        assert_eq!(DebugMode::from_env(), DebugMode::All);

        std::env::set_var("DEBUG_MODE", "off");
        assert_eq!(DebugMode::from_env(), DebugMode::Off);

        std::env::remove_var("DEBUG_MODE");
        assert_eq!(DebugMode::from_env(), DebugMode::Off);
    }

    #[test]
    fn test_sanitize_id() {
        assert_eq!(sanitize_id("chatcmpl-abc123"), "chatcmpl-abc123");
        assert_eq!(sanitize_id("msg/bad:chars"), "msg_bad_chars");
    }

    #[tokio::test]
    async fn test_off_mode_does_nothing() {
        let logger = DebugLogger::new(DebugMode::Off);
        logger.prepare_request("test-id").await;
        logger.log_client_request(b"{}").await;
        logger.log_kiro_request(b"{}").await;
        logger.log_response_chunk(b"data").await;
        logger.flush_on_error(500).await;
        let buf = logger.buffer.lock().await;
        assert!(buf.client_request.is_none());
        assert!(buf.raw_response.is_empty());
    }

    #[tokio::test]
    async fn test_errors_mode_buffers_on_success() {
        let logger = DebugLogger::new(DebugMode::Errors);
        logger.prepare_request("test-id").await;
        logger.log_client_request(b"{}").await;
        logger.log_response_chunk(b"chunk1").await;
        logger.flush_on_error(200).await;
        let buf = logger.buffer.lock().await;
        assert!(buf.client_request.is_some(), "should buffer on success");
    }

    #[tokio::test]
    async fn test_errors_mode_accumulates_chunks() {
        let logger = DebugLogger::new(DebugMode::Errors);
        logger.prepare_request("test-id").await;
        logger.log_response_chunk(b"chunk1").await;
        logger.log_response_chunk(b"chunk2").await;
        let buf = logger.buffer.lock().await;
        assert_eq!(&buf.raw_response, b"chunk1chunk2");
    }
}
