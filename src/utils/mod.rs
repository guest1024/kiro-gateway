pub mod thinking;
pub mod conversation_id;
#[allow(dead_code)]
pub mod truncation;

#[allow(unused_imports)]
pub use thinking::{ThinkingParser, ThinkingParseResult, ParserState, build_thinking_injection};
pub use conversation_id::{stable_conversation_id_from_openai, stable_conversation_id_from_anthropic};

#[allow(unused_imports)]
pub use truncation::{diagnose_json_truncation, generate_truncation_tool_result, generate_truncation_user_message, is_enabled as truncation_recovery_enabled};
