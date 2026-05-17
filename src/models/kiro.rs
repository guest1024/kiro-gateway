use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
pub struct KiroPayload {
    #[serde(rename = "conversationState")]
    pub conversation_state: ConversationState,
    
    #[serde(rename = "profileArn", skip_serializing_if = "Option::is_none")]
    pub profile_arn: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConversationState {
    #[serde(rename = "chatTriggerType")]
    pub chat_trigger_type: String,
    
    #[serde(rename = "conversationId")]
    pub conversation_id: String,
    
    #[serde(rename = "currentMessage")]
    pub current_message: CurrentMessage,
    
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<HistoryMessage>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CurrentMessage {
    #[serde(rename = "userInputMessage")]
    pub user_input_message: UserInputMessage,
}

#[derive(Debug, Clone, Serialize)]
pub struct UserInputMessage {
    pub content: String,
    
    #[serde(rename = "modelId")]
    pub model_id: String,
    
    pub origin: String,
    
    #[serde(skip_serializing_if = "Option::is_none")]
    pub images: Option<Vec<KiroImage>>,
    
    #[serde(rename = "userInputMessageContext", skip_serializing_if = "Option::is_none")]
    pub user_input_message_context: Option<UserInputMessageContext>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UserInputMessageContext {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<ToolSpecification>>,
    
    #[serde(rename = "toolResults", skip_serializing_if = "Option::is_none")]
    pub tool_results: Option<Vec<ToolResultMessage>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolSpecification {
    #[serde(rename = "toolSpecification")]
    pub tool_specification: ToolSpec,
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    
    #[serde(rename = "inputSchema")]
    pub input_schema: InputSchema,
}

#[derive(Debug, Clone, Serialize)]
pub struct InputSchema {
    pub json: serde_json::Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolResultMessage {
    pub content: Vec<ToolResultContent>,
    pub status: String,
    
    #[serde(rename = "toolUseId")]
    pub tool_use_id: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolResultContent {
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct KiroImage {
    pub format: String,
    pub source: ImageSourceBytes,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImageSourceBytes {
    pub bytes: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum HistoryMessage {
    UserInput { 
        #[serde(rename = "userInputMessage")]
        user_input_message: UserInputMessage 
    },
    AssistantResponse { 
        #[serde(rename = "assistantResponseMessage")]
        assistant_response_message: AssistantResponseMessage 
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct AssistantResponseMessage {
    pub content: String,
    
    #[serde(rename = "toolUses", skip_serializing_if = "Option::is_none")]
    pub tool_uses: Option<Vec<ToolUse>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolUse {
    pub name: String,
    pub input: serde_json::Value,
    
    #[serde(rename = "toolUseId")]
    pub tool_use_id: String,
}

#[derive(Debug, Clone, Deserialize)]
#[allow(dead_code)]
pub struct KiroResponse {
    pub content: Option<String>,
    
    #[serde(rename = "inputTokens")]
    pub input_tokens: Option<u32>,
    
    #[serde(rename = "outputTokens")]
    pub output_tokens: Option<u32>,
    
    #[serde(rename = "contextWindowPercentage")]
    pub context_window_percentage: Option<f32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_kiro_payload_serialization() {
        let payload = KiroPayload {
            conversation_state: ConversationState {
                chat_trigger_type: "MANUAL".to_string(),
                conversation_id: "test-123".to_string(),
                current_message: CurrentMessage {
                    user_input_message: UserInputMessage {
                        content: "Hello".to_string(),
                        model_id: "claude-sonnet-4.5".to_string(),
                        origin: "AI_EDITOR".to_string(),
                        images: None,
                        user_input_message_context: None,
                    },
                },
                history: vec![],
            },
            profile_arn: None,
        };
        
        let json = serde_json::to_string(&payload).unwrap();
        assert!(json.contains("conversationState"));
        assert!(json.contains("chatTriggerType"));
    }
}
