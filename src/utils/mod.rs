pub mod conversation_id;
pub mod thinking;
#[allow(dead_code)]
pub mod truncation;

pub use conversation_id::{
    stable_conversation_id_from_anthropic, stable_conversation_id_from_openai,
};
#[allow(unused_imports)]
pub use thinking::{build_thinking_injection, ParserState, ThinkingParseResult, ThinkingParser};

#[allow(unused_imports)]
pub use truncation::{
    diagnose_json_truncation, generate_truncation_tool_result, generate_truncation_user_message,
    is_enabled as truncation_recovery_enabled,
};
