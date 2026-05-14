# Kiro Gateway Rust Rewrite - Architecture Design

## Overview

This document outlines the architecture design for rewriting kiro-gateway from Python/FastAPI to Rust. The goal is to create a **simple, clear, and maintainable** codebase that newcomers can quickly understand while leveraging Rust's strengths in type safety, performance, and concurrency.

## Design Principles

### 1. Simplicity First
- Clear module boundaries with single responsibilities
- Minimal abstraction layers - only abstract when necessary
- Straightforward error handling with explicit types
- Self-documenting code through Rust's type system

### 2. Newcomer-Friendly
- Flat module structure (avoid deep nesting)
- Comprehensive inline documentation
- Clear naming conventions
- Examples in doc comments

### 3. Rust Idiomatic
- Leverage type system for correctness (no runtime surprises)
- Use Result<T, E> for error handling (no exceptions)
- Async/await with tokio for concurrency
- Zero-cost abstractions where possible

### 4. Maintain Core Philosophy
- Transparent proxy with minimal intervention
- User control over all features
- Gateway, not gatekeeper
- Systems over patches

## Architecture Overview

```
┌─────────────────────────────────────────────────────────┐
│                    Kiro Gateway (Rust)                   │
│                                                          │
│  ┌──────────────┐      ┌──────────────┐                 │
│  │   HTTP       │      │   Auth       │                 │
│  │   Server     │──────│   Manager    │                 │
│  │  (axum)      │      │              │                 │
│  └──────┬───────┘      └──────────────┘                 │
│         │                                                │
│         ▼                                                │
│  ┌──────────────┐      ┌──────────────┐                 │
│  │   Routes     │──────│  Converters  │                 │
│  │   Layer      │      │    Layer     │                 │
│  └──────────────┘      └──────┬───────┘                 │
│                                │                         │
│                                ▼                         │
│                        ┌──────────────┐                 │
│                        │  HTTP Client │                 │
│                        │  (reqwest)   │                 │
│                        └──────┬───────┘                 │
│                                │                         │
│         ┌──────────────────────┘                         │
│         ▼                                                │
│  ┌──────────────┐      ┌──────────────┐                 │
│  │  Streaming   │      │   Parsers    │                 │
│  │   Layer      │──────│   (AWS SSE)  │                 │
│  └──────────────┘      └──────────────┘                 │
└─────────────────────────────────────────────────────────┘
```

## Module Structure

```
kiro-gateway/
├── Cargo.toml                    # Project manifest
├── src/
│   ├── main.rs                   # Entry point, server setup
│   ├── config.rs                 # Configuration loading
│   ├── error.rs                  # Unified error types
│   │
│   ├── auth/
│   │   ├── mod.rs                # Auth module exports
│   │   ├── manager.rs            # Token lifecycle management
│   │   ├── types.rs              # Auth types (AuthType, Credentials)
│   │   └── refresh.rs            # Token refresh logic
│   │
│   ├── routes/
│   │   ├── mod.rs                # Route module exports
│   │   ├── openai.rs             # OpenAI-compatible endpoints
│   │   ├── anthropic.rs          # Anthropic-compatible endpoints
│   │   └── health.rs             # Health check endpoints
│   │
│   ├── models/
│   │   ├── mod.rs                # Model definitions
│   │   ├── openai.rs             # OpenAI request/response types
│   │   ├── anthropic.rs          # Anthropic request/response types
│   │   ├── kiro.rs               # Kiro API types
│   │   └── unified.rs            # Unified intermediate format
│   │
│   ├── converters/
│   │   ├── mod.rs                # Converter exports
│   │   ├── core.rs               # Shared conversion logic
│   │   ├── openai.rs             # OpenAI → Kiro conversion
│   │   ├── anthropic.rs          # Anthropic → Kiro conversion
│   │   └── tools.rs              # Tool definition processing
│   │
│   ├── streaming/
│   │   ├── mod.rs                # Streaming exports
│   │   ├── core.rs               # Shared streaming logic
│   │   ├── openai.rs             # Kiro → OpenAI SSE
│   │   ├── anthropic.rs          # Kiro → Anthropic SSE
│   │   └── parser.rs             # AWS Event Stream parser
│   │
│   ├── http/
│   │   ├── mod.rs                # HTTP client exports
│   │   ├── client.rs             # HTTP client with retry logic
│   │   └── middleware.rs         # Request/response middleware
│   │
│   ├── model_resolver/
│   │   ├── mod.rs                # Model resolution exports
│   │   ├── resolver.rs           # 4-layer resolution pipeline
│   │   └── cache.rs              # Model metadata cache
│   │
│   └── utils/
│       ├── mod.rs                # Utility exports
│       ├── thinking.rs           # Thinking block parser (FSM)
│       └── validation.rs         # Request validation helpers
│
└── tests/
    ├── integration/              # Integration tests
    └── unit/                     # Unit tests
```

## Core Components

### 1. HTTP Server (main.rs + routes/)

**Technology**: `axum` web framework

**Responsibilities**:
- HTTP server setup and lifecycle
- Route registration
- Middleware (auth, logging, CORS)
- Request validation
- Response formatting

**Key Design**:
```rust
// main.rs
#[tokio::main]
async fn main() -> Result<()> {
    let config = Config::load()?;
    let auth_manager = Arc::new(AuthManager::new(config.auth)?);
    let http_client = Arc::new(HttpClient::new(config.http)?);
    
    let app = Router::new()
        .route("/v1/chat/completions", post(openai::chat_completions))
        .route("/v1/messages", post(anthropic::messages))
        .route("/v1/models", get(openai::list_models))
        .route("/health", get(health::check))
        .layer(AuthLayer::new(config.proxy_api_key))
        .with_state(AppState { auth_manager, http_client });
    
    let addr = SocketAddr::from(([0, 0, 0, 0], config.port));
    axum::Server::bind(&addr)
        .serve(app.into_make_service())
        .await?;
    
    Ok(())
}
```

### 2. Authentication (auth/)

**Responsibilities**:
- Token lifecycle management
- Auto-detection of auth type (JSON file, env var, SQLite, AWS SSO)
- Automatic token refresh before expiration
- Thread-safe token access

**Key Types**:
```rust
pub enum AuthType {
    KiroDesktop,    // JSON file or env var
    AwsSsoOidc,     // AWS SSO with clientId/clientSecret
    KiroCli,        // SQLite database
}

pub struct AuthManager {
    auth_type: AuthType,
    credentials: RwLock<Credentials>,
    refresh_lock: Mutex<()>,
}

impl AuthManager {
    pub async fn get_valid_token(&self) -> Result<String>;
    async fn refresh_token(&self) -> Result<String>;
}
```

### 3. Models (models/)

**Responsibilities**:
- Request/response type definitions
- Serialization/deserialization (serde)
- Validation logic

**Key Design**:
```rust
// Unified intermediate format
pub struct UnifiedMessage {
    pub role: MessageRole,
    pub content: MessageContent,
    pub tool_calls: Option<Vec<ToolCall>>,
    pub tool_results: Option<Vec<ToolResult>>,
    pub images: Option<Vec<Image>>,
}

pub enum MessageRole {
    User,
    Assistant,
}

pub enum MessageContent {
    Text(String),
    Blocks(Vec<ContentBlock>),
}
```

### 4. Converters (converters/)

**Responsibilities**:
- Format translation (OpenAI/Anthropic → Kiro)
- Message preprocessing pipeline
- Tool definition sanitization
- System prompt injection

**Key Functions**:
```rust
pub fn build_kiro_payload(
    messages: Vec<UnifiedMessage>,
    model: &str,
    tools: Option<Vec<Tool>>,
    system: Option<String>,
) -> Result<KiroPayload>;

// Message preprocessing pipeline
fn preprocess_messages(messages: Vec<UnifiedMessage>) -> Result<Vec<UnifiedMessage>> {
    messages
        .pipe(strip_tool_content_if_no_tools)?
        .pipe(ensure_assistant_before_tool_results)?
        .pipe(merge_adjacent_messages)?
        .pipe(ensure_first_message_is_user)?
        .pipe(normalize_roles)?
        .pipe(ensure_alternating_roles)?
}
```

### 5. Streaming (streaming/)

**Responsibilities**:
- AWS Event Stream binary parsing
- SSE format conversion (Kiro → OpenAI/Anthropic)
- Thinking block extraction
- Tool call parsing

**Key Design**:
```rust
pub async fn stream_kiro_to_openai(
    response: Response,
    request_id: String,
) -> impl Stream<Item = Result<Bytes>> {
    let parser = AwsEventStreamParser::new();
    
    response
        .bytes_stream()
        .map(|chunk| parser.parse(chunk))
        .flat_map(|events| stream::iter(events))
        .map(|event| convert_to_openai_sse(event, &request_id))
}
```

### 6. HTTP Client (http/)

**Responsibilities**:
- HTTP requests to Kiro API
- Automatic retry with exponential backoff
- Token refresh on 403
- Connection pooling

**Key Design**:
```rust
pub struct HttpClient {
    client: reqwest::Client,
    auth_manager: Arc<AuthManager>,
}

impl HttpClient {
    pub async fn post_with_retry(
        &self,
        url: &str,
        payload: &impl Serialize,
    ) -> Result<Response> {
        let mut retries = 0;
        loop {
            let token = self.auth_manager.get_valid_token().await?;
            let response = self.client
                .post(url)
                .bearer_auth(&token)
                .json(payload)
                .send()
                .await?;
            
            match response.status() {
                StatusCode::FORBIDDEN => {
                    self.auth_manager.refresh_token().await?;
                    retries += 1;
                    if retries >= MAX_RETRIES { return Err(...); }
                }
                StatusCode::TOO_MANY_REQUESTS => {
                    sleep(exponential_backoff(retries)).await;
                    retries += 1;
                }
                _ => return Ok(response),
            }
        }
    }
}
```

### 7. Model Resolver (model_resolver/)

**Responsibilities**:
- 4-layer model resolution pipeline
- Model name normalization
- Dynamic model cache
- Hidden model support

**Key Design**:
```rust
pub struct ModelResolver {
    cache: RwLock<ModelCache>,
    hidden_models: Vec<String>,
}

impl ModelResolver {
    pub async fn resolve(&self, name: &str) -> Result<String> {
        let normalized = normalize_model_name(name);
        
        // Layer 1: Check dynamic cache
        if self.cache.read().await.contains(&normalized) {
            return Ok(normalized);
        }
        
        // Layer 2: Check hidden models
        if self.hidden_models.contains(&normalized) {
            return Ok(normalized);
        }
        
        // Layer 3: Pass-through (let Kiro decide)
        Ok(normalized)
    }
}
```

## Error Handling

**Unified Error Type**:
```rust
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Authentication failed: {0}")]
    Auth(String),
    
    #[error("Invalid request: {0}")]
    InvalidRequest(String),
    
    #[error("Kiro API error: {status} - {message}")]
    KiroApi { status: u16, message: String },
    
    #[error("Network error: {0}")]
    Network(#[from] reqwest::Error),
    
    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
    
    #[error("Internal error: {0}")]
    Internal(String),
}

// Convert to HTTP responses
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            Error::Auth(_) => (StatusCode::UNAUTHORIZED, self.to_string()),
            Error::InvalidRequest(_) => (StatusCode::BAD_REQUEST, self.to_string()),
            Error::KiroApi { status, message } => (
                StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
                message
            ),
            _ => (StatusCode::INTERNAL_SERVER_ERROR, "Internal server error".to_string()),
        };
        
        (status, Json(json!({ "error": message }))).into_response()
    }
}
```

## Configuration

**Environment-based configuration**:
```rust
#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    // Server
    pub host: String,
    pub port: u16,
    
    // Auth
    pub proxy_api_key: String,
    pub kiro_region: String,
    pub kiro_creds_file: Option<PathBuf>,
    pub refresh_token: Option<String>,
    pub kiro_cli_db_file: Option<PathBuf>,
    pub profile_arn: Option<String>,
    
    // Features
    pub fake_reasoning_enabled: bool,
    pub fake_reasoning_max_tokens: usize,
    pub debug_mode: DebugMode,
    pub vpn_proxy_url: Option<String>,
}

impl Config {
    pub fn load() -> Result<Self> {
        dotenvy::dotenv().ok();
        envy::from_env().map_err(|e| Error::Config(e.to_string()))
    }
}
```

## Testing Strategy

### Unit Tests
- Test each module in isolation
- Mock external dependencies
- Focus on business logic correctness

### Integration Tests
- Test full request/response flow
- Use mock Kiro API server
- Verify format conversions end-to-end

### Property-Based Tests
- Use `proptest` for message preprocessing pipeline
- Verify invariants (e.g., alternating roles, no empty content)

## Performance Considerations

### 1. Zero-Copy Where Possible
- Use `Bytes` for streaming data
- Avoid unnecessary cloning with `Arc` and `Cow`

### 2. Connection Pooling
- Reuse HTTP connections via `reqwest::Client`
- Per-request clients only for streaming

### 3. Async All The Way
- No blocking operations in async context
- Use `tokio::spawn` for CPU-intensive tasks

### 4. Memory Efficiency
- Stream large responses (don't buffer)
- Use iterators over collecting into Vec

## Migration Strategy

### Phase 1: Core Infrastructure
- Project setup (Cargo.toml, module structure)
- Configuration loading
- Error types
- HTTP server skeleton

### Phase 2: Authentication
- Auth manager implementation
- Token refresh logic
- All 4 auth types support

### Phase 3: Models & Converters
- Type definitions (OpenAI, Anthropic, Kiro)
- Unified message format
- Conversion logic
- Message preprocessing pipeline

### Phase 4: HTTP Client & Streaming
- HTTP client with retry logic
- AWS Event Stream parser
- SSE format conversion

### Phase 5: Routes & Integration
- OpenAI endpoints
- Anthropic endpoints
- Model resolution
- End-to-end testing

### Phase 6: Advanced Features
- Thinking block extraction
- Tool call support
- Debug logging
- Account system (if needed)

## Advantages of Rust Rewrite

### 1. Type Safety
- Compile-time guarantees prevent runtime errors
- No null pointer exceptions
- Exhaustive pattern matching

### 2. Performance
- 10-50x faster than Python for CPU-bound tasks
- Lower memory footprint
- Better concurrency with tokio

### 3. Reliability
- No GIL (Global Interpreter Lock)
- Fearless concurrency
- Memory safety without garbage collection

### 4. Deployment
- Single static binary (no Python runtime needed)
- Smaller Docker images
- Faster startup time

### 5. Maintainability
- Compiler catches many bugs
- Refactoring is safer
- Clear ownership semantics

## Challenges & Mitigations

### Challenge 1: Learning Curve
**Mitigation**: 
- Comprehensive inline documentation
- Clear examples in doc comments
- Flat module structure (avoid complex abstractions)

### Challenge 2: Async Complexity
**Mitigation**:
- Use high-level abstractions (axum, reqwest)
- Avoid manual Future implementations
- Clear async/await patterns

### Challenge 3: Error Handling Verbosity
**Mitigation**:
- Use `thiserror` for ergonomic error types
- Use `anyhow` for application-level errors
- Consistent error conversion patterns

## Next Steps

1. Review this design document
2. Set up Rust project structure
3. Implement Phase 1 (Core Infrastructure)
4. Iteratively implement remaining phases
5. Maintain feature parity with Python version
6. Add Rust-specific optimizations

## References

- [Axum Web Framework](https://github.com/tokio-rs/axum)
- [Reqwest HTTP Client](https://github.com/seanmonstar/reqwest)
- [Serde Serialization](https://serde.rs/)
- [Tokio Async Runtime](https://tokio.rs/)
- [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/)
