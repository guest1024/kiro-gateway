use axum::{
    extract::State,
    response::{IntoResponse, Response, sse::Event},
    Json,
};
use futures::stream::{self, StreamExt};
use std::convert::Infallible;
use crate::{
    models::anthropic::{MessagesRequest, MessagesResponse, ContentBlock, Usage},
    converters::convert_anthropic_to_kiro,
    streaming::{
        AwsEventStreamParser, ParsedEvent,
        create_message_start_event,
        create_content_block_start_event,
        create_content_block_stop_event,
        create_message_stop_event,
        create_message_delta_event,
        create_tool_use_block_start_event,
        create_tool_use_input_delta_event,
        create_thinking_block_start_event,
        create_thinking_delta_event,
        create_text_delta_event,
        deduplicate_tool_calls,
    },
    utils::thinking::ThinkingParser,
    error::{Error, Result},
    AppState,
};
use uuid::Uuid;
use serde_json::json;

pub async fn messages(
    State(state): State<AppState>,
    Json(request): Json<MessagesRequest>,
) -> Result<Response> {
    let request_id = format!("msg_{}", Uuid::new_v4().simple());
    let display_model = request.model.clone();
    let resolved = state.model_resolver.resolve(&request.model).await;

    let mut req = request;
    req.model = resolved;

    if req.stream {
        handle_streaming(state, req, request_id, display_model).await
    } else {
        handle_non_streaming(state, req, request_id, display_model).await
    }
}

async fn handle_non_streaming(
    state: AppState,
    request: MessagesRequest,
    request_id: String,
    display_model: String,
) -> Result<Response> {
    let kiro_payload = convert_anthropic_to_kiro(request, None)?;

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

    let mut content_blocks: Vec<ContentBlock> = Vec::new();
    if !full_content.is_empty() {
        content_blocks.push(ContentBlock::Text { text: full_content });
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
            input_tokens: 0,
            output_tokens,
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
    let kiro_payload = convert_anthropic_to_kiro(request, None)?;

    let response = state
        .http_client
        .post_streaming_with_first_token_retry("/generateAssistantResponse", &kiro_payload)
        .await?;

    let request_id_clone = request_id.clone();
    let model_clone = display_model.clone();

    let header = stream::iter(vec![
        Ok::<_, Infallible>(create_message_start_event(&request_id_clone, &model_clone)),
    ]);

    let parser = std::sync::Arc::new(tokio::sync::Mutex::new(AwsEventStreamParser::new()));
    let thinking_parser = std::sync::Arc::new(tokio::sync::Mutex::new(ThinkingParser::new()));
    let next_index = std::sync::Arc::new(tokio::sync::Mutex::new(1u32));
    let parser_clone = parser.clone();
    let thinking_clone = thinking_parser.clone();
    let next_index_clone = next_index.clone();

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
                yield Err(std::io::Error::new(std::io::ErrorKind::Other, e.to_string()));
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
                    yield Err(std::io::Error::new(std::io::ErrorKind::Other, e.to_string()));
                    return;
                }
            }
        }
    };

    let body_stream = timed_stream.flat_map(move |chunk_result| {
        let parser = parser_clone.clone();
        let thinking = thinking_clone.clone();
        let next_index = next_index_clone.clone();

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

                                let mut idx = next_index.lock().await;

                                if let Some(reasoning) = parsed.thinking_content {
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

                                if let Some(content) = parsed.regular_content {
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
                                    i, &tc.id, &tc.function.name,
                                )));
                                output.push(Ok(create_tool_use_input_delta_event(
                                    i, &tc.function.arguments,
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

        let mut idx = next_index_finalize.lock().await;

        if let Some(reasoning) = final_thinking.thinking_content {
            if !reasoning.is_empty() {
                if *idx == 1 {
                    yield Ok::<bytes::Bytes, Infallible>(create_thinking_block_start_event(0));
                    *idx = 0;
                }
                yield Ok(create_thinking_delta_event(0, &reasoning));
            }
        }

        if let Some(content) = final_thinking.regular_content {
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

    let trailer = stream::iter(vec![
        Ok::<_, Infallible>(create_message_delta_event("end_turn", 0, 0)),
        Ok::<_, Infallible>(create_message_stop_event()),
    ]);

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
