# Kiro Gateway Rust Implementation Plan

## Overview

This document provides a detailed, phase-by-phase implementation plan for rewriting kiro-gateway from Python to Rust. Each phase is designed to be completable independently with clear acceptance criteria.

## Implementation Phases

### Phase 1: Core Infrastructure (Days 1-2)

**Objective**: Set up project foundation with basic HTTP server and configuration.

**Tasks**:
- [ ] Create `Cargo.toml` with initial dependencies
  ```toml
  [dependencies]
  axum = "0.7"
  tokio = { version = "1", features = ["full"] }
  serde = { version = "1", features = ["derive"] }
  serde_json = "1"
  dotenvy = "0.15"
  envy = "0.4"
  thiserror = "1"
  anyhow = "1"
  tracing = "0.1"
  tracing-subscriber = "0.3"
  ```

- [ ] Create module structure:
  ```
  src/
  ├── main.rs          # Entry point
  ├── config.rs        # Configuration
  ├── error.rs         # Error types
  └── routes/
      ├── mod.rs
      └── health.rs    # Health check endpoint
  ```

- [ ] Implement `Config` struct in `config.rs`:
  - Load from environment variables
  - Support `.env` file
  - Validate required fields
  - Provide sensible defaults

- [ ] Implement unified `Error` type in `error.rs`:
  - Use `thiserror` for error definitions
  - Implement `IntoResponse` for axum
  - Cover: Auth, InvalidRequest, KiroApi, Network, Internal

- [ ] Create basic HTTP server in `main.rs`:
  - Initialize tokio runtime
  - Set up axum router
  - Add `/health` endpoint
  - Configure logging with tracing

**Acceptance Criteria**:
- [ ] `cargo build` succeeds with no warnings
- [ ] `cargo run` starts server on configured port
- [ ] `curl http://localhost:8000/health` returns 200 OK
- [ ] Server logs startup message
- [ ] Config loads from `.env` file
- [ ] Invalid config returns clear error message

**Files Created**:
- `Cargo.toml`
- `src/main.rs`
- `src/config.rs`
- `src/error.rs`
- `src/routes/mod.rs`
- `src/routes/health.rs`

**Testing**:
```bash
# Unit tests
cargo test

# Integration test
cargo run &
sleep 2
curl http://localhost:8000/health
kill %1
```

---

### Phase 2: Authentication (Days 3-4)

**Objective**: Implement token lifecycle management with all 4 auth types.

**Tasks**:
- [ ] Create auth module structure:
  ```
  src/auth/
  ├── mod.rs          # Public exports
  ├── manager.rs      # AuthManager
  ├── types.rs        # AuthType, Credentials
  └── refresh.rs      # Token refresh logic
  ```

- [ ] Define auth types in `types.rs`:
  ```rust
  pub enum AuthType {
      KiroDesktop,    // JSON file or env var
      AwsSsoOidc,     // AWS SSO
      KiroCli,        // SQLite database
  }
  
  pub struct Credentials {
      pub refresh_token: String,
      pub access_token: Option<String>,
      pub expires_at: Option<SystemTime>,
      // ... other fields
  }
  ```

- [ ] Implement `AuthManager` in `manager.rs`:
  - Auto-detect auth type from config
  - Load credentials from file/env/database
  - Thread-safe token storage (RwLock)
  - `get_valid_token()` method
  - Auto-refresh before expiration

- [ ] Implement token refresh in `refresh.rs`:
  - Kiro Desktop refresh endpoint
  - AWS SSO OIDC refresh endpoint
  - Handle refresh errors gracefully
  - Write back updated tokens

- [ ] Add auth middleware for routes:
  - Verify `Authorization: Bearer` header (OpenAI)
  - Verify `x-api-key` header (Anthropic)
  - Return 401 for invalid/missing keys

**Acceptance Criteria**:
- [ ] `cargo build` succeeds
- [ ] All 4 auth types can be initialized
- [ ] Token refresh works for each auth type
- [ ] Expired tokens are automatically refreshed
- [ ] Concurrent requests don't cause duplicate refreshes
- [ ] Invalid credentials return clear error
- [ ] Auth middleware blocks unauthorized requests

**Files Created**:
- `src/auth/mod.rs`
- `src/auth/manager.rs`
- `src/auth/types.rs`
- `src/auth/refresh.rs`

**Testing**:
```rust
#[tokio::test]
async fn test_token_refresh() {
    let manager = AuthManager::new(test_config()).unwrap();
    let token = manager.get_valid_token().await.unwrap();
    assert!(!token.is_empty());
}

#[tokio::test]
async fn test_concurrent_refresh() {
    // Verify no duplicate refreshes
}
```

---

### Phase 3: Models & Converters (Days 5-7)

**Objective**: Define all request/response types and implement format conversion logic.

**Tasks**:
- [ ] Create models module:
  ```
  src/models/
  ├── mod.rs
  ├── openai.rs       # OpenAI types
  ├── anthropic.rs    # Anthropic types
  ├── kiro.rs         # Kiro API types
  └── unified.rs      # UnifiedMessage
  ```

- [ ] Define OpenAI types in `openai.rs`:
  - `ChatCompletionRequest`
  - `ChatCompletionResponse`
  - `ChatMessage`
  - `ToolCall`, `ToolDefinition`
  - Use serde for serialization

- [ ] Define Anthropic types in `anthropic.rs`:
  - `MessagesRequest`
  - `MessagesResponse`
  - `Message`, `ContentBlock`
  - `Tool`, `ToolUse`, `ToolResult`

- [ ] Define Kiro types in `kiro.rs`:
  - `KiroPayload`
  - `ConversationState`
  - `UserInputMessage`
  - `AssistantResponseMessage`

- [ ] Define `UnifiedMessage` in `unified.rs`:
  - Common intermediate format
  - Convert from OpenAI/Anthropic
  - Convert to Kiro

- [ ] Create converters module:
  ```
  src/converters/
  ├── mod.rs
  ├── core.rs         # Shared logic
  ├── openai.rs       # OpenAI → Kiro
  ├── anthropic.rs    # Anthropic → Kiro
  └── tools.rs        # Tool processing
  ```

- [ ] Implement message preprocessing pipeline in `core.rs`:
  - `strip_tool_content_if_no_tools()`
  - `ensure_assistant_before_tool_results()`
  - `merge_adjacent_messages()`
  - `ensure_first_message_is_user()`
  - `normalize_roles()`
  - `ensure_alternating_roles()`

- [ ] Implement `build_kiro_payload()` in `openai.rs`:
  - Convert OpenAI messages to UnifiedMessage
  - Apply preprocessing pipeline
  - Build Kiro conversationState
  - Inject system prompt
  - Handle tools and images

- [ ] Implement `build_kiro_payload()` in `anthropic.rs`:
  - Convert Anthropic messages to UnifiedMessage
  - Apply same preprocessing pipeline
  - Build Kiro conversationState

- [ ] Implement tool processing in `tools.rs`:
  - `sanitize_json_schema()` - remove invalid fields
  - Validate tool name length (max 64 chars)
  - Convert OpenAI/Anthropic tools to Kiro format

**Acceptance Criteria**:
- [ ] All types compile with correct serde attributes
- [ ] OpenAI request converts to Kiro payload correctly
- [ ] Anthropic request converts to Kiro payload correctly
- [ ] Message preprocessing handles all edge cases
- [ ] Tool definitions are sanitized properly
- [ ] System prompt is injected correctly
- [ ] Images are converted to Kiro format

**Files Created**:
- `src/models/*.rs` (5 files)
- `src/converters/*.rs` (5 files)

**Testing**:
```rust
#[test]
fn test_openai_to_kiro_conversion() {
    let openai_req = ChatCompletionRequest { /* ... */ };
    let kiro_payload = build_kiro_payload(openai_req).unwrap();
    assert_eq!(kiro_payload.conversation_state.history.len(), 2);
}

#[test]
fn test_message_preprocessing() {
    // Test each preprocessing step
}

#[test]
fn test_tool_sanitization() {
    // Test JSON schema cleaning
}
```

---

### Phase 4: HTTP Client & Streaming (Days 8-10)

**Objective**: Implement HTTP client with retry logic and AWS Event Stream parsing.

**Tasks**:
- [ ] Create http module:
  ```
  src/http/
  ├── mod.rs
  ├── client.rs       # HTTP client
  └── middleware.rs   # Request/response middleware
  ```

- [ ] Implement `HttpClient` in `client.rs`:
  - Use `reqwest::Client` with connection pooling
  - Store `Arc<AuthManager>` for token access
  - `post_with_retry()` method
  - Handle 403 (refresh token and retry)
  - Handle 429 (exponential backoff)
  - Handle 5xx (exponential backoff)
  - Handle timeouts (exponential backoff)
  - Max retry limit (3 attempts)

- [ ] Create streaming module:
  ```
  src/streaming/
  ├── mod.rs
  ├── core.rs         # Shared logic
  ├── openai.rs       # Kiro → OpenAI SSE
  ├── anthropic.rs    # Kiro → Anthropic SSE
  └── parser.rs       # AWS Event Stream parser
  ```

- [ ] Implement AWS Event Stream parser in `parser.rs`:
  - Parse binary frame format:
    ```
    [4B total_len][4B headers_len][4B prelude_crc]
    [headers][payload][4B message_crc]
    ```
  - Extract JSON payload from frames
  - Handle partial frames (buffer incomplete data)
  - Validate CRC checksums

- [ ] Implement Kiro event parsing in `core.rs`:
  - Parse content events: `{"content": "..."}`
  - Parse usage events: `{"inputTokens": N, "outputTokens": M}`
  - Parse context usage: `{"contextWindowPercentage": X}`
  - Define `KiroEvent` enum

- [ ] Implement OpenAI SSE conversion in `openai.rs`:
  - Convert `KiroEvent` to OpenAI SSE format
  - Generate unique request IDs
  - Handle tool calls
  - Send `data: [DONE]` at end

- [ ] Implement Anthropic SSE conversion in `anthropic.rs`:
  - Convert `KiroEvent` to Anthropic event format
  - Send proper event types: `message_start`, `content_block_delta`, `message_stop`
  - Handle tool use blocks

**Acceptance Criteria**:
- [ ] HTTP client successfully calls Kiro API
- [ ] 403 errors trigger token refresh and retry
- [ ] 429 errors trigger exponential backoff
- [ ] AWS Event Stream parser correctly extracts JSON
- [ ] Streaming works for both OpenAI and Anthropic formats
- [ ] Tool calls are parsed correctly
- [ ] Usage data is included in responses

**Files Created**:
- `src/http/*.rs` (3 files)
- `src/streaming/*.rs` (5 files)

**Testing**:
```rust
#[tokio::test]
async fn test_http_retry_on_403() {
    // Mock server that returns 403 then 200
}

#[test]
fn test_aws_event_stream_parser() {
    let frame = create_test_frame();
    let events = parser.parse(frame).unwrap();
    assert_eq!(events.len(), 1);
}

#[tokio::test]
async fn test_streaming_conversion() {
    // Test Kiro → OpenAI SSE conversion
}
```

---

### Phase 5: Routes & Integration (Days 11-13)

**Objective**: Implement all API endpoints and integrate all components.

**Tasks**:
- [ ] Implement OpenAI routes in `routes/openai.rs`:
  - `GET /v1/models` - list available models
  - `POST /v1/chat/completions` - chat completions
  - Handle both streaming and non-streaming
  - Validate request with serde
  - Convert to Kiro format
  - Call Kiro API
  - Convert response back

- [ ] Implement Anthropic routes in `routes/anthropic.rs`:
  - `POST /v1/messages` - messages API
  - Handle both streaming and non-streaming
  - Support `stream: true` parameter
  - Support `thinking` parameter for extended thinking

- [ ] Create model resolver module:
  ```
  src/model_resolver/
  ├── mod.rs
  ├── resolver.rs     # 4-layer resolution
  └── cache.rs        # Model metadata cache
  ```

- [ ] Implement model resolution in `resolver.rs`:
  - Layer 1: Normalize name (`claude-haiku-4-5` → `claude-haiku-4.5`)
  - Layer 2: Check dynamic cache (from `/ListAvailableModels`)
  - Layer 3: Check hidden models (from config)
  - Layer 4: Pass-through (let Kiro decide)

- [ ] Implement model cache in `cache.rs`:
  - Fetch models from Kiro API
  - Cache with TTL (1 hour)
  - Thread-safe access (RwLock)
  - Background refresh

- [ ] Update `main.rs` to register all routes:
  - OpenAI endpoints
  - Anthropic endpoints
  - Health check
  - Add CORS middleware
  - Add request logging

- [ ] Create shared application state:
  ```rust
  struct AppState {
      auth_manager: Arc<AuthManager>,
      http_client: Arc<HttpClient>,
      model_resolver: Arc<ModelResolver>,
  }
  ```

**Acceptance Criteria**:
- [ ] All endpoints return correct responses
- [ ] OpenAI chat completions work (streaming + non-streaming)
- [ ] Anthropic messages work (streaming + non-streaming)
- [ ] Model resolution works correctly
- [ ] Invalid requests return 400 with clear errors
- [ ] Unauthorized requests return 401
- [ ] Kiro API errors are properly translated
- [ ] CORS headers are set correctly

**Files Created**:
- `src/routes/openai.rs`
- `src/routes/anthropic.rs`
- `src/model_resolver/*.rs` (3 files)

**Testing**:
```bash
# Test OpenAI endpoint
curl -X POST http://localhost:8000/v1/chat/completions \
  -H "Authorization: Bearer test-key" \
  -H "Content-Type: application/json" \
  -d '{"model":"claude-sonnet-4.5","messages":[{"role":"user","content":"Hello"}]}'

# Test Anthropic endpoint
curl -X POST http://localhost:8000/v1/messages \
  -H "x-api-key: test-key" \
  -H "Content-Type: application/json" \
  -d '{"model":"claude-sonnet-4.5","messages":[{"role":"user","content":"Hello"}],"max_tokens":100}'

# Test streaming
curl -X POST http://localhost:8000/v1/chat/completions \
  -H "Authorization: Bearer test-key" \
  -H "Content-Type: application/json" \
  -d '{"model":"claude-sonnet-4.5","messages":[{"role":"user","content":"Hello"}],"stream":true}'
```

---

### Phase 6: Advanced Features (Days 14-15)

**Objective**: Implement thinking blocks, tool calls, and debug logging.

**Tasks**:
- [ ] Create utils module:
  ```
  src/utils/
  ├── mod.rs
  ├── thinking.rs     # Thinking block parser (FSM)
  └── validation.rs   # Request validation
  ```

- [ ] Implement thinking block parser in `thinking.rs`:
  - Finite state machine to extract `<thinking>...</thinking>`
  - Handle nested tags
  - Extract thinking content separately from regular content
  - Support fake reasoning mode

- [ ] Add fake reasoning support:
  - Inject thinking tags when `reasoning_effort` is set (OpenAI)
  - Inject thinking tags when `thinking` is set (Anthropic)
  - Configure max thinking tokens from config
  - Add thinking instruction to system prompt

- [ ] Implement tool call support:
  - Parse tool calls from Kiro response
  - Handle bracket format: `[{...}]`
  - Deduplicate tool calls
  - Convert to OpenAI/Anthropic format

- [ ] Add debug logging:
  - Log request/response when `DEBUG_MODE=errors` or `DEBUG_MODE=all`
  - Save to `debug_logs/` directory
  - Include timestamps and request IDs
  - Sanitize sensitive data (tokens, API keys)

- [ ] Add request validation:
  - Validate tool name length (max 64 chars)
  - Validate required fields
  - Return user-friendly error messages

- [ ] Add configuration options:
  - `FAKE_REASONING_ENABLED`
  - `FAKE_REASONING_MAX_TOKENS`
  - `DEBUG_MODE` (off/errors/all)
  - `VPN_PROXY_URL` (HTTP/SOCKS5 proxy support)

**Acceptance Criteria**:
- [ ] Thinking blocks are extracted correctly
- [ ] Fake reasoning mode works for both APIs
- [ ] Tool calls are parsed and converted correctly
- [ ] Debug logging saves request/response data
- [ ] Sensitive data is sanitized in logs
- [ ] Proxy support works for restricted networks
- [ ] All configuration options work as expected

**Files Created**:
- `src/utils/*.rs` (3 files)

**Testing**:
```rust
#[test]
fn test_thinking_parser() {
    let input = "Text <thinking>reasoning</thinking> more text";
    let (content, thinking) = parse_thinking(input);
    assert_eq!(content, "Text  more text");
    assert_eq!(thinking, Some("reasoning".to_string()));
}

#[test]
fn test_tool_call_parsing() {
    let kiro_response = r#"[{"name":"get_weather","arguments":{"city":"Beijing"}}]"#;
    let tool_calls = parse_tool_calls(kiro_response).unwrap();
    assert_eq!(tool_calls.len(), 1);
}
```

---

## Testing Strategy

### Unit Tests
- Test each module in isolation
- Mock external dependencies (HTTP, file I/O)
- Focus on business logic correctness
- Aim for >80% code coverage

### Integration Tests
- Test full request/response flow
- Use mock Kiro API server (wiremock)
- Verify format conversions end-to-end
- Test error handling paths

### Property-Based Tests
- Use `proptest` for message preprocessing
- Verify invariants:
  - Messages always alternate user/assistant
  - No empty content strings
  - Tool results always follow tool calls

### Manual Testing
- Test with real Kiro API credentials
- Verify with actual Claude Code, Cursor, etc.
- Test all 4 authentication methods
- Test streaming and non-streaming modes

---

## Definition of Done (Overall)

- [ ] All 6 phases completed
- [ ] All unit tests pass
- [ ] All integration tests pass
- [ ] Manual testing with real clients successful
- [ ] Documentation updated (README, AGENTS.md)
- [ ] Docker image builds successfully
- [ ] Performance benchmarks show improvement over Python
- [ ] Memory usage is reasonable (<100MB idle)
- [ ] No compiler warnings
- [ ] Code follows Rust idioms and best practices
- [ ] All error messages are user-friendly
- [ ] Logging is comprehensive but not verbose

---

## Migration Checklist

Before deprecating Python version:

- [ ] Feature parity verified
- [ ] All authentication methods work
- [ ] All API endpoints functional
- [ ] Streaming works correctly
- [ ] Tool calls work correctly
- [ ] Thinking blocks work correctly
- [ ] Debug logging works
- [ ] Docker deployment tested
- [ ] Performance is equal or better
- [ ] Documentation is complete
- [ ] Migration guide written

---

## Rollback Plan

If critical issues are found:

1. Keep Python version running in parallel
2. Use feature flags to switch between versions
3. Monitor error rates and performance
4. Gradually migrate traffic to Rust version
5. Keep Python version for 1-2 months as backup

---

## Success Metrics

- **Performance**: 2-5x faster response times
- **Memory**: 50-70% lower memory usage
- **Reliability**: 99.9% uptime
- **Maintainability**: New contributors can understand code in <1 day
- **Build time**: <30 seconds for full rebuild
- **Binary size**: <20MB (release build)

---

## Next Steps

1. Review this implementation plan
2. Set up development environment (Rust toolchain)
3. Start with Phase 1 (Core Infrastructure)
4. Complete each phase sequentially
5. Run tests after each phase
6. Document any deviations from plan
