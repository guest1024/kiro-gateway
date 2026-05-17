use crate::{
    converters::convert_anthropic_to_kiro,
    error::{Error, Result},
    models::anthropic::{ContentBlock, MessagesRequest, MessagesResponse, Usage},
    streaming::{
        create_content_block_start_event, create_content_block_stop_event,
        create_message_delta_event_with_cache, create_message_start_event,
        create_message_stop_event, create_text_delta_event, create_thinking_block_start_event,
        create_thinking_delta_event, create_tool_use_block_start_event,
        create_tool_use_input_delta_event, deduplicate_tool_calls, AwsEventStreamParser,
        ParsedEvent,
    },
    utils::thinking::ThinkingParser,
    AppState,
};
use axum::{
    extract::State,
    response::{sse::Event, IntoResponse, Response},
    Json,
};
use futures::stream::{self, StreamExt};
use serde_json::json;
use std::convert::Infallible;
use uuid::Uuid;

pub async fn messages(
    State(state): State<AppState>,
    Json(request): Json<MessagesRequest>,
) -> Result<Response> {
    let request_id = format!("msg_{}", Uuid::new_v4().simple());
    let _display_model = request.model.clone();
    let resolved = state.model_resolver.resolve(&request.model).await;

    let mut req = request;
    req.model = resolved.clone();

    if req.stream {
        handle_streaming(state, req, request_id, resolved).await
    } else {
        handle_non_streaming(state, req, request_id, resolved).await
    }
}

async fn handle_non_streaming(
    state: AppState,
    request: MessagesRequest,
    request_id: String,
    display_model: String,
) -> Result<Response> {
    state.debug_logger.prepare_request(&request_id).await;
    let request = inject_truncation_recovery_anthropic(request, &state);

    let mut kiro_payload = convert_anthropic_to_kiro(request, state.profile_arn.clone())?;
    crate::payload_guards::auto_trim_if_needed(&mut kiro_payload);

    if let Ok(kiro_body) = serde_json::to_vec(&kiro_payload) {
        state.debug_logger.log_kiro_request(&kiro_body).await;
    }

    let response = state
        .http_client
        .post_with_retry("/generateAssistantResponse", &kiro_payload)
        .await?;

    let body_bytes = response
        .bytes()
        .await
        .map_err(|e| Error::Internal(format!("Failed to read body: {}", e)))?;

    state.debug_logger.log_response_chunk(&body_bytes).await;

    let mut parser = AwsEventStreamParser::new();
    let events = parser.feed(&body_bytes);
    let final_events = parser.finalize();

    let mut full_content = String::new();
    let mut thinking_content = String::new();
    let mut tool_calls = Vec::new();
    let mut input_tokens_upstream = 0u32;
    let mut output_tokens = 0u32;
    let mut cache_read: Option<u32> = None;
    let mut cache_creation: Option<u32> = None;

    for ev in events.into_iter().chain(final_events) {
        match ev {
            ParsedEvent::Content(text) => {
                use crate::utils::thinking::ThinkingParser;
                let mut tp = ThinkingParser::new();
                let parsed = tp.feed(&text);
                let final_parsed = tp.finalize();
                let handling = crate::utils::thinking::get_fake_reasoning_handling();
                for p in [parsed, final_parsed] {
                    let (reasoning_out, content_prepend) =
                        crate::utils::thinking::apply_reasoning_handling(
                            p.thinking_content,
                            handling,
                        );
                    if let Some(r) = reasoning_out {
                        thinking_content.push_str(&r);
                    }
                    if let Some(pre) = content_prepend {
                        full_content.push_str(&pre);
                    }
                    if let Some(c) = p.regular_content {
                        full_content.push_str(&c);
                    }
                }
            }
            ParsedEvent::ToolCallComplete(tc) => {
                if let Some(ref trunc) = tc.truncation_info {
                    if crate::utils::truncation::is_enabled() {
                        state.truncation_cache.record_tool_truncation(
                            &tc.id,
                            &tc.function.name,
                            trunc.size_bytes,
                            &trunc.reason,
                        );
                    }
                }
                tool_calls.push(tc);
            }
            ParsedEvent::Usage(u) => {
                output_tokens = u.output_tokens.unwrap_or(u.total_tokens) as u32;
                if let Some(v) = u.input_tokens {
                    input_tokens_upstream = v as u32;
                } else if input_tokens_upstream == 0 {
                    let msg_pairs: Vec<(&str, &str)> = kiro_payload
                        .conversation_state
                        .history
                        .iter()
                        .map(|h| match h {
                            crate::models::kiro::HistoryMessage::UserInput {
                                user_input_message,
                            } => ("user", user_input_message.content.as_str()),
                            crate::models::kiro::HistoryMessage::AssistantResponse {
                                assistant_response_message,
                            } => ("assistant", assistant_response_message.content.as_str()),
                        })
                        .collect();
                    input_tokens_upstream = crate::tokenizer::count_messages_tokens(&msg_pairs);
                }
                if let Some(v) = u.cache_read_input_tokens {
                    cache_read = Some(v as u32);
                }
                if let Some(v) = u.cache_creation_input_tokens {
                    cache_creation = Some(v as u32);
                }
            }
            ParsedEvent::ContextUsage(_) => {}
        }
    }

    let tool_calls = deduplicate_tool_calls(tool_calls);

    let mut content_blocks: Vec<ContentBlock> = Vec::new();
    if !thinking_content.is_empty() {
        let handling = crate::utils::thinking::get_fake_reasoning_handling();
        match handling {
            "remove" => {}
            "pass" => {
                content_blocks.push(ContentBlock::Text {
                    text: format!("<thinking>{}</thinking>", thinking_content),
                    cache_control: None,
                });
            }
            "strip_tags" => {
                content_blocks.push(ContentBlock::Text {
                    text: thinking_content.clone(),
                    cache_control: None,
                });
            }
            _ => {
                content_blocks.push(ContentBlock::ToolUse {
                    id: format!("thinking_{}", uuid::Uuid::new_v4().simple()),
                    name: "__thinking__".to_string(),
                    input: serde_json::json!({"thinking": thinking_content}),
                });
            }
        }
    }
    if !full_content.is_empty() {
        content_blocks.push(ContentBlock::Text {
            text: full_content,
            cache_control: None,
        });
    }
    for tc in &tool_calls {
        let input: serde_json::Value =
            serde_json::from_str(&tc.function.arguments).unwrap_or(json!({}));
        content_blocks.push(ContentBlock::ToolUse {
            id: tc.id.clone(),
            name: tc.function.name.clone(),
            input,
        });
    }

    if content_blocks.is_empty() {
        content_blocks.push(ContentBlock::Text {
            text: String::new(),
            cache_control: None,
        });
    }

    let stop_reason = if !tool_calls.is_empty() {
        "tool_use"
    } else {
        "end_turn"
    };

    let resp = MessagesResponse {
        id: request_id,
        model: display_model,
        response_type: "message".into(),
        role: "assistant".into(),
        content: content_blocks,
        stop_reason: Some(stop_reason.into()),
        usage: Usage {
            input_tokens: input_tokens_upstream,
            output_tokens,
            cache_read_input_tokens: cache_read,
            cache_creation_input_tokens: cache_creation,
        },
    };

    Ok(Json(resp).into_response())
}

async fn handle_streaming(
    state: AppState,
    request: MessagesRequest,
    request_id: String,
    display_model: String,
) -> Result<Response> {
    state.debug_logger.prepare_request(&request_id).await;
    let request = inject_truncation_recovery_anthropic(request, &state);

    let mut kiro_payload = convert_anthropic_to_kiro(request, state.profile_arn.clone())?;
    crate::payload_guards::auto_trim_if_needed(&mut kiro_payload);

    if let Ok(kiro_body) = serde_json::to_vec(&kiro_payload) {
        state.debug_logger.log_kiro_request(&kiro_body).await;
    }

    let response = state
        .http_client
        .post_streaming_with_first_token_retry("/generateAssistantResponse", &kiro_payload)
        .await?;

    let request_id_clone = request_id.clone();
    let model_clone = display_model.clone();

    let header = stream::iter(vec![Ok::<_, Infallible>(create_message_start_event(
        &request_id_clone,
        &model_clone,
    ))]);

    let parser = std::sync::Arc::new(tokio::sync::Mutex::new(AwsEventStreamParser::new()));
    let thinking_parser = std::sync::Arc::new(tokio::sync::Mutex::new(ThinkingParser::new()));
    let next_index = std::sync::Arc::new(tokio::sync::Mutex::new(1u32));
    let usage_capture: std::sync::Arc<
        tokio::sync::Mutex<Option<crate::streaming::parser::UsageInfo>>,
    > = std::sync::Arc::new(tokio::sync::Mutex::new(None));
    let parser_clone = parser.clone();
    let thinking_clone = thinking_parser.clone();
    let next_index_clone = next_index.clone();
    let usage_clone = usage_capture.clone();

    let raw_stream = response.bytes_stream();
    let stream_start = std::time::Instant::now();
    let timed_stream = async_stream::stream! {
        use futures::StreamExt;
        let mut stream = Box::pin(raw_stream);

        let first = tokio::time::timeout(
            crate::http::KiroHttpClient::first_token_timeout(),
            stream.next(),
        ).await;

        match first {
            Ok(Some(Ok(chunk))) => {
                metrics::histogram!(
                    crate::metrics::FIRST_TOKEN_LATENCY,
                    "route" => "/v1/messages",
                )
                .record(stream_start.elapsed().as_secs_f64());
                yield Ok::<bytes::Bytes, std::io::Error>(chunk);
            }
            Ok(Some(Err(e))) => {
                yield Err(std::io::Error::other(e.to_string()));
                return;
            }
            Ok(None) => return,
            Err(_) => {
                tracing::warn!("Anthropic stream first token timeout");
                yield Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "First token timeout",
                ));
                return;
            }
        }

        while let Some(item) = stream.next().await {
            match item {
                Ok(c) => yield Ok(c),
                Err(e) => {
                    yield Err(std::io::Error::other(e.to_string()));
                    return;
                }
            }
        }
    };

    let body_stream = timed_stream.flat_map(move |chunk_result| {
        let parser = parser_clone.clone();
        let thinking = thinking_clone.clone();
        let next_index = next_index_clone.clone();
        let usage_cap = usage_clone.clone();

        let fut = async move {
            let mut output: Vec<std::result::Result<bytes::Bytes, Infallible>> = Vec::new();
            match chunk_result {
                Ok(chunk) => {
                    let mut p = parser.lock().await;
                    let events = p.feed(&chunk);
                    drop(p);
                    for ev in events {
                        match ev {
                            ParsedEvent::Content(text) => {
                                let mut tp = thinking.lock().await;
                                let parsed = tp.feed(&text);
                                drop(tp);

                                let handling =
                                    crate::utils::thinking::get_fake_reasoning_handling();
                                let (reasoning_out, content_prepend) =
                                    crate::utils::thinking::apply_reasoning_handling(
                                        parsed.thinking_content,
                                        handling,
                                    );

                                let mut idx = next_index.lock().await;

                                if let Some(reasoning) = reasoning_out {
                                    if !reasoning.is_empty() {
                                        if *idx == 1 {
                                            output.push(Ok(create_thinking_block_start_event(0)));
                                            *idx = 0;
                                        }
                                        output.push(Ok(create_thinking_delta_event(0, &reasoning)));
                                    }
                                }

                                if parsed.is_last_thinking_chunk && *idx == 0 {
                                    output.push(Ok(create_content_block_stop_event(0)));
                                    *idx = 1;
                                }

                                let combined_content =
                                    match (content_prepend, parsed.regular_content) {
                                        (Some(pre), Some(reg)) => Some(format!("{}{}", pre, reg)),
                                        (Some(pre), None) => Some(pre),
                                        (None, Some(reg)) => Some(reg),
                                        (None, None) => None,
                                    };

                                if let Some(content) = combined_content {
                                    if !content.is_empty() {
                                        if *idx == 1 {
                                            output.push(Ok(create_content_block_start_event()));
                                        }
                                        output.push(Ok(create_text_delta_event(
                                            if *idx == 1 { 0 } else { *idx },
                                            &content,
                                        )));
                                        if *idx == 1 {
                                            *idx = 2;
                                        }
                                    }
                                }
                                drop(idx);
                            }
                            ParsedEvent::Usage(u) => {
                                *usage_cap.lock().await = Some(u);
                            }
                            ParsedEvent::ToolCallComplete(tc) => {
                                let mut idx = next_index.lock().await;
                                if *idx == 1 || *idx == 0 {
                                    if *idx == 0 {
                                        output.push(Ok(create_content_block_stop_event(0)));
                                    }
                                    *idx = 2;
                                }
                                let i = *idx;
                                *idx += 1;
                                drop(idx);
                                output.push(Ok(create_tool_use_block_start_event(
                                    i,
                                    &tc.id,
                                    &tc.function.name,
                                )));
                                output.push(Ok(create_tool_use_input_delta_event(
                                    i,
                                    &tc.function.arguments,
                                )));
                                output.push(Ok(create_content_block_stop_event(i)));
                            }
                            _ => {}
                        }
                    }
                }
                Err(e) => {
                    tracing::error!("Stream error: {}", e);
                }
            }
            stream::iter(output)
        };

        Box::pin(stream::once(fut)).flatten()
    });

    let parser_finalize = parser.clone();
    let thinking_finalize = thinking_parser.clone();
    let next_index_finalize = next_index.clone();
    let finalize = async_stream::stream! {
        let mut tp = thinking_finalize.lock().await;
        let final_thinking = tp.finalize();
        drop(tp);

        let handling = crate::utils::thinking::get_fake_reasoning_handling();
        let (reasoning_out, content_prepend) =
            crate::utils::thinking::apply_reasoning_handling(final_thinking.thinking_content, handling);

        let mut idx = next_index_finalize.lock().await;

        if let Some(reasoning) = reasoning_out {
            if !reasoning.is_empty() {
                if *idx == 1 {
                    yield Ok::<bytes::Bytes, Infallible>(create_thinking_block_start_event(0));
                    *idx = 0;
                }
                yield Ok(create_thinking_delta_event(0, &reasoning));
            }
        }

        let combined = match (content_prepend, final_thinking.regular_content) {
            (Some(pre), Some(reg)) => Some(format!("{}{}", pre, reg)),
            (Some(pre), None) => Some(pre),
            (None, Some(reg)) => Some(reg),
            (None, None) => None,
        };

        if let Some(content) = combined {
            if !content.is_empty() {
                if *idx == 0 {
                    yield Ok(create_content_block_stop_event(0));
                    *idx = 1;
                }
                if *idx == 1 {
                    yield Ok(create_content_block_start_event());
                    yield Ok(create_text_delta_event(0, &content));
                    *idx = 2;
                }
            }
        }

        let mut p = parser_finalize.lock().await;
        let trailing = p.finalize();
        drop(p);
        for ev in trailing {
            if let ParsedEvent::ToolCallComplete(tc) = ev {
                if *idx == 0 {
                    yield Ok(create_content_block_stop_event(0));
                    *idx = 2;
                }
                let i = *idx;
                *idx += 1;
                yield Ok(create_tool_use_block_start_event(i, &tc.id, &tc.function.name));
                yield Ok(create_tool_use_input_delta_event(i, &tc.function.arguments));
                yield Ok(create_content_block_stop_event(i));
            }
        }

        if *idx != 1 {
            let final_block = if *idx == 0 { 0 } else { *idx - 1 };
            yield Ok(create_content_block_stop_event(final_block));
        } else {
            yield Ok(create_content_block_start_event());
            yield Ok(create_content_block_stop_event(0));
        }
        drop(idx);
    };

    let usage_for_trailer = usage_capture.clone();
    let trailer = async_stream::stream! {
        let usage_guard = usage_for_trailer.lock().await;
        let (input_tok, output_tok, cache_read, cache_creation) = match usage_guard.as_ref() {
            Some(u) => (
                u.input_tokens.unwrap_or(0) as u32,
                u.output_tokens.unwrap_or(u.total_tokens) as u32,
                u.cache_read_input_tokens.map(|v| v as u32),
                u.cache_creation_input_tokens.map(|v| v as u32),
            ),
            None => (0, 0, None, None),
        };
        drop(usage_guard);

        yield Ok::<_, Infallible>(create_message_delta_event_with_cache(
            "end_turn",
            input_tok,
            output_tok,
            cache_read,
            cache_creation,
        ));
        yield Ok(create_message_stop_event());
    };

    let combined = header.chain(body_stream).chain(finalize).chain(trailer);

    let sse_stream = combined.map(|res| {
        res.map(|bytes| {
            let s = String::from_utf8_lossy(&bytes).to_string();
            let body = s
                .lines()
                .find_map(|l| l.strip_prefix("data: "))
                .unwrap_or("")
                .to_string();
            let event_name = s
                .lines()
                .find_map(|l| l.strip_prefix("event: "))
                .unwrap_or("message")
                .to_string();
            Event::default().event(event_name).data(body)
        })
    });

    Ok(axum::response::Sse::new(sse_stream).into_response())
}

pub async fn count_tokens(
    State(_state): State<AppState>,
    Json(request): Json<MessagesRequest>,
) -> Result<Response> {
    let input_tokens = estimate_request_tokens(&request);

    tracing::info!(
        model = %request.model,
        messages = request.messages.len(),
        tools = request.tools.as_ref().map(|t| t.len()).unwrap_or(0),
        input_tokens = input_tokens,
        "count_tokens request"
    );

    Ok(Json(serde_json::json!({"input_tokens": input_tokens})).into_response())
}

/// Anthropic billable-token estimate for a `/v1/messages` request body.
///
/// Anthropic's exact tokenizer is proprietary, so we use the same cl100k_base
/// + 1.15 correction factor as the streaming `usage.input_tokens` path.
///
/// Beyond plain text, this also counts pieces the upstream bills but the old
/// implementation silently dropped (tool definitions, tool_use / tool_result
/// blocks, plus a per-image base cost of ~85 tokens per Anthropic docs).
fn estimate_request_tokens(request: &MessagesRequest) -> u32 {
    use crate::models::anthropic::{ContentBlock, MessageContent, SystemPrompt};

    const IMAGE_BASE_TOKENS: u32 = 85;

    let mut msg_pairs: Vec<(&str, String)> = Vec::new();
    let mut extra_image_tokens: u32 = 0;

    if let Some(ref system) = request.system {
        let text = match system {
            SystemPrompt::Text(s) => s.clone(),
            SystemPrompt::Blocks(blocks) => blocks
                .iter()
                .filter(|b| b.block_type == "text")
                .map(|b| b.text.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        };
        if !text.is_empty() {
            msg_pairs.push(("system", text));
        }
    }

    for msg in &request.messages {
        let text = match &msg.content {
            MessageContent::Text(t) => t.clone(),
            MessageContent::Blocks(blocks) => {
                let mut parts: Vec<String> = Vec::with_capacity(blocks.len());
                for block in blocks {
                    match block {
                        ContentBlock::Text { text, .. } => parts.push(text.clone()),
                        ContentBlock::Image { .. } => {
                            extra_image_tokens =
                                extra_image_tokens.saturating_add(IMAGE_BASE_TOKENS);
                        }
                        ContentBlock::ToolUse { name, input, .. } => {
                            let serialized = serde_json::to_string(input).unwrap_or_default();
                            parts.push(format!("{}({})", name, serialized));
                        }
                        ContentBlock::ToolResult { content, .. } => {
                            parts.push(content.clone());
                        }
                    }
                }
                parts.join("\n")
            }
        };
        msg_pairs.push((&msg.role, text));
    }

    if let Some(tools) = request.tools.as_ref() {
        for tool in tools {
            let mut buf = String::new();
            buf.push_str(&tool.name);
            buf.push('\n');
            if let Some(ref desc) = tool.description {
                buf.push_str(desc);
                buf.push('\n');
            }
            if let Ok(schema) = serde_json::to_string(&tool.input_schema) {
                buf.push_str(&schema);
            }
            msg_pairs.push(("tool", buf));
        }
    }

    let pairs_ref: Vec<(&str, &str)> = msg_pairs.iter().map(|(r, c)| (*r, c.as_str())).collect();
    crate::tokenizer::count_messages_tokens(&pairs_ref).saturating_add(extra_image_tokens)
}

fn inject_truncation_recovery_anthropic(
    mut request: MessagesRequest,
    state: &AppState,
) -> MessagesRequest {
    use crate::models::anthropic::{ContentBlock, MessageContent};

    if !crate::utils::truncation::is_enabled() {
        return request;
    }

    for msg in &mut request.messages {
        if msg.role != "user" {
            continue;
        }
        let blocks = match &mut msg.content {
            MessageContent::Blocks(b) => b,
            _ => continue,
        };
        for block in blocks.iter_mut() {
            if let ContentBlock::ToolResult {
                tool_use_id,
                content,
                ..
            } = block
            {
                if let Some(trunc) = state.truncation_cache.take_tool_truncation(tool_use_id) {
                    let recovery_msg = crate::utils::truncation::generate_truncation_tool_result(
                        &trunc.tool_name,
                        tool_use_id,
                        trunc.size_bytes,
                        &trunc.reason,
                    );
                    *content = recovery_msg;
                }
            }
        }
    }

    request
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::anthropic::{
        ContentBlock, Message, MessageContent, MessagesRequest, SystemBlock, SystemPrompt, Tool,
    };

    fn base_request() -> MessagesRequest {
        MessagesRequest {
            model: "claude-sonnet-4-5".to_string(),
            messages: vec![],
            max_tokens: 100,
            system: None,
            temperature: None,
            stream: false,
            tools: None,
            thinking: None,
        }
    }

    #[test]
    fn test_estimate_simple_text_message() {
        let mut req = base_request();
        req.messages.push(Message {
            role: "user".to_string(),
            content: MessageContent::Text("Hello, world!".to_string()),
        });

        let count = estimate_request_tokens(&req);
        assert!(count > 0, "must count text content");
        assert!(count < 50, "short message should stay small");
    }

    #[test]
    fn test_estimate_system_prompt_text_form() {
        let mut req = base_request();
        req.system = Some(SystemPrompt::Text("You are helpful".to_string()));
        req.messages.push(Message {
            role: "user".to_string(),
            content: MessageContent::Text("hi".to_string()),
        });

        let with_system = estimate_request_tokens(&req);

        req.system = None;
        let without_system = estimate_request_tokens(&req);

        assert!(
            with_system > without_system,
            "system prompt must contribute tokens (with={}, without={})",
            with_system,
            without_system
        );
    }

    #[test]
    fn test_estimate_system_prompt_block_form() {
        let mut req = base_request();
        req.system = Some(SystemPrompt::Blocks(vec![
            SystemBlock {
                block_type: "text".to_string(),
                text: "primary system prompt".to_string(),
                cache_control: None,
            },
            SystemBlock {
                block_type: "text".to_string(),
                text: "additional context".to_string(),
                cache_control: None,
            },
        ]));
        req.messages.push(Message {
            role: "user".to_string(),
            content: MessageContent::Text("hi".to_string()),
        });

        let count = estimate_request_tokens(&req);
        assert!(count > 0);
    }

    #[test]
    fn test_estimate_counts_tools() {
        let mut req = base_request();
        req.messages.push(Message {
            role: "user".to_string(),
            content: MessageContent::Text("weather?".to_string()),
        });

        let without_tools = estimate_request_tokens(&req);

        req.tools = Some(vec![Tool {
            name: "get_weather".to_string(),
            description: Some("Get weather for a city".to_string()),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {"city": {"type": "string"}}
            }),
            cache_control: None,
        }]);
        let with_tools = estimate_request_tokens(&req);

        assert!(
            with_tools > without_tools,
            "tool definitions must be billed (with={}, without={})",
            with_tools,
            without_tools
        );
    }

    #[test]
    fn test_estimate_counts_tool_use_block() {
        let mut req = base_request();
        req.messages.push(Message {
            role: "assistant".to_string(),
            content: MessageContent::Blocks(vec![ContentBlock::ToolUse {
                id: "toolu_1".to_string(),
                name: "get_weather".to_string(),
                input: serde_json::json!({"city": "Shanghai", "units": "celsius"}),
            }]),
        });

        let count = estimate_request_tokens(&req);
        assert!(
            count > 0,
            "tool_use blocks must contribute tokens (got {})",
            count
        );
    }

    #[test]
    fn test_estimate_counts_tool_result_block() {
        let mut req = base_request();
        req.messages.push(Message {
            role: "user".to_string(),
            content: MessageContent::Blocks(vec![ContentBlock::ToolResult {
                tool_use_id: "toolu_1".to_string(),
                content: "Shanghai: 22 celsius, sunny".to_string(),
                is_error: None,
            }]),
        });

        let count = estimate_request_tokens(&req);
        assert!(count > 0, "tool_result content must be billed");
    }

    #[test]
    fn test_estimate_counts_image_base_cost() {
        let mut req = base_request();
        req.messages.push(Message {
            role: "user".to_string(),
            content: MessageContent::Blocks(vec![ContentBlock::Text {
                text: "what is in this image?".to_string(),
                cache_control: None,
            }]),
        });
        let text_only = estimate_request_tokens(&req);

        req.messages[0].content = MessageContent::Blocks(vec![
            ContentBlock::Text {
                text: "what is in this image?".to_string(),
                cache_control: None,
            },
            ContentBlock::Image {
                source: crate::models::anthropic::ImageSource {
                    source_type: "base64".to_string(),
                    media_type: "image/png".to_string(),
                    data: "AAAA".to_string(),
                },
                cache_control: None,
            },
        ]);
        let with_image = estimate_request_tokens(&req);

        assert!(
            with_image >= text_only + 80,
            "image must add ~85 base tokens (text_only={}, with_image={})",
            text_only,
            with_image
        );
    }

    #[test]
    fn test_estimate_empty_request() {
        let req = base_request();
        let count = estimate_request_tokens(&req);
        assert!(
            count < 10,
            "empty request should be near zero (got {})",
            count
        );
    }

    #[test]
    fn test_estimate_mixed_blocks_in_one_message() {
        let mut req = base_request();
        req.messages.push(Message {
            role: "assistant".to_string(),
            content: MessageContent::Blocks(vec![
                ContentBlock::Text {
                    text: "Let me check.".to_string(),
                    cache_control: None,
                },
                ContentBlock::ToolUse {
                    id: "toolu_1".to_string(),
                    name: "search".to_string(),
                    input: serde_json::json!({"q": "rust async"}),
                },
            ]),
        });

        let count = estimate_request_tokens(&req);
        assert!(count > 0);
    }
}
