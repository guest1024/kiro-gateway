const OPEN_TAGS: &[&str] = &["<thinking>", "<think>", "<reasoning>", "<reflection>"];

const CLOSE_TAGS: &[(&str, &str)] = &[
    ("<thinking>", "</thinking>"),
    ("<think>", "</think>"),
    ("<reasoning>", "</reasoning>"),
    ("<reflection>", "</reflection>"),
];

const INITIAL_BUFFER_SIZE: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParserState {
    PreContent,
    InThinking,
    Streaming,
}

#[derive(Debug, Default, Clone)]
#[allow(dead_code)]
pub struct ThinkingParseResult {
    pub thinking_content: Option<String>,
    pub regular_content: Option<String>,
    pub is_first_thinking_chunk: bool,
    pub is_last_thinking_chunk: bool,
}

pub struct ThinkingParser {
    state: ParserState,
    buffer: String,
    open_tag_used: Option<&'static str>,
    close_tag_used: Option<&'static str>,
    has_emitted_thinking: bool,
    buffer_chars_seen: usize,
}

impl ThinkingParser {
    pub fn new() -> Self {
        Self {
            state: ParserState::PreContent,
            buffer: String::new(),
            open_tag_used: None,
            close_tag_used: None,
            has_emitted_thinking: false,
            buffer_chars_seen: 0,
        }
    }

    pub fn feed(&mut self, chunk: &str) -> ThinkingParseResult {
        match self.state {
            ParserState::PreContent => self.feed_pre_content(chunk),
            ParserState::InThinking => self.feed_in_thinking(chunk),
            ParserState::Streaming => ThinkingParseResult {
                regular_content: Some(chunk.to_string()),
                ..Default::default()
            },
        }
    }

    pub fn finalize(&mut self) -> ThinkingParseResult {
        match self.state {
            ParserState::PreContent => {
                let leftover = std::mem::take(&mut self.buffer);
                self.state = ParserState::Streaming;
                if leftover.is_empty() {
                    ThinkingParseResult::default()
                } else {
                    ThinkingParseResult {
                        regular_content: Some(leftover),
                        ..Default::default()
                    }
                }
            }
            ParserState::InThinking => {
                let leftover = std::mem::take(&mut self.buffer);
                self.state = ParserState::Streaming;
                ThinkingParseResult {
                    thinking_content: if leftover.is_empty() {
                        None
                    } else {
                        Some(leftover)
                    },
                    is_last_thinking_chunk: true,
                    ..Default::default()
                }
            }
            ParserState::Streaming => ThinkingParseResult::default(),
        }
    }

    fn feed_pre_content(&mut self, chunk: &str) -> ThinkingParseResult {
        self.buffer.push_str(chunk);
        self.buffer_chars_seen += chunk.len();

        let trimmed_start = self.buffer.trim_start_matches(|c: char| c.is_whitespace());
        let leading_ws_len = self.buffer.len() - trimmed_start.len();

        for tag in OPEN_TAGS {
            if trimmed_start.starts_with(tag) {
                let close_tag = CLOSE_TAGS
                    .iter()
                    .find(|(o, _)| o == tag)
                    .map(|(_, c)| *c)
                    .unwrap_or("</thinking>");

                self.open_tag_used = Some(tag);
                self.close_tag_used = Some(close_tag);
                self.state = ParserState::InThinking;

                let after_tag_idx = leading_ws_len + tag.len();
                let after_tag = self.buffer[after_tag_idx..].to_string();
                self.buffer.clear();

                return self.feed_in_thinking(&after_tag);
            }
        }

        let could_match = OPEN_TAGS
            .iter()
            .any(|tag| tag.starts_with(trimmed_start) && !trimmed_start.is_empty());

        if !could_match || self.buffer_chars_seen >= INITIAL_BUFFER_SIZE {
            let out = std::mem::take(&mut self.buffer);
            self.state = ParserState::Streaming;
            return ThinkingParseResult {
                regular_content: if out.is_empty() { None } else { Some(out) },
                ..Default::default()
            };
        }

        ThinkingParseResult::default()
    }

    fn feed_in_thinking(&mut self, chunk: &str) -> ThinkingParseResult {
        self.buffer.push_str(chunk);
        let close_tag = self.close_tag_used.unwrap_or("</thinking>");

        if let Some(close_pos) = self.buffer.find(close_tag) {
            let thinking_part = self.buffer[..close_pos].to_string();
            let after_close = self.buffer[close_pos + close_tag.len()..].to_string();
            self.buffer.clear();
            self.state = ParserState::Streaming;

            let is_first = !self.has_emitted_thinking && !thinking_part.is_empty();
            if !thinking_part.is_empty() {
                self.has_emitted_thinking = true;
            }

            return ThinkingParseResult {
                thinking_content: if thinking_part.is_empty() {
                    None
                } else {
                    Some(thinking_part)
                },
                regular_content: if after_close.is_empty() {
                    None
                } else {
                    Some(after_close)
                },
                is_first_thinking_chunk: is_first,
                is_last_thinking_chunk: true,
            };
        }

        let safe_len = self.buffer.len().saturating_sub(close_tag.len());
        if safe_len == 0 {
            return ThinkingParseResult::default();
        }

        let safe_part = self.buffer[..safe_len].to_string();
        let remaining = self.buffer[safe_len..].to_string();
        self.buffer = remaining;

        let is_first = !self.has_emitted_thinking && !safe_part.is_empty();
        if !safe_part.is_empty() {
            self.has_emitted_thinking = true;
        }

        ThinkingParseResult {
            thinking_content: Some(safe_part),
            is_first_thinking_chunk: is_first,
            ..Default::default()
        }
    }
}

impl Default for ThinkingParser {
    fn default() -> Self {
        Self::new()
    }
}

pub fn build_thinking_injection(budget_tokens: u32) -> String {
    let cap = std::env::var("FAKE_REASONING_BUDGET_CAP")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(10000);

    let effective_budget = if cap > 0 && budget_tokens > cap {
        tracing::warn!(
            requested = budget_tokens,
            cap = cap,
            "Thinking budget exceeds cap, using capped value"
        );
        cap
    } else {
        budget_tokens
    };

    let instruction = "Think in English for better reasoning quality.\n\n\
        Your thinking process should be thorough and systematic:\n\
        - First, make sure you fully understand what is being asked\n\
        - Consider multiple approaches or perspectives when relevant\n\
        - Think about edge cases, potential issues, and what could go wrong\n\
        - Challenge your initial assumptions\n\
        - Verify your reasoning before reaching a conclusion\n\n\
        After completing your thinking, respond in the same language the user is using in their messages, \
        or in the language specified in their settings if available.\n\n\
        Take the time you need. Quality of thought matters more than speed.";

    format!(
        "<thinking_mode>enabled</thinking_mode>\n\
        <max_thinking_length>{}</max_thinking_length>\n\
        <thinking_instruction>{}</thinking_instruction>\n\n",
        effective_budget, instruction
    )
}

#[allow(dead_code)]
pub fn get_fake_reasoning_handling() -> &'static str {
    match std::env::var("FAKE_REASONING_HANDLING").as_deref() {
        Ok("remove") => "remove",
        Ok("pass") => "pass",
        Ok("strip_tags") => "strip_tags",
        _ => "as_reasoning_content",
    }
}

#[allow(dead_code)]
pub fn apply_reasoning_handling(
    thinking: Option<String>,
    handling: &str,
) -> (Option<String>, Option<String>) {
    let Some(content) = thinking else {
        return (None, None);
    };
    if content.is_empty() {
        return (None, None);
    }
    match handling {
        "remove" => (None, None),
        "pass" => (None, Some(format!("<thinking>{}</thinking>", content))),
        "strip_tags" => (None, Some(content)),
        _ => (Some(content), None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_no_thinking_block() {
        let mut p = ThinkingParser::new();
        let r = p.feed("Hello world this is a regular response without thinking");
        let f = p.finalize();
        let combined: String = vec![r.regular_content, f.regular_content]
            .into_iter()
            .flatten()
            .collect();
        assert!(combined.contains("Hello world"));
    }

    #[test]
    fn test_complete_thinking_block_one_chunk() {
        let mut p = ThinkingParser::new();
        let r = p.feed("<thinking>I am thinking</thinking>Final answer");
        assert_eq!(r.thinking_content.as_deref(), Some("I am thinking"));
        assert_eq!(r.regular_content.as_deref(), Some("Final answer"));
        assert!(r.is_last_thinking_chunk);
    }

    #[test]
    fn test_thinking_split_across_chunks() {
        let mut p = ThinkingParser::new();
        let r1 = p.feed("<thinking>part1");
        let r2 = p.feed(" part2</thinking>answer");

        let total_thinking: String = vec![r1.thinking_content, r2.thinking_content]
            .into_iter()
            .flatten()
            .collect();
        assert!(total_thinking.contains("part1"));
        assert!(total_thinking.contains("part2"));
        assert_eq!(r2.regular_content.as_deref(), Some("answer"));
    }

    #[test]
    fn test_thinking_open_tag_split() {
        let mut p = ThinkingParser::new();
        let r1 = p.feed("<thi");
        assert!(r1.thinking_content.is_none());
        assert!(r1.regular_content.is_none());
        let r2 = p.feed("nking>hello</thinking>done");
        assert_eq!(r2.thinking_content.as_deref(), Some("hello"));
        assert_eq!(r2.regular_content.as_deref(), Some("done"));
    }

    #[test]
    fn test_no_match_after_buffer_full() {
        let mut p = ThinkingParser::new();
        let big = "x".repeat(300);
        let r = p.feed(&big);
        assert!(r.regular_content.is_some());
    }

    #[test]
    fn test_finalize_unclosed_thinking() {
        let mut p = ThinkingParser::new();
        p.feed("<thinking>incomplete");
        let f = p.finalize();
        assert!(f.thinking_content.is_some());
        assert!(f.is_last_thinking_chunk);
    }

    fn collect_text(parser: &mut ThinkingParser, chunks: &[&str]) -> (String, String) {
        let mut regular = String::new();
        let mut thinking = String::new();
        for c in chunks {
            let r = parser.feed(c);
            if let Some(t) = r.thinking_content {
                thinking.push_str(&t);
            }
            if let Some(rc) = r.regular_content {
                regular.push_str(&rc);
            }
        }
        let f = parser.finalize();
        if let Some(t) = f.thinking_content {
            thinking.push_str(&t);
        }
        if let Some(rc) = f.regular_content {
            regular.push_str(&rc);
        }
        (regular, thinking)
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig {
            cases: 64,
            ..proptest::prelude::ProptestConfig::default()
        })]

        #[test]
        fn proptest_arbitrary_text_never_panics(text in ".{0,512}") {
            let mut p = ThinkingParser::new();
            let _ = p.feed(&text);
            let _ = p.finalize();
        }

        #[test]
        fn proptest_chunk_boundary_preserves_total_output(
            split_at in 0usize..100usize,
        ) {
            let payload = "leading text<thinking>middle reasoning</thinking>trailing answer";
            let split = split_at.min(payload.len());

            let mut whole = ThinkingParser::new();
            let (whole_reg, whole_think) = collect_text(&mut whole, &[payload]);

            let (left, right) = payload.split_at(split);
            let mut split_parser = ThinkingParser::new();
            let (split_reg, split_think) = collect_text(&mut split_parser, &[left, right]);

            proptest::prop_assert_eq!(
                whole_reg, split_reg,
                "regular content must be invariant to chunk boundary at {}",
                split
            );
            proptest::prop_assert_eq!(
                whole_think, split_think,
                "thinking content must be invariant to chunk boundary at {}",
                split
            );
        }

        #[test]
        fn proptest_no_thinking_tags_stays_regular(
            text in "[a-zA-Z0-9 .,!?]{0,200}",
        ) {
            let mut p = ThinkingParser::new();
            let (regular, thinking) = collect_text(&mut p, &[text.as_str()]);
            proptest::prop_assert!(
                thinking.is_empty(),
                "non-tag input must produce no thinking content (got {:?})",
                thinking
            );
            proptest::prop_assert_eq!(
                regular, text,
                "non-tag input must round-trip as regular content"
            );
        }
    }
}
