use crate::{
    converters::convert_openai_to_kiro,
    error::{Error, Result},
    models::openai::{
        ChatCompletionRequest, ChatCompletionResponse, ChatMessage, Choice, MessageContent, Usage,
    },
    streaming::openai::{make_content_chunk, make_reasoning_chunk, make_usage_chunk},
    streaming::{
        convert_event_to_openai_sse, create_done_event, create_finish_chunk, create_initial_chunk,
        deduplicate_tool_calls, AwsEventStreamParser, ParsedEvent,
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
use serde::{Deserialize, Serialize};
use std::convert::Infallible;
use uuid::Uuid;

#[derive(Serialize, Deserialize)]
pub struct ModelList {
    object: String,
    data: Vec<Model>,
}

#[derive(Serialize, Deserialize)]
pub struct Model {
    id: String,
    object: String,
    created: u64,
    owned_by: String,
}

pub async fn list_models(State(state): State<AppState>) -> Result<Response> {
    let models = state.model_resolver.list_models().await;

    let model_list = ModelList {
        object: "list".to_string(),
        data: models
            .iter()
            .map(|m| Model {
                id: m.model_id.clone(),
                object: "model".to_string(),
                created: 1700000000,
                owned_by: "kiro".to_string(),
            })
            .collect(),
    };

    Ok(Json(model_list).into_response())
}

pub async fn chat_completions(
    State(state): State<AppState>,
    Json(request): Json<ChatCompletionRequest>,
) -> Result<Response> {
    let request_id = format!("chatcmpl-{}", Uuid::new_v4().simple());
    let model = request.model.clone();
    let resolved_model = state.model_resolver.resolve(&model).await;

    let mut req = request;
    req.model = resolved_model.clone();

    if req.stream {
        handle_streaming(state, req, request_id, resolved_model).await
    } else {
        handle_non_streaming(state, req, request_id, resolved_model).await
    }
}

async fn handle_non_streaming(
    state: AppState,
    request: ChatCompletionRequest,
    request_id: String,
    display_model: String,
) -> Result<Response> {
    state.debug_logger.prepare_request(&request_id).await;

    let request = inject_truncation_recovery_openai(request, &state);

    if let Ok(body) = serde_json::to_vec(&request) {
        state.debug_logger.log_client_request(&body).await;
    }

    let mut kiro_payload = convert_openai_to_kiro(request, state.profile_arn.clone())?;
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

    let mut parser = AwsEventStreamParser::new();
    let events = parser.feed(&body_bytes);
    let final_events = parser.finalize();

    let mut full_content = String::new();
    let mut reasoning_content = String::new();
    let mut tool_calls = Vec::new();
    let mut input_tokens = 0u32;
    let mut output_tokens = 0u32;
    let mut cache_read: Option<u32> = None;
    let mut cache_creation: Option<u32> = None;

    for ev in events.into_iter().chain(final_events) {
        match ev {
            ParsedEvent::Content(text) => {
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
                        if !r.is_empty() {
                            reasoning_content.push_str(&r);
                        }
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
                    input_tokens = v as u32;
                } else if input_tokens == 0 {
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
                    input_tokens = crate::tokenizer::count_messages_tokens(&msg_pairs);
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
    let has_tools = !tool_calls.is_empty();

    let openai_tool_calls: Option<Vec<crate::models::openai::ToolCall>> = if has_tools {
        Some(
            tool_calls
                .into_iter()
                .map(|tc| crate::models::openai::ToolCall {
                    id: tc.id,
                    call_type: "function".to_string(),
                    function: crate::models::openai::FunctionCall {
                        name: tc.function.name,
                        arguments: tc.function.arguments,
                    },
                })
                .collect(),
        )
    } else {
        None
    };

    let content_field = if full_content.is_empty() && has_tools {
        None
    } else {
        Some(MessageContent::Text(full_content))
    };

    let finish_reason = if has_tools { "tool_calls" } else { "stop" };

    let resp = ChatCompletionResponse {
        id: request_id,
        object: "chat.completion".to_string(),
        created: now_secs(),
        model: display_model,
        choices: vec![Choice {
            index: 0,
            message: ChatMessage {
                role: "assistant".to_string(),
                content: content_field,
                reasoning_content: if reasoning_content.is_empty() {
                    None
                } else {
                    Some(reasoning_content)
                },
                name: None,
                tool_calls: openai_tool_calls,
                tool_call_id: None,
            },
            finish_reason: Some(finish_reason.to_string()),
        }],
        usage: Some(Usage {
            prompt_tokens: input_tokens,
            completion_tokens: output_tokens,
            total_tokens: input_tokens + output_tokens,
            prompt_tokens_details: cache_read.map(|c| crate::models::openai::PromptTokensDetails {
                cached_tokens: Some(c),
            }),
            cache_read_input_tokens: cache_read,
            cache_creation_input_tokens: cache_creation,
        }),
    };

    Ok(Json(resp).into_response())
}

async fn handle_streaming(
    state: AppState,
    request: ChatCompletionRequest,
    request_id: String,
    display_model: String,
) -> Result<Response> {
    let include_usage = request
        .stream_options
        .as_ref()
        .map(|o| o.include_usage)
        .unwrap_or(false);
    let request = inject_truncation_recovery_openai(request, &state);

    state.debug_logger.prepare_request(&request_id).await;
    if let Ok(body) = serde_json::to_vec(&request) {
        state.debug_logger.log_client_request(&body).await;
    }

    let mut kiro_payload = convert_openai_to_kiro(request, state.profile_arn.clone())?;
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

    let initial = stream::once(async move {
        Ok::<_, Infallible>(create_initial_chunk(&request_id_clone, &model_clone))
    });

    let parser = std::sync::Arc::new(tokio::sync::Mutex::new(AwsEventStreamParser::new()));
    let thinking_parser = std::sync::Arc::new(tokio::sync::Mutex::new(ThinkingParser::new()));
    let usage_capture: std::sync::Arc<
        tokio::sync::Mutex<Option<crate::streaming::parser::UsageInfo>>,
    > = std::sync::Arc::new(tokio::sync::Mutex::new(None));
    let request_id_for_body = request_id.clone();
    let model_for_body = display_model.clone();
    let parser_clone = parser.clone();
    let thinking_clone = thinking_parser.clone();
    let usage_clone = usage_capture.clone();
    let first_byte_received = std::sync::Arc::new(tokio::sync::Mutex::new(false));
    let first_byte_clone = first_byte_received.clone();

    let raw_stream = response.bytes_stream();
    let stream_start = std::time::Instant::now();

    let timed_stream = async_stream::stream! {
        use futures::StreamExt;
        let mut stream = Box::pin(raw_stream);

        let first_chunk_result = tokio::time::timeout(
            crate::http::KiroHttpClient::first_token_timeout(),
            stream.next(),
        )
        .await;

        match first_chunk_result {
            Ok(Some(Ok(chunk))) => {
                metrics::histogram!(
                    crate::metrics::FIRST_TOKEN_LATENCY,
                    "route" => "/v1/chat/completions",
                )
                .record(stream_start.elapsed().as_secs_f64());
                *first_byte_clone.lock().await = true;
                yield Ok::<bytes::Bytes, std::io::Error>(chunk);
            }
            Ok(Some(Err(e))) => {
                yield Err(std::io::Error::other(e.to_string()));
                return;
            }
            Ok(None) => {
                tracing::debug!("Empty stream from Kiro");
                return;
            }
            Err(_) => {
                tracing::warn!("First token timeout - upstream did not respond in time");
                yield Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "First token timeout - upstream did not respond",
                ));
                return;
            }
        }

        while let Some(item) = stream.next().await {
            match item {
                Ok(chunk) => yield Ok(chunk),
                Err(e) => {
                    yield Err(std::io::Error::other(e.to_string()));
                    return;
                }
            }
        }
    };

    let body_stream = timed_stream.flat_map(move |chunk_result| {
        let request_id = request_id_for_body.clone();
        let model = model_for_body.clone();
        let parser = parser_clone.clone();
        let thinking = thinking_clone.clone();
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

                                if let Some(reasoning) = reasoning_out {
                                    if !reasoning.is_empty() {
                                        output.push(Ok(make_reasoning_chunk(
                                            reasoning,
                                            &request_id,
                                            &model,
                                        )));
                                    }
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
                                        output.push(Ok(make_content_chunk(
                                            content,
                                            &request_id,
                                            &model,
                                        )));
                                    }
                                }
                            }
                            ParsedEvent::Usage(u) => {
                                *usage_cap.lock().await = Some(u);
                            }
                            other => {
                                if let Some(sse) =
                                    convert_event_to_openai_sse(&other, &request_id, &model)
                                {
                                    output.push(Ok(sse));
                                }
                            }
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

    let request_id_for_finalize = request_id.clone();
    let model_for_finalize = display_model.clone();
    let parser_for_finalize = parser.clone();
    let thinking_for_finalize = thinking_parser.clone();
    let usage_for_finalize = usage_capture.clone();

    let finalize = async_stream::stream! {
        let mut tp = thinking_for_finalize.lock().await;
        let final_thinking = tp.finalize();
        drop(tp);

        let handling = crate::utils::thinking::get_fake_reasoning_handling();
        let (reasoning_out, content_prepend) =
            crate::utils::thinking::apply_reasoning_handling(final_thinking.thinking_content, handling);

        if let Some(reasoning) = reasoning_out {
            if !reasoning.is_empty() {
                yield Ok::<bytes::Bytes, Infallible>(make_reasoning_chunk(reasoning, &request_id_for_finalize, &model_for_finalize));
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
                yield Ok(make_content_chunk(content, &request_id_for_finalize, &model_for_finalize));
            }
        }

        let mut p = parser_for_finalize.lock().await;
        let trailing_events = p.finalize();
        drop(p);
        for ev in trailing_events {
            if let Some(sse) = convert_event_to_openai_sse(&ev, &request_id_for_finalize, &model_for_finalize) {
                yield Ok(sse);
            }
        }

        yield Ok(create_finish_chunk(&request_id_for_finalize, &model_for_finalize, "stop"));

        if include_usage {
            let usage_guard = usage_for_finalize.lock().await;
            if let Some(u) = usage_guard.as_ref() {
                let output_tok = u.output_tokens.unwrap_or(u.total_tokens) as u32;
                let input_tok = u.input_tokens.unwrap_or(0) as u32;
                let cache_read = u.cache_read_input_tokens.map(|v| v as u32);
                let cache_creation = u.cache_creation_input_tokens.map(|v| v as u32);
                let usage_chunk = make_usage_chunk(
                    &request_id_for_finalize,
                    &model_for_finalize,
                    input_tok,
                    output_tok,
                    cache_read,
                    cache_creation,
                );
                yield Ok(usage_chunk);
            }
        }
    };

    let done = stream::once(async { Ok::<_, Infallible>(create_done_event()) });

    let combined = initial.chain(body_stream).chain(finalize).chain(done);

    let sse_stream = combined.map(|res| {
        res.map(|bytes| {
            let s = String::from_utf8_lossy(&bytes).to_string();
            let trimmed = s
                .trim_start_matches("data: ")
                .trim_end_matches("\n\n")
                .to_string();
            Event::default().data(trimmed)
        })
    });

    Ok(axum::response::Sse::new(sse_stream).into_response())
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn inject_truncation_recovery_openai(
    mut request: ChatCompletionRequest,
    state: &AppState,
) -> ChatCompletionRequest {
    if !crate::utils::truncation::is_enabled() {
        return request;
    }

    for msg in &mut request.messages {
        if msg.role != "tool" {
            continue;
        }
        let Some(ref tool_call_id) = msg.tool_call_id else {
            continue;
        };
        if let Some(trunc) = state.truncation_cache.take_tool_truncation(tool_call_id) {
            let recovery_msg = crate::utils::truncation::generate_truncation_tool_result(
                &trunc.tool_name,
                tool_call_id,
                trunc.size_bytes,
                &trunc.reason,
            );
            msg.content = Some(MessageContent::Text(recovery_msg));
        }
    }

    request
}
