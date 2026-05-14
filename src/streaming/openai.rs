use crate::streaming::parser::{ParsedEvent};
use crate::models::openai::{ChatCompletionChunk, ChunkChoice, Delta, ToolCall as OpenAIToolCall, FunctionCall as OpenAIFunctionCall};
use bytes::Bytes;

pub fn make_content_chunk(content: String, request_id: &str, model: &str) -> Bytes {
    let chunk = ChatCompletionChunk {
        id: request_id.to_string(),
        object: "chat.completion.chunk".to_string(),
        created: now_secs(),
        model: model.to_string(),
        choices: vec![ChunkChoice {
            index: 0,
            delta: Delta {
                role: None,
                content: Some(content),
                reasoning_content: None,
                tool_calls: None,
            },
            finish_reason: None,
        }],
    };
    let json = serde_json::to_string(&chunk).unwrap_or_default();
    Bytes::from(format!("data: {}\n\n", json))
}

pub fn make_reasoning_chunk(reasoning: String, request_id: &str, model: &str) -> Bytes {
    let chunk = ChatCompletionChunk {
        id: request_id.to_string(),
        object: "chat.completion.chunk".to_string(),
        created: now_secs(),
        model: model.to_string(),
        choices: vec![ChunkChoice {
            index: 0,
            delta: Delta {
                role: None,
                content: None,
                reasoning_content: Some(reasoning),
                tool_calls: None,
            },
            finish_reason: None,
        }],
    };
    let json = serde_json::to_string(&chunk).unwrap_or_default();
    Bytes::from(format!("data: {}\n\n", json))
}

pub fn convert_event_to_openai_sse(
    event: &ParsedEvent,
    request_id: &str,
    model: &str,
) -> Option<Bytes> {
    match event {
        ParsedEvent::Content(content) => Some(make_content_chunk(content.clone(), request_id, model)),
        ParsedEvent::ToolCallComplete(tc) => {
            let openai_tc = OpenAIToolCall {
                id: tc.id.clone(),
                call_type: "function".to_string(),
                function: OpenAIFunctionCall {
                    name: tc.function.name.clone(),
                    arguments: tc.function.arguments.clone(),
                },
            };
            let chunk = ChatCompletionChunk {
                id: request_id.to_string(),
                object: "chat.completion.chunk".to_string(),
                created: now_secs(),
                model: model.to_string(),
                choices: vec![ChunkChoice {
                    index: 0,
                    delta: Delta {
                        role: None,
                        content: None,
                        reasoning_content: None,
                        tool_calls: Some(vec![openai_tc]),
                    },
                    finish_reason: None,
                }],
            };
            let json = serde_json::to_string(&chunk).ok()?;
            Some(Bytes::from(format!("data: {}\n\n", json)))
        }
        _ => None,
    }
}

pub fn create_done_event() -> Bytes {
    Bytes::from("data: [DONE]\n\n")
}

pub fn create_initial_chunk(request_id: &str, model: &str) -> Bytes {
    let chunk = ChatCompletionChunk {
        id: request_id.to_string(),
        object: "chat.completion.chunk".to_string(),
        created: now_secs(),
        model: model.to_string(),
        choices: vec![ChunkChoice {
            index: 0,
            delta: Delta {
                role: Some("assistant".to_string()),
                content: None,
                reasoning_content: None,
                tool_calls: None,
            },
            finish_reason: None,
        }],
    };
    let json = serde_json::to_string(&chunk).unwrap();
    Bytes::from(format!("data: {}\n\n", json))
}

pub fn create_finish_chunk(request_id: &str, model: &str, finish_reason: &str) -> Bytes {
    let chunk = ChatCompletionChunk {
        id: request_id.to_string(),
        object: "chat.completion.chunk".to_string(),
        created: now_secs(),
        model: model.to_string(),
        choices: vec![ChunkChoice {
            index: 0,
            delta: Delta {
                role: None,
                content: None,
                reasoning_content: None,
                tool_calls: None,
            },
            finish_reason: Some(finish_reason.to_string()),
        }],
    };
    let json = serde_json::to_string(&chunk).unwrap();
    Bytes::from(format!("data: {}\n\n", json))
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
