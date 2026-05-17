use crate::converters::core::preprocess_messages;
use crate::converters::tools::{
    process_long_descriptions, sanitize_json_schema, validate_tool_name,
};
use crate::error::{Error, Result};
use crate::models::{
    anthropic::{
        ContentBlock, Message, MessageContent as AnthropicContent, MessagesRequest, SystemPrompt,
        Tool as AnthropicTool,
    },
    kiro::*,
    unified::{Image, MessageContent, MessageRole, ToolResult, UnifiedMessage},
};
use crate::utils::stable_conversation_id_from_anthropic;
use crate::utils::thinking::build_thinking_injection;

fn extract_system_text(system: &Option<SystemPrompt>) -> Option<String> {
    match system {
        None => None,
        Some(SystemPrompt::Text(s)) => {
            if s.is_empty() {
                None
            } else {
                Some(s.clone())
            }
        }
        Some(SystemPrompt::Blocks(blocks)) => {
            let text: String = blocks
                .iter()
                .filter(|b| b.block_type == "text")
                .map(|b| b.text.as_str())
                .collect::<Vec<_>>()
                .join("\n\n");
            if text.is_empty() {
                None
            } else {
                Some(text)
            }
        }
    }
}

fn system_as_str(system: &Option<SystemPrompt>) -> Option<&str> {
    match system {
        Some(SystemPrompt::Text(s)) if !s.is_empty() => Some(s.as_str()),
        _ => None,
    }
}

pub fn convert_anthropic_to_kiro(
    request: MessagesRequest,
    profile_arn: Option<String>,
) -> Result<KiroPayload> {
    let system_prompt = extract_system_text(&request.system);
    let unified_messages = convert_anthropic_messages_to_unified(&request.messages)?;
    let mut processed = preprocess_messages(unified_messages, system_prompt)?;

    if let Some(thinking_cfg) = request.thinking.as_ref() {
        if thinking_cfg.thinking_type == "enabled" {
            let budget = thinking_cfg.budget_tokens.unwrap_or(8000);
            inject_thinking_into_last_user(&mut processed, budget);
        }
    } else if is_fake_reasoning_enabled() {
        inject_thinking_into_last_user(&mut processed, fake_reasoning_max_tokens());
    }

    let conversation_id =
        stable_conversation_id_from_anthropic(system_as_str(&request.system), &request.messages);
    let model_id = request.model.clone();

    let (mut current_message, history) = split_messages_for_kiro(processed, &model_id)?;

    let mut needs_context = false;
    let mut kiro_tools: Option<Vec<ToolSpecification>> = None;

    if let Some(tools) = request.tools.as_ref() {
        let (built, extra_system) = build_kiro_tools(tools)?;
        if !built.is_empty() {
            if let Some(extra) = extra_system {
                let content = current_message.user_input_message.content.clone();
                current_message.user_input_message.content = format!("{}{}", extra, content);
            }
            kiro_tools = Some(built);
            needs_context = true;
        }
    }

    let last_msg_tool_results = collect_tool_results_from_last_user_msg(&request.messages);
    let kiro_tool_results = if !last_msg_tool_results.is_empty() {
        needs_context = true;
        Some(convert_tool_results_to_kiro(&last_msg_tool_results))
    } else {
        None
    };

    if needs_context {
        current_message
            .user_input_message
            .user_input_message_context = Some(UserInputMessageContext {
            tools: kiro_tools,
            tool_results: kiro_tool_results,
        });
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

fn collect_tool_results_from_last_user_msg(messages: &[Message]) -> Vec<ToolResult> {
    let Some(msg) = messages.iter().rev().find(|m| m.role == "user") else {
        return Vec::new();
    };
    let blocks = match &msg.content {
        AnthropicContent::Blocks(b) => b,
        _ => return Vec::new(),
    };
    let mut results = Vec::new();
    for block in blocks {
        if let ContentBlock::ToolResult {
            tool_use_id,
            content,
            is_error,
        } = block
        {
            results.push(ToolResult {
                tool_call_id: tool_use_id.clone(),
                content: content.clone(),
                is_error: is_error.unwrap_or(false),
            });
        }
    }
    results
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

fn convert_tool_results_to_kiro(results: &[ToolResult]) -> Vec<ToolResultMessage> {
    results
        .iter()
        .map(|r| ToolResultMessage {
            content: vec![ToolResultContent {
                text: if r.content.is_empty() {
                    "(empty result)".into()
                } else {
                    r.content.clone()
                },
            }],
            status: if r.is_error {
                "error".into()
            } else {
                "success".into()
            },
            tool_use_id: r.tool_call_id.clone(),
        })
        .collect()
}

fn build_kiro_tools(tools: &[AnthropicTool]) -> Result<(Vec<ToolSpecification>, Option<String>)> {
    let mut validated: Vec<(&AnthropicTool, String)> = Vec::new();
    for tool in tools {
        validate_tool_name(&tool.name).map_err(Error::InvalidRequest)?;
        validated.push((tool, tool.description.clone().unwrap_or_default()));
    }

    let name_desc: Vec<(String, String)> = validated
        .iter()
        .map(|(t, d)| (t.name.clone(), d.clone()))
        .collect();

    let processed = process_long_descriptions(name_desc);

    let kiro_tools: Vec<ToolSpecification> = validated
        .iter()
        .zip(processed.descriptions.iter())
        .map(|((tool, _), (_, desc))| {
            let sanitized = sanitize_json_schema(&tool.input_schema);
            ToolSpecification {
                tool_specification: ToolSpec {
                    name: tool.name.clone(),
                    description: desc.clone(),
                    input_schema: InputSchema { json: sanitized },
                },
            }
        })
        .collect();

    Ok((kiro_tools, processed.extra_system_prompt))
}

fn convert_anthropic_messages_to_unified(messages: &[Message]) -> Result<Vec<UnifiedMessage>> {
    let mut result = Vec::new();
    let last_idx = messages.len().saturating_sub(1);

    for (i, msg) in messages.iter().enumerate() {
        let role = match msg.role.as_str() {
            "user" => MessageRole::User,
            "assistant" => MessageRole::Assistant,
            _ => MessageRole::User,
        };

        let is_last_user = i == last_idx && role == MessageRole::User;
        let (text_content, images, tool_summary) = extract_from_content(&msg.content, is_last_user);

        let mut combined = text_content;
        if !tool_summary.is_empty() {
            if combined.is_empty() {
                combined = tool_summary;
            } else {
                combined = format!("{}\n\n{}", combined, tool_summary);
            }
        }

        if combined.is_empty() && images.is_none() {
            combined = "(empty)".to_string();
        }

        result.push(UnifiedMessage {
            role,
            content: MessageContent::Text(combined),
            tool_calls: None,
            tool_results: None,
            images,
        });
    }
    Ok(result)
}

fn extract_from_content(
    content: &AnthropicContent,
    skip_tool_results: bool,
) -> (String, Option<Vec<Image>>, String) {
    match content {
        AnthropicContent::Text(text) => (text.clone(), None, String::new()),
        AnthropicContent::Blocks(blocks) => {
            let mut texts = Vec::new();
            let mut images = Vec::new();
            let mut tool_summaries = Vec::new();

            for block in blocks {
                match block {
                    ContentBlock::Text { text, .. } => texts.push(text.clone()),
                    ContentBlock::Image { source, .. } => {
                        if source.source_type == "base64" {
                            let format = source
                                .media_type
                                .strip_prefix("image/")
                                .unwrap_or("jpeg")
                                .to_string();
                            images.push(Image {
                                format,
                                data: source.data.clone(),
                            });
                        }
                    }
                    ContentBlock::ToolUse { id, name, input } => {
                        let args = serde_json::to_string(input).unwrap_or_default();
                        tool_summaries.push(format!(
                            "[Called {} with args: {}] (id: {})",
                            name, args, id
                        ));
                    }
                    ContentBlock::ToolResult {
                        tool_use_id,
                        content,
                        ..
                    } => {
                        if skip_tool_results {
                            continue;
                        }
                        tool_summaries
                            .push(format!("[Tool result for {}]: {}", tool_use_id, content));
                    }
                }
            }

            let imgs = if images.is_empty() {
                None
            } else {
                Some(images)
            };
            (texts.join("\n"), imgs, tool_summaries.join("\n"))
        }
    }
}

fn split_messages_for_kiro(
    messages: Vec<UnifiedMessage>,
    model_id: &str,
) -> Result<(CurrentMessage, Vec<HistoryMessage>)> {
    if messages.is_empty() {
        return Ok((
            CurrentMessage {
                user_input_message: UserInputMessage {
                    content: "(empty)".to_string(),
                    model_id: model_id.to_string(),
                    origin: "AI_EDITOR".to_string(),
                    images: None,
                    user_input_message_context: None,
                },
            },
            vec![],
        ));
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
    Ok((
        CurrentMessage {
            user_input_message: UserInputMessage {
                content: last_msg.extract_text(),
                model_id: model_id.to_string(),
                origin: "AI_EDITOR".to_string(),
                images: convert_images_to_kiro(&last_msg.images),
                user_input_message_context: None,
            },
        },
        history,
    ))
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

    #[test]
    fn test_extract_text_content() {
        let content = AnthropicContent::Text("Hello".into());
        let (text, images, tools) = extract_from_content(&content, false);
        assert_eq!(text, "Hello");
        assert!(images.is_none());
        assert!(tools.is_empty());
    }

    #[test]
    fn test_skip_tool_results_when_collected_separately() {
        let content = AnthropicContent::Blocks(vec![ContentBlock::ToolResult {
            tool_use_id: "tool_1".into(),
            content: "Sunny".into(),
            is_error: Some(false),
        }]);
        let (text, _, tools) = extract_from_content(&content, true);
        assert!(text.is_empty());
        assert!(tools.is_empty());
    }

    #[test]
    fn test_collect_tool_results_from_last_msg() {
        let messages = vec![Message {
            role: "user".into(),
            content: AnthropicContent::Blocks(vec![ContentBlock::ToolResult {
                tool_use_id: "id1".into(),
                content: "result text".into(),
                is_error: None,
            }]),
        }];
        let results = collect_tool_results_from_last_user_msg(&messages);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].tool_call_id, "id1");
    }

    #[test]
    fn test_convert_full_request_with_tool_results() {
        let req = MessagesRequest {
            model: "claude-sonnet-4.5".into(),
            messages: vec![
                Message {
                    role: "user".into(),
                    content: AnthropicContent::Text("What's the weather?".into()),
                },
                Message {
                    role: "assistant".into(),
                    content: AnthropicContent::Blocks(vec![ContentBlock::ToolUse {
                        id: "tu_1".into(),
                        name: "get_weather".into(),
                        input: serde_json::json!({"city": "Paris"}),
                    }]),
                },
                Message {
                    role: "user".into(),
                    content: AnthropicContent::Blocks(vec![ContentBlock::ToolResult {
                        tool_use_id: "tu_1".into(),
                        content: "Sunny, 25C".into(),
                        is_error: Some(false),
                    }]),
                },
            ],
            max_tokens: 100,
            system: None,
            temperature: None,
            stream: false,
            tools: None,
            thinking: None,
        };

        let payload = convert_anthropic_to_kiro(req, None).unwrap();
        let ctx = payload
            .conversation_state
            .current_message
            .user_input_message
            .user_input_message_context
            .as_ref()
            .expect("Should have userInputMessageContext");
        let trs = ctx.tool_results.as_ref().expect("Should have tool_results");
        assert_eq!(trs.len(), 1);
        assert_eq!(trs[0].tool_use_id, "tu_1");
        assert_eq!(trs[0].status, "success");
    }

    #[test]
    fn test_build_kiro_tools_sanitizes() {
        let tools = vec![AnthropicTool {
            name: "x".into(),
            description: Some("test".into()),
            input_schema: serde_json::json!({
                "type": "object",
                "required": [],
                "additionalProperties": false
            }),
            cache_control: None,
        }];
        let (kiro, extra) = build_kiro_tools(&tools).unwrap();
        assert!(extra.is_none());
        let s = &kiro[0].tool_specification.input_schema.json;
        assert!(s.get("required").is_none());
        assert!(s.get("additionalProperties").is_none());
    }
}
