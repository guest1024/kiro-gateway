use crate::streaming::parser::ParsedEvent;
use bytes::Bytes;
use serde_json::json;

pub fn create_message_start_event(request_id: &str, model: &str) -> Bytes {
    let payload = json!({
        "type": "message_start",
        "message": {
            "id": request_id,
            "type": "message",
            "role": "assistant",
            "content": [],
            "model": model,
            "stop_reason": null,
            "stop_sequence": null,
            "usage": {"input_tokens": 0, "output_tokens": 0}
        }
    });
    Bytes::from(format!("event: message_start\ndata: {}\n\n", payload))
}

pub fn create_content_block_start_event() -> Bytes {
    let payload = json!({
        "type": "content_block_start",
        "index": 0,
        "content_block": {"type": "text", "text": ""}
    });
    Bytes::from(format!("event: content_block_start\ndata: {}\n\n", payload))
}

pub fn create_thinking_block_start_event(index: u32) -> Bytes {
    let payload = json!({
        "type": "content_block_start",
        "index": index,
        "content_block": {"type": "thinking", "thinking": ""}
    });
    Bytes::from(format!("event: content_block_start\ndata: {}\n\n", payload))
}

pub fn create_thinking_delta_event(index: u32, thinking: &str) -> Bytes {
    let payload = json!({
        "type": "content_block_delta",
        "index": index,
        "delta": {"type": "thinking_delta", "thinking": thinking}
    });
    Bytes::from(format!("event: content_block_delta\ndata: {}\n\n", payload))
}

pub fn create_text_delta_event(index: u32, text: &str) -> Bytes {
    let payload = json!({
        "type": "content_block_delta",
        "index": index,
        "delta": {"type": "text_delta", "text": text}
    });
    Bytes::from(format!("event: content_block_delta\ndata: {}\n\n", payload))
}

pub fn create_tool_use_block_start_event(index: u32, id: &str, name: &str) -> Bytes {
    let payload = json!({
        "type": "content_block_start",
        "index": index,
        "content_block": {
            "type": "tool_use",
            "id": id,
            "name": name,
            "input": {}
        }
    });
    Bytes::from(format!("event: content_block_start\ndata: {}\n\n", payload))
}

pub fn create_tool_use_input_delta_event(index: u32, partial_json: &str) -> Bytes {
    let payload = json!({
        "type": "content_block_delta",
        "index": index,
        "delta": {
            "type": "input_json_delta",
            "partial_json": partial_json
        }
    });
    Bytes::from(format!("event: content_block_delta\ndata: {}\n\n", payload))
}

#[allow(dead_code)]
pub fn convert_event_to_anthropic_sse(
    event: &ParsedEvent,
) -> Option<Bytes> {
    match event {
        ParsedEvent::Content(content) => {
            let payload = json!({
                "type": "content_block_delta",
                "index": 0,
                "delta": {"type": "text_delta", "text": content}
            });
            Some(Bytes::from(format!(
                "event: content_block_delta\ndata: {}\n\n",
                payload
            )))
        }
        _ => None,
    }
}

pub fn create_content_block_stop_event(index: u32) -> Bytes {
    let payload = json!({
        "type": "content_block_stop",
        "index": index
    });
    Bytes::from(format!("event: content_block_stop\ndata: {}\n\n", payload))
}

#[allow(dead_code)]
pub fn create_message_delta_event(
    stop_reason: &str,
    input_tokens: u32,
    output_tokens: u32,
) -> Bytes {
    create_message_delta_event_with_cache(stop_reason, input_tokens, output_tokens, None, None)
}

pub fn create_message_delta_event_with_cache(
    stop_reason: &str,
    input_tokens: u32,
    output_tokens: u32,
    cache_read: Option<u32>,
    cache_creation: Option<u32>,
) -> Bytes {
    let mut usage = serde_json::json!({
        "input_tokens": input_tokens,
        "output_tokens": output_tokens,
    });
    if let Some(v) = cache_read {
        usage["cache_read_input_tokens"] = serde_json::json!(v);
    }
    if let Some(v) = cache_creation {
        usage["cache_creation_input_tokens"] = serde_json::json!(v);
    }
    let payload = json!({
        "type": "message_delta",
        "delta": {"stop_reason": stop_reason, "stop_sequence": null},
        "usage": usage
    });
    Bytes::from(format!("event: message_delta\ndata: {}\n\n", payload))
}

pub fn create_message_stop_event() -> Bytes {
    let payload = json!({"type": "message_stop"});
    Bytes::from(format!("event: message_stop\ndata: {}\n\n", payload))
}

#[allow(dead_code)]
pub fn create_ping_event() -> Bytes {
    let payload = json!({"type": "ping"});
    Bytes::from(format!("event: ping\ndata: {}\n\n", payload))
}
