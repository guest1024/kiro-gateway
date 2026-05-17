use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

const EVENT_PATTERNS: &[(&str, &str)] = &[
    ("{\"content\":", "content"),
    ("{\"name\":", "tool_start"),
    ("{\"input\":", "tool_input"),
    ("{\"stop\":", "tool_stop"),
    ("{\"followupPrompt\":", "followup"),
    ("{\"usage\":", "usage"),
    ("{\"contextUsagePercentage\":", "context_usage"),
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    #[serde(rename = "type")]
    pub call_type: String,
    pub function: FunctionCall,
    #[serde(skip)]
    pub truncation_info: Option<TruncationInfo>,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct TruncationInfo {
    pub size_bytes: usize,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionCall {
    pub name: String,
    pub arguments: String,
}

#[derive(Debug, Clone, Default)]
pub struct UsageInfo {
    pub total_tokens: u64,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub cache_read_input_tokens: Option<u64>,
    pub cache_creation_input_tokens: Option<u64>,
}

#[derive(Debug, Clone)]
pub enum ParsedEvent {
    Content(String),
    ToolCallComplete(ToolCall),
    Usage(UsageInfo),
    #[allow(dead_code)]
    ContextUsage(f64),
}

pub struct AwsEventStreamParser {
    buffer: String,
    last_content: Option<String>,
    current_tool_call: Option<ToolCall>,
}

impl AwsEventStreamParser {
    pub fn new() -> Self {
        Self {
            buffer: String::new(),
            last_content: None,
            current_tool_call: None,
        }
    }

    pub fn feed(&mut self, chunk: &[u8]) -> Vec<ParsedEvent> {
        let text = String::from_utf8_lossy(chunk);
        self.buffer.push_str(&text);

        let mut events = Vec::new();

        loop {
            let mut earliest_pos: Option<usize> = None;
            let mut earliest_type: &str = "";

            for (pattern, event_type) in EVENT_PATTERNS {
                if let Some(pos) = self.buffer.find(pattern) {
                    if earliest_pos.is_none() || pos < earliest_pos.unwrap() {
                        earliest_pos = Some(pos);
                        earliest_type = event_type;
                    }
                }
            }

            let pos = match earliest_pos {
                Some(p) => p,
                None => break,
            };

            let json_end = match find_matching_brace(&self.buffer, pos) {
                Some(end) => end,
                None => break,
            };

            let json_str: String = self.buffer[pos..=json_end].to_string();
            self.buffer = self.buffer[json_end + 1..].to_string();

            if let Ok(data) = serde_json::from_str::<Value>(&json_str) {
                if let Some(event) = self.process_event(&data, earliest_type) {
                    events.push(event);
                }
            }
        }

        events
    }

    pub fn finalize(&mut self) -> Vec<ParsedEvent> {
        let mut events = Vec::new();
        if self.current_tool_call.is_some() {
            if let Some(tc) = self.finalize_tool_call() {
                events.push(ParsedEvent::ToolCallComplete(tc));
            }
        }
        events
    }

    #[allow(dead_code)]
    pub fn take_tool_calls(&mut self) -> Vec<ToolCall> {
        if let Some(tc) = self.finalize_tool_call() {
            vec![tc]
        } else {
            Vec::new()
        }
    }

    fn process_event(&mut self, data: &Value, event_type: &str) -> Option<ParsedEvent> {
        match event_type {
            "content" => self.process_content(data),
            "tool_start" => {
                self.process_tool_start(data);
                if data.get("stop").and_then(|v| v.as_bool()).unwrap_or(false) {
                    self.finalize_tool_call().map(ParsedEvent::ToolCallComplete)
                } else {
                    None
                }
            }
            "tool_input" => {
                self.process_tool_input(data);
                None
            }
            "tool_stop" => {
                if data.get("stop").and_then(|v| v.as_bool()).unwrap_or(false) {
                    self.finalize_tool_call().map(ParsedEvent::ToolCallComplete)
                } else {
                    None
                }
            }
            "usage" => parse_usage_event(data).map(ParsedEvent::Usage),
            "context_usage" => data
                .get("contextUsagePercentage")
                .and_then(|v| v.as_f64())
                .map(ParsedEvent::ContextUsage),
            _ => None,
        }
    }

    fn process_content(&mut self, data: &Value) -> Option<ParsedEvent> {
        if data.get("followupPrompt").is_some() {
            return None;
        }

        let content = data.get("content")?.as_str()?.to_string();

        if Some(&content) == self.last_content.as_ref() {
            return None;
        }

        self.last_content = Some(content.clone());
        Some(ParsedEvent::Content(content))
    }

    fn process_tool_start(&mut self, data: &Value) {
        if self.current_tool_call.is_some() {
            self.finalize_tool_call();
        }

        let name = data
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        let tool_use_id = data
            .get("toolUseId")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(generate_tool_call_id);

        let input_str = match data.get("input") {
            Some(Value::String(s)) => s.clone(),
            Some(v) if v.is_object() || v.is_array() => {
                serde_json::to_string(v).unwrap_or_default()
            }
            _ => String::new(),
        };

        self.current_tool_call = Some(ToolCall {
            id: tool_use_id,
            call_type: "function".to_string(),
            function: FunctionCall {
                name,
                arguments: input_str,
            },
            truncation_info: None,
        });
    }

    fn process_tool_input(&mut self, data: &Value) {
        if let Some(tc) = self.current_tool_call.as_mut() {
            let input_str = match data.get("input") {
                Some(Value::String(s)) => s.clone(),
                Some(v) if v.is_object() || v.is_array() => {
                    serde_json::to_string(v).unwrap_or_default()
                }
                _ => String::new(),
            };
            tc.function.arguments.push_str(&input_str);
        }
    }

    fn finalize_tool_call(&mut self) -> Option<ToolCall> {
        let mut tc = self.current_tool_call.take()?;
        let args = tc.function.arguments.clone();

        if args.trim().is_empty() {
            tc.function.arguments = "{}".to_string();
        } else {
            match serde_json::from_str::<Value>(&args) {
                Ok(parsed) => {
                    tc.function.arguments =
                        serde_json::to_string(&parsed).unwrap_or("{}".to_string());
                }
                Err(_) => {
                    if let Some(info) = crate::utils::truncation::diagnose_json_truncation(&args) {
                        if crate::utils::truncation::is_enabled() {
                            tc.truncation_info = Some(TruncationInfo {
                                size_bytes: info.size_bytes,
                                reason: info.reason,
                            });
                        } else {
                            tracing::warn!(
                                tool = %tc.function.name,
                                size_bytes = info.size_bytes,
                                reason = %info.reason,
                                "Tool call truncated by Kiro API. Set TRUNCATION_RECOVERY=true to auto-notify model."
                            );
                        }
                    } else {
                        tracing::warn!(
                            "Failed to parse tool '{}' arguments: {}",
                            tc.function.name,
                            &args[..args.len().min(200)]
                        );
                    }
                    tc.function.arguments = "{}".to_string();
                }
            }
        }

        Some(tc)
    }
}

impl Default for AwsEventStreamParser {
    fn default() -> Self {
        Self::new()
    }
}

pub fn find_matching_brace(text: &str, start_pos: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    if start_pos >= bytes.len() || bytes[start_pos] != b'{' {
        return None;
    }

    let mut brace_count = 0i32;
    let mut in_string = false;
    let mut escape_next = false;

    for (i, &ch) in bytes.iter().enumerate().skip(start_pos) {
        if escape_next {
            escape_next = false;
            continue;
        }

        if ch == b'\\' && in_string {
            escape_next = true;
            continue;
        }

        if ch == b'"' {
            in_string = !in_string;
            continue;
        }

        if !in_string {
            if ch == b'{' {
                brace_count += 1;
            } else if ch == b'}' {
                brace_count -= 1;
                if brace_count == 0 {
                    return Some(i);
                }
            }
        }
    }

    None
}

fn parse_usage_event(data: &Value) -> Option<UsageInfo> {
    if let Some(total) = data.get("usage").and_then(|v| v.as_u64()) {
        let mut info = UsageInfo {
            total_tokens: total,
            ..Default::default()
        };
        info.input_tokens = data
            .get("inputTokens")
            .and_then(|v| v.as_u64())
            .or_else(|| data.get("input_tokens").and_then(|v| v.as_u64()));
        info.output_tokens = data
            .get("outputTokens")
            .and_then(|v| v.as_u64())
            .or_else(|| data.get("output_tokens").and_then(|v| v.as_u64()));
        info.cache_read_input_tokens = data
            .get("cacheReadInputTokens")
            .and_then(|v| v.as_u64())
            .or_else(|| data.get("cache_read_input_tokens").and_then(|v| v.as_u64()));
        info.cache_creation_input_tokens = data
            .get("cacheCreationInputTokens")
            .and_then(|v| v.as_u64())
            .or_else(|| {
                data.get("cache_creation_input_tokens")
                    .and_then(|v| v.as_u64())
            });
        return Some(info);
    }
    None
}

pub fn generate_tool_call_id() -> String {
    let uuid = Uuid::new_v4();
    let s = uuid.simple().to_string();
    format!("call_{}", &s[..24])
}

pub fn deduplicate_tool_calls(tool_calls: Vec<ToolCall>) -> Vec<ToolCall> {
    use std::collections::{HashMap, HashSet};

    let mut by_id: HashMap<String, ToolCall> = HashMap::new();
    let mut without_id: Vec<ToolCall> = Vec::new();

    for tc in tool_calls {
        if tc.id.is_empty() {
            without_id.push(tc);
            continue;
        }

        match by_id.get(&tc.id) {
            None => {
                by_id.insert(tc.id.clone(), tc);
            }
            Some(existing) => {
                let existing_args = &existing.function.arguments;
                let new_args = &tc.function.arguments;
                if (existing_args == "{}" || existing_args.is_empty())
                    && !(new_args == "{}" || new_args.is_empty())
                {
                    by_id.insert(tc.id.clone(), tc);
                }
            }
        }
    }

    let mut all: Vec<ToolCall> = by_id.into_values().collect();
    all.extend(without_id);

    let mut seen = HashSet::new();
    let mut unique = Vec::new();
    for tc in all {
        let key = format!("{}-{}", tc.function.name, tc.function.arguments);
        if !seen.contains(&key) {
            seen.insert(key);
            unique.push(tc);
        }
    }

    unique
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_find_matching_brace_simple() {
        assert_eq!(find_matching_brace(r#"{"a":1}"#, 0), Some(6));
        assert_eq!(find_matching_brace(r#"{"a":{"b":2}}"#, 0), Some(12));
        assert_eq!(find_matching_brace(r#"{"a":"{}"}"#, 0), Some(9));
    }

    #[test]
    fn test_parse_content_event() {
        let mut parser = AwsEventStreamParser::new();
        let chunk = br#"{"content":"Hello world"}"#;
        let events = parser.feed(chunk);
        assert_eq!(events.len(), 1);
        match &events[0] {
            ParsedEvent::Content(text) => assert_eq!(text, "Hello world"),
            _ => panic!("Expected Content event"),
        }
    }

    #[test]
    fn test_dedup_content() {
        let mut parser = AwsEventStreamParser::new();
        let chunk = br#"{"content":"Hello"}{"content":"Hello"}{"content":"World"}"#;
        let events = parser.feed(chunk);
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn test_partial_chunks() {
        let mut parser = AwsEventStreamParser::new();
        let events1 = parser.feed(br#"{"content":"Hel"#);
        assert_eq!(events1.len(), 0);
        let events2 = parser.feed(br#"lo"}"#);
        assert_eq!(events2.len(), 1);
    }

    #[test]
    fn test_tool_call_streaming() {
        let mut parser = AwsEventStreamParser::new();
        parser.feed(br#"{"name":"get_weather","input":"","toolUseId":"tool_1"}"#);
        parser.feed(br#"{"input":"{\"city"}"#);
        parser.feed(br#"{"input":"\":\"Paris\"}"}"#);
        let events = parser.feed(br#"{"stop":true}"#);
        assert_eq!(events.len(), 1);
        match &events[0] {
            ParsedEvent::ToolCallComplete(tc) => {
                assert_eq!(tc.function.name, "get_weather");
            }
            _ => panic!("Expected ToolCallComplete"),
        }
    }

    #[test]
    fn test_usage_event() {
        let mut parser = AwsEventStreamParser::new();
        let chunk = br#"{"usage":42}"#;
        let events = parser.feed(chunk);
        assert_eq!(events.len(), 1);
        match &events[0] {
            ParsedEvent::Usage(u) => assert_eq!(u.total_tokens, 42),
            _ => panic!("Expected Usage event"),
        }
    }

    #[test]
    fn test_usage_event_with_cache_fields() {
        let mut parser = AwsEventStreamParser::new();
        let chunk = br#"{"usage":100,"inputTokens":80,"outputTokens":20,"cacheReadInputTokens":60,"cacheCreationInputTokens":10}"#;
        let events = parser.feed(chunk);
        assert_eq!(events.len(), 1);
        match &events[0] {
            ParsedEvent::Usage(u) => {
                assert_eq!(u.total_tokens, 100);
                assert_eq!(u.input_tokens, Some(80));
                assert_eq!(u.output_tokens, Some(20));
                assert_eq!(u.cache_read_input_tokens, Some(60));
                assert_eq!(u.cache_creation_input_tokens, Some(10));
            }
            _ => panic!("Expected Usage event"),
        }
    }

    #[test]
    fn test_followup_prompt_skipped() {
        let mut parser = AwsEventStreamParser::new();
        let chunk = br#"{"content":"hello","followupPrompt":"prompt"}"#;
        let events = parser.feed(chunk);
        assert_eq!(events.len(), 0);
    }

    fn count_content_events(events: &[ParsedEvent]) -> usize {
        events
            .iter()
            .filter(|e| matches!(e, ParsedEvent::Content(_)))
            .count()
    }

    fn collect_content(events: &[ParsedEvent]) -> String {
        events
            .iter()
            .filter_map(|e| match e {
                ParsedEvent::Content(s) => Some(s.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("")
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig {
            cases: 64,
            ..proptest::prelude::ProptestConfig::default()
        })]

        #[test]
        fn proptest_arbitrary_bytes_never_panic(bytes: Vec<u8>) {
            let mut parser = AwsEventStreamParser::new();
            let _ = parser.feed(&bytes);
            let _ = parser.finalize();
        }

        #[test]
        fn proptest_chunk_boundaries_dont_change_content(
            split_at in 0usize..200usize,
        ) {
            let payload = br#"{"content":"hello world"}{"content":"second part"}{"usage":42,"inputTokens":1,"outputTokens":1}"#;
            let split = split_at.min(payload.len());

            let mut whole = AwsEventStreamParser::new();
            let whole_events = whole.feed(payload);
            let whole_text = collect_content(&whole_events);

            let mut split_parser = AwsEventStreamParser::new();
            let mut split_events = split_parser.feed(&payload[..split]);
            split_events.extend(split_parser.feed(&payload[split..]));
            split_events.extend(split_parser.finalize());
            let split_text = collect_content(&split_events);

            proptest::prop_assert_eq!(
                whole_text,
                split_text,
                "splitting at {} must not change emitted content",
                split
            );
        }

        #[test]
        fn proptest_repeated_content_dedup(
            n in 1u8..8u8,
        ) {
            let mut parser = AwsEventStreamParser::new();
            let chunk = br#"{"content":"x"}"#;
            let mut total_events = 0usize;
            for _ in 0..n {
                total_events += count_content_events(&parser.feed(chunk));
            }
            proptest::prop_assert!(
                total_events <= 1,
                "duplicate consecutive content must dedup to at most 1 event (got {})",
                total_events
            );
        }
    }
}
