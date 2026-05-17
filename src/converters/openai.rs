use crate::converters::core::preprocess_messages;
use crate::converters::tools::{
    process_long_descriptions, sanitize_json_schema, validate_tool_name,
};
use crate::error::{Error, Result};
use crate::models::{
    kiro::*,
    openai::{
        ChatCompletionRequest, ChatMessage, ContentPart, MessageContent as OpenAIContent,
        Tool as OpenAITool, ToolCall as OpenAIToolCall,
    },
    unified::{Image, MessageContent, MessageRole, UnifiedMessage},
};
use crate::utils::stable_conversation_id_from_openai;
use crate::utils::thinking::build_thinking_injection;
use serde_json::Value;

pub fn convert_openai_to_kiro(
    request: ChatCompletionRequest,
    profile_arn: Option<String>,
) -> Result<KiroPayload> {
    let system_prompt = extract_system_prompt(&request.messages);
    let unified_messages = convert_openai_messages_to_unified(&request.messages)?;
    let mut processed = preprocess_messages(unified_messages, system_prompt)?;

    if let Some(ref effort) = request.reasoning_effort {
        let budget = match effort.as_str() {
            "low" => 4000,
            "medium" => 8000,
            "high" => 16000,
            _ => 8000,
        };
        inject_thinking_into_last_user(&mut processed, budget);
    } else if is_fake_reasoning_enabled() {
        let budget = fake_reasoning_max_tokens();
        inject_thinking_into_last_user(&mut processed, budget);
    }

    let conversation_id = stable_conversation_id_from_openai(&request.messages);
    let model_id = request.model.clone();

    let (mut current_message, history) = split_messages_for_kiro(processed, &model_id)?;

    if let Some(tools) = request.tools.as_ref() {
        let (kiro_tools, extra_system) = build_kiro_tools_with_long_desc(tools)?;
        if !kiro_tools.is_empty() {
            if let Some(extra) = extra_system {
                let content = current_message.user_input_message.content.clone();
                current_message.user_input_message.content = format!("{}{}", extra, content);
            }
            let ctx = current_message
                .user_input_message
                .user_input_message_context
                .get_or_insert(UserInputMessageContext {
                    tools: None,
                    tool_results: None,
                });
            ctx.tools = Some(kiro_tools);
        }
    }

    Ok(KiroPayload {
        conversation_state: ConversationState {
            chat_trigger_type: "MANUAL".to_string(),
            conversation_id,
            current_message,
            history,
        },
        profile_arn,
    })
}

fn build_kiro_tools_with_long_desc(
    tools: &[OpenAITool],
) -> Result<(Vec<ToolSpecification>, Option<String>)> {
    let mut validated = Vec::new();
    for tool in tools {
        validate_tool_name(&tool.function.name).map_err(Error::InvalidRequest)?;
        validated.push((
            tool.function.name.clone(),
            tool.function.description.clone().unwrap_or_default(),
            tool.function.parameters.clone(),
        ));
    }

    let name_desc: Vec<(String, String)> = validated
        .iter()
        .map(|(n, d, _)| (n.clone(), d.clone()))
        .collect();

    let processed = process_long_descriptions(name_desc);

    let kiro_tools: Vec<ToolSpecification> = validated
        .iter()
        .zip(processed.descriptions.iter())
        .map(|((name, _, params), (_, desc))| {
            let schema = params
                .as_ref()
                .map(sanitize_json_schema)
                .unwrap_or(Value::Object(Default::default()));
            ToolSpecification {
                tool_specification: ToolSpec {
                    name: name.clone(),
                    description: desc.clone(),
                    input_schema: InputSchema { json: schema },
                },
            }
        })
        .collect();

    Ok((kiro_tools, processed.extra_system_prompt))
}

fn inject_thinking_into_last_user(messages: &mut [UnifiedMessage], budget: u32) {
    if let Some(last_user) = messages
        .iter_mut()
        .rev()
        .find(|m| m.role == MessageRole::User)
    {
        let original = last_user.extract_text();
        let prefix = build_thinking_injection(budget);
        last_user.content = MessageContent::Text(format!("{}{}", prefix, original));
    }
}

fn is_fake_reasoning_enabled() -> bool {
    let val = std::env::var("FAKE_REASONING")
        .unwrap_or_default()
        .to_lowercase();
    !matches!(val.as_str(), "" | "false" | "0" | "no" | "disabled" | "off")
}

fn fake_reasoning_max_tokens() -> u32 {
    std::env::var("FAKE_REASONING_MAX_TOKENS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(4000)
}

fn extract_system_prompt(messages: &[ChatMessage]) -> Option<String> {
    let parts: Vec<String> = messages
        .iter()
        .filter(|msg| msg.role == "system" || msg.role == "developer")
        .filter_map(|msg| match &msg.content {
            Some(OpenAIContent::Text(text)) => Some(text.clone()),
            Some(OpenAIContent::Parts(parts)) => {
                let texts: Vec<String> = parts
                    .iter()
                    .filter_map(|p| match p {
                        ContentPart::Text { text } => Some(text.clone()),
                        _ => None,
                    })
                    .collect();
                if texts.is_empty() {
                    None
                } else {
                    Some(texts.join("\n"))
                }
            }
            None => None,
        })
        .collect();

    if parts.is_empty() {
        None
    } else {
        Some(parts.join("\n\n"))
    }
}

fn convert_openai_messages_to_unified(messages: &[ChatMessage]) -> Result<Vec<UnifiedMessage>> {
    let mut result = Vec::new();
    for msg in messages {
        if msg.role == "system" || msg.role == "developer" {
            continue;
        }

        if msg.role == "tool" {
            let text = match &msg.content {
                Some(OpenAIContent::Text(t)) => t.clone(),
                Some(OpenAIContent::Parts(parts)) => parts
                    .iter()
                    .filter_map(|p| match p {
                        ContentPart::Text { text } => Some(text.clone()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
                None => String::new(),
            };
            let tool_call_id = msg.tool_call_id.clone().unwrap_or_default();
            let formatted = format!("[Tool result for {}]: {}", tool_call_id, text);
            result.push(UnifiedMessage::new_text(MessageRole::User, formatted));
            continue;
        }

        let role = match msg.role.as_str() {
            "user" => MessageRole::User,
            "assistant" => MessageRole::Assistant,
            _ => MessageRole::User,
        };

        let mut text_content = match &msg.content {
            Some(OpenAIContent::Text(t)) => t.clone(),
            Some(OpenAIContent::Parts(parts)) => parts
                .iter()
                .filter_map(|p| match p {
                    ContentPart::Text { text } => Some(text.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n"),
            None => String::new(),
        };

        if role == MessageRole::Assistant {
            if let Some(tcs) = &msg.tool_calls {
                let tool_text = format_assistant_tool_calls(tcs);
                if text_content.is_empty() {
                    text_content = tool_text;
                } else {
                    text_content = format!("{}\n\n{}", text_content, tool_text);
                }
            }
        }

        let images = extract_images(msg);

        result.push(UnifiedMessage {
            role,
            content: MessageContent::Text(text_content),
            tool_calls: None,
            tool_results: None,
            images,
        });
    }
    Ok(result)
}

fn format_assistant_tool_calls(tcs: &[OpenAIToolCall]) -> String {
    tcs.iter()
        .map(|tc| {
            format!(
                "[Called {} with args: {}]",
                tc.function.name, tc.function.arguments
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn extract_images(msg: &ChatMessage) -> Option<Vec<Image>> {
    if let Some(OpenAIContent::Parts(parts)) = &msg.content {
        let images: Vec<Image> = parts
            .iter()
            .filter_map(|part| match part {
                ContentPart::ImageUrl { image_url } => parse_data_url(&image_url.url),
                _ => None,
            })
            .collect();

        if !images.is_empty() {
            return Some(images);
        }
    }
    None
}

fn parse_data_url(url: &str) -> Option<Image> {
    let data_part = url.strip_prefix("data:")?;
    let (media_type, data) = data_part.split_once(";base64,")?;
    let format = media_type
        .strip_prefix("image/")
        .unwrap_or("jpeg")
        .to_string();
    Some(Image {
        format,
        data: data.to_string(),
    })
}

fn split_messages_for_kiro(
    messages: Vec<UnifiedMessage>,
    model_id: &str,
) -> Result<(CurrentMessage, Vec<HistoryMessage>)> {
    if messages.is_empty() {
        let current = CurrentMessage {
            user_input_message: UserInputMessage {
                content: "(empty)".to_string(),
                model_id: model_id.to_string(),
                origin: "AI_EDITOR".to_string(),
                images: None,
                user_input_message_context: None,
            },
        };
        return Ok((current, vec![]));
    }

    let mut history = Vec::new();
    let last_idx = messages.len() - 1;

    for (i, msg) in messages.iter().enumerate() {
        if i == last_idx {
            break;
        }
        let history_msg = match msg.role {
            MessageRole::User => HistoryMessage::UserInput {
                user_input_message: UserInputMessage {
                    content: msg.extract_text(),
                    model_id: model_id.to_string(),
                    origin: "AI_EDITOR".to_string(),
                    images: convert_images_to_kiro(&msg.images),
                    user_input_message_context: None,
                },
            },
            MessageRole::Assistant => HistoryMessage::AssistantResponse {
                assistant_response_message: AssistantResponseMessage {
                    content: msg.extract_text(),
                    tool_uses: None,
                },
            },
            MessageRole::System => continue,
        };
        history.push(history_msg);
    }

    let last_msg = &messages[last_idx];
    let current = CurrentMessage {
        user_input_message: UserInputMessage {
            content: last_msg.extract_text(),
            model_id: model_id.to_string(),
            origin: "AI_EDITOR".to_string(),
            images: convert_images_to_kiro(&last_msg.images),
            user_input_message_context: None,
        },
    };

    Ok((current, history))
}

fn convert_images_to_kiro(images: &Option<Vec<Image>>) -> Option<Vec<KiroImage>> {
    images.as_ref().map(|imgs| {
        imgs.iter()
            .map(|img| KiroImage {
                format: img.format.clone(),
                source: ImageSourceBytes {
                    bytes: img.data.clone(),
                },
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::openai::{FunctionCall, FunctionDefinition};

    #[test]
    fn test_extract_system_prompt() {
        let messages = vec![ChatMessage {
            role: "system".to_string(),
            content: Some(OpenAIContent::Text("You are helpful".to_string())),
            reasoning_content: None,
            name: None,
            tool_calls: None,
            tool_call_id: None,
        }];
        assert_eq!(
            extract_system_prompt(&messages),
            Some("You are helpful".to_string())
        );
    }

    #[test]
    fn test_parse_data_url() {
        let url = "data:image/jpeg;base64,/9j/abc==";
        let img = parse_data_url(url).unwrap();
        assert_eq!(img.format, "jpeg");
        assert_eq!(img.data, "/9j/abc==");
    }

    #[test]
    fn test_build_kiro_tools_validation() {
        let tools = vec![OpenAITool {
            tool_type: "function".to_string(),
            function: FunctionDefinition {
                name: "a".repeat(65),
                description: Some("test".to_string()),
                parameters: None,
            },
        }];
        assert!(build_kiro_tools_with_long_desc(&tools).is_err());
    }

    #[test]
    fn test_build_kiro_tools_success() {
        let tools = vec![OpenAITool {
            tool_type: "function".to_string(),
            function: FunctionDefinition {
                name: "get_weather".to_string(),
                description: Some("Get weather info".to_string()),
                parameters: Some(serde_json::json!({
                    "type": "object",
                    "required": [],
                    "additionalProperties": false,
                    "properties": {"city": {"type": "string"}}
                })),
            },
        }];
        let (result, extra) = build_kiro_tools_with_long_desc(&tools).unwrap();
        assert_eq!(result.len(), 1);
        assert!(extra.is_none());
        let schema = &result[0].tool_specification.input_schema.json;
        assert!(schema.get("required").is_none());
        assert!(schema.get("additionalProperties").is_none());
    }

    #[test]
    fn test_format_tool_calls() {
        let tcs = vec![OpenAIToolCall {
            id: "tc1".to_string(),
            call_type: "function".to_string(),
            function: FunctionCall {
                name: "get_weather".to_string(),
                arguments: r#"{"city":"Paris"}"#.to_string(),
            },
        }];
        let s = format_assistant_tool_calls(&tcs);
        assert!(s.contains("get_weather"));
        assert!(s.contains("Paris"));
    }
}
