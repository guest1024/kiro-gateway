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
    let timed_stream = async_stream::stream! {
        use futures::StreamExt;
        let mut stream = Box::pin(raw_stream);

        let first = tokio::time::timeout(
            crate::http::KiroHttpClient::first_token_timeout(),
            stream.next(),
        ).await;

        match first {
            Ok(Some(Ok(chunk))) => yield Ok::<bytes::Bytes, std::io::Error>(chunk),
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
    let mut msg_pairs: Vec<(&str, String)> = Vec::new();

    if let Some(ref system) = request.system {
        use crate::models::anthropic::SystemPrompt;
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
        use crate::models::anthropic::{ContentBlock, MessageContent};
        let text = match &msg.content {
            MessageContent::Text(t) => t.clone(),
            MessageContent::Blocks(blocks) => blocks
                .iter()
                .filter_map(|b| match b {
                    ContentBlock::Text { text, .. } => Some(text.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n"),
        };
        msg_pairs.push((&msg.role, text));
    }

    let pairs_ref: Vec<(&str, &str)> = msg_pairs.iter().map(|(r, c)| (*r, c.as_str())).collect();

    let input_tokens = crate::tokenizer::count_messages_tokens(&pairs_ref);

    tracing::info!(
        model = %request.model,
        messages = request.messages.len(),
        input_tokens = input_tokens,
        "count_tokens request"
    );

    Ok(Json(serde_json::json!({"input_tokens": input_tokens})).into_response())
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
