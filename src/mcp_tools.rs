#![allow(dead_code)]
use crate::auth::AuthManager;
use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

const MCP_ENDPOINT: &str = "/mcp";
const MCP_TIMEOUT_SECS: u64 = 60;

fn generate_random_id(len: usize) -> String {
    let mut result = String::with_capacity(len);
    while result.len() < len {
        result.push_str(&Uuid::new_v4().simple().to_string());
    }
    result[..len].to_string()
}

#[derive(Debug, Serialize)]
struct McpRequest {
    id: String,
    jsonrpc: String,
    method: String,
    params: McpParams,
}

#[derive(Debug, Serialize)]
struct McpParams {
    name: String,
    arguments: serde_json::Value,
}

#[derive(Debug, Deserialize)]
struct McpResponse {
    result: Option<McpResult>,
    error: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct McpResult {
    content: Vec<McpContent>,
    #[serde(rename = "isError")]
    is_error: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct McpContent {
    #[serde(rename = "type")]
    content_type: String,
    text: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebSearchResult {
    pub title: String,
    pub url: String,
    pub snippet: String,
}

#[derive(Debug, Clone)]
pub struct WebSearchResponse {
    pub tool_use_id: String,
    pub results: Vec<WebSearchResult>,
    pub total_results: u64,
    pub query: String,
}

pub async fn call_web_search(
    query: &str,
    auth_manager: &Arc<AuthManager>,
    region: &str,
) -> Result<WebSearchResponse> {
    let token = auth_manager.get_valid_token().await?;

    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);

    let random_22 = generate_random_id(22);
    let random_8 = generate_random_id(8);
    let request_id = format!(
        "web_search_tooluse_{}_{}_{}",
        random_22, timestamp, random_8
    );
    let tool_use_id = format!("srvtoolu_{}", Uuid::new_v4().simple());

    let mcp_request = McpRequest {
        id: request_id,
        jsonrpc: "2.0".to_string(),
        method: "tools/call".to_string(),
        params: McpParams {
            name: "web_search".to_string(),
            arguments: serde_json::json!({"query": query}),
        },
    };

    let base_url = std::env::var("KIRO_API_BASE_URL")
        .unwrap_or_else(|_| format!("https://q.{}.amazonaws.com", region));
    let url = format!("{}{}", base_url.trim_end_matches('/'), MCP_ENDPOINT);

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(MCP_TIMEOUT_SECS))
        .build()
        .map_err(|e| Error::Internal(e.to_string()))?;

    let response = client
        .post(&url)
        .bearer_auth(&token)
        .header("x-amzn-codewhisperer-optout", "false")
        .header("Content-Type", "application/json")
        .json(&mcp_request)
        .send()
        .await
        .map_err(|e| Error::Network(e.to_string()))?;

    if !response.status().is_success() {
        let status = response.status().as_u16();
        let body = response.text().await.unwrap_or_default();
        return Err(Error::KiroApi {
            status,
            message: format!("MCP API error: {}", body),
        });
    }

    let mcp_response: McpResponse = response
        .json()
        .await
        .map_err(|e| Error::Internal(format!("Failed to parse MCP response: {}", e)))?;

    if let Some(err) = mcp_response.error {
        return Err(Error::KiroApi {
            status: 500,
            message: format!("MCP API returned error: {}", err),
        });
    }

    let result = mcp_response
        .result
        .ok_or_else(|| Error::Internal("MCP response missing result".to_string()))?;

    if result.is_error.unwrap_or(false) {
        return Err(Error::KiroApi {
            status: 500,
            message: "MCP web_search returned isError=true".to_string(),
        });
    }

    let text = result
        .content
        .into_iter()
        .find(|c| c.content_type == "text")
        .and_then(|c| c.text)
        .ok_or_else(|| Error::Internal("MCP response missing text content".to_string()))?;

    let parsed: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| Error::Internal(format!("Failed to parse MCP result text: {}", e)))?;

    let results: Vec<WebSearchResult> = parsed
        .get("results")
        .and_then(|r| serde_json::from_value(r.clone()).ok())
        .unwrap_or_default();

    let total_results = parsed
        .get("totalResults")
        .and_then(|v| v.as_u64())
        .unwrap_or(results.len() as u64);

    tracing::debug!(
        query = query,
        total_results = total_results,
        "MCP web_search completed"
    );

    Ok(WebSearchResponse {
        tool_use_id,
        results,
        total_results,
        query: query.to_string(),
    })
}

pub fn is_web_search_tool(tool_name: &str) -> bool {
    tool_name == "web_search"
}

pub fn format_web_search_result_for_tool_result(response: &WebSearchResponse) -> String {
    let results_json = serde_json::json!({
        "results": response.results,
        "totalResults": response.total_results,
        "query": response.query,
    });
    serde_json::to_string(&results_json).unwrap_or_else(|_| "{}".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_web_search_tool() {
        assert!(is_web_search_tool("web_search"));
        assert!(!is_web_search_tool("get_weather"));
        assert!(!is_web_search_tool(""));
    }

    #[test]
    fn test_generate_random_id_length() {
        let id = generate_random_id(22);
        assert_eq!(id.len(), 22);
        let id2 = generate_random_id(8);
        assert_eq!(id2.len(), 8);
    }

    #[test]
    fn test_format_web_search_result() {
        let response = WebSearchResponse {
            tool_use_id: "srvtoolu_abc".to_string(),
            results: vec![WebSearchResult {
                title: "Test".to_string(),
                url: "https://example.com".to_string(),
                snippet: "A test result".to_string(),
            }],
            total_results: 1,
            query: "test query".to_string(),
        };
        let formatted = format_web_search_result_for_tool_result(&response);
        let parsed: serde_json::Value = serde_json::from_str(&formatted).unwrap();
        assert_eq!(parsed["totalResults"], 1);
        assert_eq!(parsed["query"], "test query");
        assert_eq!(parsed["results"][0]["title"], "Test");
    }
}
