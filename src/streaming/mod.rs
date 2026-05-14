pub mod parser;
pub mod openai;
pub mod anthropic;

pub use parser::{AwsEventStreamParser, ParsedEvent, ToolCall, FunctionCall, deduplicate_tool_calls, generate_tool_call_id};
pub use openai::{
    convert_event_to_openai_sse,
    create_done_event,
    create_initial_chunk,
    create_finish_chunk,
};
pub use anthropic::{
    convert_event_to_anthropic_sse,
    create_message_start_event,
    create_content_block_start_event,
    create_content_block_stop_event,
    create_message_stop_event,
    create_message_delta_event,
    create_ping_event,
    create_tool_use_block_start_event,
    create_tool_use_input_delta_event,
    create_thinking_block_start_event,
    create_thinking_delta_event,
    create_text_delta_event,
};
