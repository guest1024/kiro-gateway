use axum::{
    extract::State,
    response::{IntoResponse, Response, sse::Event},
    Json,
};
use futures::stream::{self, StreamExt};
use serde::{Serialize, Deserialize};
use std::convert::Infallible;
use crate::{
    models::openai::{ChatCompletionRequest, ChatCompletionResponse, Choice, Usage, ChatMessage, MessageContent},
    converters::convert_openai_to_kiro,
    streaming::{
        AwsEventStreamParser, ParsedEvent,
        convert_event_to_openai_sse, create_done_event, create_initial_chunk, create_finish_chunk,
        deduplicate_tool_calls,
    },
    streaming::openai::{make_content_chunk, make_reasoning_chunk},
    utils::thinking::ThinkingParser,
    error::{Error, Result},
    AppState,
};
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

pub async fn list_models(State(_state): State<AppState>) -> Result<Response> {
    let models = vec![
        "claude-sonnet-4.5",
        "claude-haiku-4.5",
        "claude-sonnet-4",
        "claude-3.7-sonnet",
        "glm-5",
        "deepseek-v3.2",
        "minimax-m2.5",
        "minimax-m2.1",
        "qwen3-coder-next",
    ];

    let model_list = ModelList {
        object: "list".to_string(),
        data: models.iter().map(|id| Model {
            id: id.to_string(),
            object: "model".to_string(),
            created: 1700000000,
            owned_by: "kiro".to_string(),
        }).collect(),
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
        handle_streaming(state, req, request_id, model).await
    } else {
        handle_non_streaming(state, req, request_id, model).await
    }
}

async fn handle_non_streaming(
    state: AppState,
    request: ChatCompletionRequest,
    request_id: String,
    display_model: String,
) -> Result<Response> {
    let kiro_payload = convert_openai_to_kiro(request, None)?;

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
    let mut tool_calls = Vec::new();
    let mut input_tokens = 0u32;
    let mut output_tokens = 0u32;

    for ev in events.into_iter().chain(final_events.into_iter()) {
        match ev {
            ParsedEvent::Content(text) => full_content.push_str(&text),
            ParsedEvent::ToolCallComplete(tc) => tool_calls.push(tc),
            ParsedEvent::Usage(u) => output_tokens = u as u32,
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
                reasoning_content: None,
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
    let kiro_payload = convert_openai_to_kiro(request, None)?;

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
    let request_id_for_body = request_id.clone();
    let model_for_body = display_model.clone();
    let parser_clone = parser.clone();
    let thinking_clone = thinking_parser.clone();
    let first_byte_received = std::sync::Arc::new(tokio::sync::Mutex::new(false));
    let first_byte_clone = first_byte_received.clone();

    let raw_stream = response.bytes_stream();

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
                *first_byte_clone.lock().await = true;
                yield Ok::<bytes::Bytes, std::io::Error>(chunk);
            }
            Ok(Some(Err(e))) => {
                yield Err(std::io::Error::new(std::io::ErrorKind::Other, e.to_string()));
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
                    yield Err(std::io::Error::new(std::io::ErrorKind::Other, e.to_string()));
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
                                if let Some(reasoning) = parsed.thinking_content {
                                    if !reasoning.is_empty() {
                                        output.push(Ok(make_reasoning_chunk(reasoning, &request_id, &model)));
                                    }
                                }
                                if let Some(content) = parsed.regular_content {
                                    if !content.is_empty() {
                                        output.push(Ok(make_content_chunk(content, &request_id, &model)));
                                    }
                                }
                            }
                            other => {
                                if let Some(sse) = convert_event_to_openai_sse(&other, &request_id, &model) {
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

    let finalize = async_stream::stream! {
        let mut tp = thinking_for_finalize.lock().await;
        let final_thinking = tp.finalize();
        drop(tp);

        if let Some(reasoning) = final_thinking.thinking_content {
            if !reasoning.is_empty() {
                yield Ok::<bytes::Bytes, Infallible>(make_reasoning_chunk(reasoning, &request_id_for_finalize, &model_for_finalize));
            }
        }
        if let Some(content) = final_thinking.regular_content {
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
    };

    let done = stream::once(async { Ok::<_, Infallible>(create_done_event()) });

    let combined = initial.chain(body_stream).chain(finalize).chain(done);

    let sse_stream = combined.map(|res| {
        res.map(|bytes| {
            let s = String::from_utf8_lossy(&bytes).to_string();
            let trimmed = s.trim_start_matches("data: ").trim_end_matches("\n\n").to_string();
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
