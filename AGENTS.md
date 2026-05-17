# AGENTS.md - Guide for AI Agents Working in Kiro Gateway

This document provides essential information for AI agents (Claude, GPT, etc.) working in the Kiro Gateway codebase.

## Project Philosophy

**Kiro Gateway is a transparent proxy with minimal, purposeful modifications.**

This is a **reverse engineering project** for Kiro API (Amazon Q Developer). We expose undocumented functionality and work around API quirks. Transparency means being clear about what we add, not refusing to add anything.

### Core Principles

1. **Transparency First**
   - The gateway preserves the user's original intent and request structure
   - Modifications are made only when necessary to work around Kiro API limitations or to add opt-in enhancements
   - We fix API quirks, not user decisions

2. **Minimal Intervention**
   - Changes to requests are surgical and well-justified
   - We add capabilities (like extended thinking) but never remove user content
   - Every modification must serve a clear purpose: fixing validation issues, adding optional features, or improving compatibility

3. **User Control**
   - All optional enhancements must be configurable
   - Users can disable features to get native Kiro API behavior
   - The gateway respects user choices about conversation structure and content

4. **Clear Boundaries**
   - ✅ **We fix**: API validation quirks, format incompatibilities, authentication flows
   - ✅ **We add (optionally)**: Enhanced features that Kiro API doesn't provide natively
   - ❌ **We don't modify**: User's conversation content, context decisions, message priorities
   - ❌ **We don't decide**: What messages to keep, what to trim, what's "important"

5. **Responsibility Separation**
   - Gateway handles API-level issues
   - Client handles content-level decisions
   - Model handles capacity limitations

6. **Systems Over Patches**
   - When solving a problem, we build systems that handle entire classes of issues, not one-off fixes
   - Even if a quick if-else would work, we invest time in creating proper abstractions and dedicated modules
   - Solutions should be easily extensible without modifying core logic
   - We prefer spending a few extra minutes on architecture that scales over quick hacks that accumulate technical debt
   - Every fix is an opportunity to create infrastructure that prevents similar problems in the future

7. **Paranoid Testing Philosophy**
   - Every commit must include tests - no exceptions
   - Tests exist to break code, not to confirm it works
   - Happy path alone is worthless - we test edge cases, error scenarios, boundary conditions, and malformed inputs
   - If you can't think of ways to break your code, you haven't thought hard enough
   - Two basic tests are not testing - comprehensive coverage means testing every logical branch and failure mode
   - Tests are both documentation and a safety net - they should clearly show what the code does and prevent regressions
   - Check `tests/README.md` to find the appropriate existing `test_*.py` file for your tests - avoid creating new test files unless adding a completely new module

8. **Code Quality Standards**
   - All code, comments, and identifiers must be in English (except specific cases like Unicode tests or multilingual examples)
   - Comprehensive doc comments (`///`) for public items where intent isn't obvious
   - Type hints are guaranteed by the Rust type system - leverage enums + `Result` instead of stringly-typed errors
   - Logging at key decision points using `tracing` (`info!` for business logic, `debug!` for technical details, `error!` for failures)
   - Never `unwrap()` on a request path - return `Result` and convert at the route boundary
   - Proactive tech debt cleanup - if you see hardcoded values or duplicated code, extract it immediately (constants, functions, modules)
   - No placeholders - every function must be complete and production-ready when committed

9. **User Experience First**
   - Error messages must be actionable and user-friendly, not technical jargon
   - When something fails, explain what went wrong and how to fix it
   - Configuration should be intuitive with sensible defaults
   - Debug logging exists to help users troubleshoot, not just for developers
   - Documentation is part of the feature - if users can't figure it out, it doesn't work
   - Every error should guide the user toward a solution, not leave them confused

10. **Complete Feature Consistency**
   - When adding new functionality, implement it for BOTH OpenAI and Anthropic APIs
   - Changes must be applied to BOTH streaming and non-streaming code paths
   - Both API surfaces must have equal capabilities - no fragmentation
   - Test coverage must include all combinations: OpenAI streaming/non-streaming, Anthropic streaming/non-streaming
   - If a feature only makes sense for one API or one mode, document why explicitly

11. **Pragmatic Transparency**
   - Transparency means being clear about modifications, not refusing to add useful features
   - Response enrichment (adding derived fields) is acceptable if it doesn't break compatibility
   - Clients can ignore added fields - original upstream data is always preserved

### Code Review Reality Check

**Your code quality reveals your approach.** Contributions missing tests, using non-English identifiers, or lacking consistency across architecture and both APIs and streaming modes indicate surface-level work - a quick hack and patch based on assumptions rather than understanding. Such PRs face significant scrutiny and likely rejection.

**What we look for:**
- Comprehensive tests that attempt to break the code, not just confirm it works
- Complete consistency: changes applied to OpenAI + Anthropic, streaming + non-streaming
- Evidence you studied the codebase (using search tools, reading related modules) rather than guessing
- English-only code that integrates naturally with existing patterns

**What signals low effort:**
- "I'll add tests later" or minimal happy-path tests
- Changes to only one API or only one mode
- Non-English variable names or comments
- Code that doesn't match project patterns because you didn't check them

We can tell when you've used basic prompts for a quick fix versus when you've invested time understanding the architecture. The former gets rejected. The latter gets merged.

### About "Improperly formed request" Errors

**Important**: Kiro API's "Improperly formed request" error is notoriously vague due to poor documentation from Amazon. This single error message can indicate many different validation issues:

- Message structure problems (wrong role order, missing required fields)
- Tool definition issues (invalid schemas, name length violations)
- Content format problems (malformed JSON, unsupported content types)
- Authentication or permission issues
- Undocumented API constraints

When debugging this error, systematic testing is required to identify the actual cause. The gateway fixes known validation quirks, but new edge cases may emerge as Kiro API evolves.

## Project Overview

**Kiro Gateway** is a Rust (Axum + Tokio) proxy server that provides OpenAI-compatible and Anthropic-compatible APIs for Kiro (Amazon Q Developer / AWS CodeWhisperer). It translates requests between different API formats and handles authentication, streaming, model resolution, and error handling.

- **Language**: Rust 1.75+
- **Framework**: Axum (Tokio + Tower stack)
- **HTTP Client**: reqwest
- **License**: AGPL-3.0
- **Main Entry Point**: `src/main.rs`
- **Crate**: `kiro-gateway` (binary)
- **History**: Originally a Python FastAPI project. The full Python rewrite history lives in git up to commit `c1e2a96 upgrade to rust`. Architecture & protocol notes still refer to Python source as the original reference, but the runtime is Rust-only.

## Essential Commands

### Running the Server

```bash
cargo build --release
./target/release/kiro-gateway

PORT=9000 ./target/release/kiro-gateway
HOST=127.0.0.1 PORT=9000 ./target/release/kiro-gateway

cargo run --release
```

### Testing

```bash
cargo test --bin kiro-gateway
cargo test --bin kiro-gateway -- --nocapture
cargo test --bin kiro-gateway streaming::parser
cargo test --bin kiro-gateway test_token_refresh_success

cargo build --release && cargo test --bin kiro-gateway --release

cargo clippy --bin kiro-gateway --all-targets -- -D warnings
cargo fmt --all -- --check
```

### Dependencies

```bash
rustup install stable
rustup component add clippy rustfmt

cargo build
```

Main dependencies (see `Cargo.toml`):
- `axum` + `tower` + `tower-http` — HTTP server stack
- `tokio` (full features) — async runtime
- `reqwest` — HTTP client (rustls + SOCKS support)
- `serde` / `serde_json` — JSON
- `tracing` + `tracing-subscriber` — logging
- `rusqlite` — kiro-cli SQLite credentials
- `tiktoken-rs` — token estimation
- `async-stream` + `futures-util` — streaming SSE
- `dotenvy` — `.env` loading
- `clap` — CLI args

### Docker (Containerization)

```bash
# Build Docker image
docker build -t kiro-gateway .

# Run with Docker (using environment variables)
docker run -d \
  -p 8000:8000 \
  -e PROXY_API_KEY="your-secret-key" \
  -e REFRESH_TOKEN="your-refresh-token" \
  --name kiro-gateway \
  kiro-gateway

# Run with docker-compose (recommended)
docker-compose up -d

# View logs
docker-compose logs -f

# Stop container
docker-compose down

# Rebuild after code changes
docker-compose up -d --build

# Run with custom .env file
docker-compose --env-file .env.production up -d

# Mount credentials file (Kiro IDE)
docker run -d \
  -p 8000:8000 \
  -v ~/.aws/sso/cache:/home/kiro/.aws/sso/cache:ro \
  -e KIRO_CREDS_FILE=/home/kiro/.aws/sso/cache/kiro-auth-token.json \
  -e PROXY_API_KEY="your-secret-key" \
  --name kiro-gateway \
  kiro-gateway

# Mount kiro-cli database
docker run -d \
  -p 8000:8000 \
  -v ~/.local/share/kiro-cli:/home/kiro/.local/share/kiro-cli \
  -e KIRO_CLI_DB_FILE=/home/kiro/.local/share/kiro-cli/data.sqlite3 \
  -e PROXY_API_KEY="your-secret-key" \
  --name kiro-gateway \
  kiro-gateway
```

**Docker Features:**
- Single-stage optimized build
- Non-root user (`kiro`) for security
- Health check endpoint monitoring (`/health`)
- Volume mounts for credentials and debug logs
- Automatic restart on failure
- Support for all 4 authentication methods
- Resource limits (optional in docker-compose.yml)

**CI/CD Integration:**
- GitHub Actions workflow (`.github/workflows/docker.yml`)
- Automated testing before Docker build
- Docker image testing (health checks)
- Automatic push to GitHub Container Registry (ghcr.io) on main branch
- Coverage report generation

## Project Structure

```
kiro-gateway/
├── Cargo.toml                       # Crate manifest
├── Cargo.lock
├── src/
│   ├── main.rs                      # Application entry point + AppState wiring
│   ├── config.rs                    # Configuration and constants
│   ├── error.rs                     # `Error` enum + `Result` alias
│   ├── auth/
│   │   ├── mod.rs
│   │   ├── manager.rs               # AuthManager: token lifecycle
│   │   ├── refresh.rs               # KiroDesktop / AWS SSO refresh logic
│   │   ├── sqlite.rs                # kiro-cli SQLite credentials (rusqlite)
│   │   ├── types.rs                 # AuthType, Credentials
│   │   └── middleware.rs            # API key verification (axum middleware)
│   ├── account_manager.rs           # Multi-account Circuit Breaker + Sticky session
│   ├── account_errors.rs            # Account error classification
│   ├── http/
│   │   ├── mod.rs
│   │   └── client.rs                # KiroHttpClient (per-request stream, retries)
│   ├── routes/
│   │   ├── mod.rs
│   │   ├── health.rs
│   │   ├── openai.rs                # /v1/chat/completions, /v1/models
│   │   └── anthropic.rs             # /v1/messages, /v1/messages/count_tokens
│   ├── converters/
│   │   ├── mod.rs
│   │   ├── core.rs                  # UnifiedMessage preprocessing
│   │   ├── openai.rs                # OpenAI → Kiro
│   │   ├── anthropic.rs             # Anthropic → Kiro
│   │   └── tools.rs                 # JSON Schema sanitization, tool name validation
│   ├── streaming/
│   │   ├── mod.rs
│   │   ├── parser.rs                # AWS event stream parser (FSM)
│   │   ├── openai.rs                # SSE chunks for OpenAI
│   │   └── anthropic.rs             # content_block events for Anthropic
│   ├── models/
│   │   ├── mod.rs
│   │   ├── openai.rs                # OpenAI request/response types
│   │   ├── anthropic.rs             # Anthropic request/response types
│   │   ├── kiro.rs                  # Kiro upstream types
│   │   └── unified.rs               # UnifiedMessage shared format
│   ├── utils/
│   │   ├── mod.rs
│   │   ├── thinking.rs              # Thinking block FSM extractor
│   │   ├── conversation_id.rs       # Stable conversation_id hashing
│   │   └── truncation.rs            # Tool-call truncation helpers
│   ├── debug_logger.rs              # DEBUG_MODE=errors|all writer
│   ├── debug_middleware.rs          # Debug middleware
│   ├── kiro_errors.rs               # Kiro API error enhancement
│   ├── network_errors.rs            # Network error classification
│   ├── mcp_tools.rs                 # MCP tools (web_search)
│   ├── model_resolver.rs            # Dynamic model resolution + cache
│   ├── payload_guards.rs            # Request payload size guards
│   ├── tokenizer.rs                 # Token counting (tiktoken-rs + correction factor)
│   └── truncation_state.rs          # Per-conversation truncation state
├── tests/
│   └── mock_kiro_server.py          # E2E mock for streaming/non-streaming scenarios
├── docs/                            # User docs (multi-language) + dev docs
├── .env.example                     # Environment configuration template
├── docker-compose.yml
├── Dockerfile                       # Multi-stage Rust build
└── .github/workflows/docker.yml     # cargo test + cargo build + docker publish
```

## Code Architecture

### Modular Design

The codebase follows a layered architecture:

1. **Routes Layer** (`src/routes/`): Axum endpoints, auth middleware, request validation
2. **Converters Layer** (`src/converters/`): Format translation (OpenAI/Anthropic → Kiro)
3. **Streaming Layer** (`src/streaming/`): SSE stream processing (Kiro → OpenAI/Anthropic)
4. **Core Services**: Auth, HTTP client, model resolution, caching
5. **Parsers**: AWS event stream parsing (`src/streaming/parser.rs`), thinking block extraction (`src/utils/thinking.rs`)
6. **Models**: serde structs in `src/models/` for serialization

### Key Components

#### Authentication (`src/auth/`)

- **`AuthManager`**: Manages token lifecycle (`src/auth/manager.rs`)
- Supports multiple auth methods:
  - JSON credentials file (Kiro IDE / Enterprise)
  - Environment variables (refresh token)
  - SQLite database (kiro-cli) — `src/auth/sqlite.rs`
  - AWS SSO OIDC refresh
- Auto-detects auth type based on credentials shape
- Thread-safe refresh via `tokio::sync::Mutex`
- Automatic refresh before expiration (default threshold: 600s)

#### Model Resolution (`src/model_resolver.rs`)

4-layer resolution pipeline:
1. **Normalize Name**: Convert client formats to Kiro format (dashes→dots, strip dates)
2. **Check Dynamic Cache**: Models from /ListAvailableModels API
3. **Check Hidden Models**: Manual config for undocumented models
4. **Pass-through**: Unknown models sent to Kiro (let Kiro decide)

Key principle: **We are a gateway, not a gatekeeper**. Kiro API is the final arbiter.

#### HTTP Client (`src/http/client.rs`)

- **`KiroHttpClient`**: HTTP client with automatic retry logic
- Handles errors:
  - 403: Automatic token refresh and retry
  - 429: Exponential backoff
  - 5xx: Exponential backoff
  - Timeouts: Exponential backoff
- Per-request `reqwest::Client` for streaming (prevents CLOSE_WAIT leaks)
- Shared client for non-streaming requests (connection pooling)
- Network error classification with user-friendly messages

#### Streaming (`src/streaming/`)

- Parses AWS event stream format (`parser.rs`)
- Converts to OpenAI (`openai.rs`) or Anthropic (`anthropic.rs`) SSE format
- Handles thinking blocks (extended thinking mode) via `src/utils/thinking.rs`
- First-token timeout (15s) with retry logic in `src/routes/*.rs`
- Tool call parsing and deduplication

#### Converters (`src/converters/`)

- **Core Layer** (`core.rs`): Shared logic for both APIs
  - `UnifiedMessage` format
  - Tool processing and sanitization
  - Message merging
  - Kiro payload building
- **OpenAI Adapter** (`openai.rs`): OpenAI → Kiro
- **Anthropic Adapter** (`anthropic.rs`): Anthropic → Kiro
- **Tool sanitizer** (`tools.rs`): strips `required:[]` / `additionalProperties`, enforces 64-char tool names

## Code Conventions

### Naming

- **Functions/Variables**: `snake_case`
- **Classes**: `PascalCase`
- **Constants**: `UPPER_SNAKE_CASE`
- **Private members**: `_leading_underscore`

### Doc Comments

Use Rust doc comments (`///`) for public items where intent isn't obvious from the name:

```rust
/// Normalize client model name to Kiro format.
///
/// Transformations applied:
/// 1. `claude-haiku-4-5` → `claude-haiku-4.5` (dash to dot for minor version)
/// 2. `claude-haiku-4-5-20251001` → `claude-haiku-4.5` (strip date suffix)
pub fn normalize_model_name(name: &str) -> String {
    // ...
}
```

### Logging

Use the `tracing` crate for all logging:

```rust
use tracing::{info, warn, error, debug};

info!("Server starting...");
warn!("Token expiring soon");
error!(error = %e, "Failed to refresh token");
debug!(?payload, "Request payload");
```

Log levels:
- `debug!`: Detailed diagnostic information
- `info!`: General informational messages
- `warn!`: Warning messages (non-critical issues)
- `error!`: Error messages (failures)

### Error Handling

Use the project `Error` enum + `Result` alias from `src/error.rs`:

```rust
use crate::error::{Error, Result};

pub async fn refresh_token(&self) -> Result<String> {
    let response = self.client.post(&url).send().await
        .map_err(Error::Http)?;

    if !response.status().is_success() {
        return Err(Error::Auth(format!(
            "Token refresh failed: {}",
            response.status()
        )));
    }

    let body: TokenResponse = response.json().await.map_err(Error::Http)?;
    Ok(body.access_token)
}
```

Convert errors at the route layer with `IntoResponse`. Never `unwrap()` on a request path.

### Async/Await

All I/O is async via Tokio:

```rust
pub async fn fetch_models(&self) -> Result<Vec<String>> {
    let response = self.client.get(&url).send().await?;
    let models: Vec<String> = response.json().await?;
    Ok(models)
}
```

## Testing Philosophy

### Network Isolation via Base-URL Override

Tests don't need a global network blocker — `reqwest` doesn't auto-mock — so streaming/network tests should:

- Use `KIRO_API_BASE_URL` / `KIRO_AUTH_BASE_URL` to point at a mock (`tests/mock_kiro_server.py` or in-process httpmock).
- Pure logic tests (parsers, converters, FSM) take literal byte buffers and don't touch the network at all.

### Test Structure

Tests follow the **Arrange-Act-Assert** pattern, colocated with the module under test in `#[cfg(test)] mod tests`:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_token_refresh_success() {
        // Arrange
        let server = mockito::Server::new_async().await;
        let _m = server.mock("POST", "/refreshToken")
            .with_status(200)
            .with_body(r#"{"accessToken":"abc","expiresIn":3600}"#)
            .create_async().await;

        std::env::set_var("KIRO_AUTH_BASE_URL", server.url());
        let manager = AuthManager::new(/* ... */).unwrap();

        // Act
        let token = manager.get_valid_token().await.unwrap();

        // Assert
        assert_eq!(token, "abc");
    }
}
```

### Test Organization

- **Unit tests**: Colocated with module, e.g. `src/streaming/parser.rs::tests`
- **Integration**: `tests/mock_kiro_server.py` driven by `cargo run` against `KIRO_API_BASE_URL`
- Test names: `test_<what_it_does>_<expected_result>`

### Running Tests

```bash
cargo test --bin kiro-gateway                 # all unit tests
cargo test --bin kiro-gateway streaming::     # one module
cargo test --bin kiro-gateway -- --nocapture  # show println!/tracing output
```

## Configuration

### Environment Variables

Configuration is loaded from `.env` file (see `.env.example`):

```bash
# Required
PROXY_API_KEY="my-super-secret-password-123"

# Authentication (choose one method)
KIRO_CREDS_FILE="~/.aws/sso/cache/kiro-auth-token.json"  # JSON file
REFRESH_TOKEN="your_refresh_token"                        # Direct token
KIRO_CLI_DB_FILE="~/.local/share/kiro-cli/data.sqlite3"   # SQLite DB

# Optional
PROFILE_ARN="arn:aws:codewhisperer:us-east-1:..."
KIRO_REGION="us-east-1"
HOST="0.0.0.0"
PORT="8000"
VPN_PROXY_URL="http://127.0.0.1:7890"
DEBUG_MODE="off"        # off | errors | all
RUST_LOG="info"         # tracing filter
```

### Configuration Priority

1. CLI arguments: `PORT=9000 ./target/release/kiro-gateway`
2. Environment variables: `PORT=9000`
3. Default values: `8000`

## Important Patterns and Gotchas

### 1. Per-Request HTTP Clients for Streaming

**Critical**: Always use per-request clients for streaming to prevent CLOSE_WAIT leaks.

```rust
// ✅ Correct: per-request client for streaming
let client = reqwest::Client::builder()
    .pool_max_idle_per_host(0)
    .build()?;
let response = client.post(&url).json(&payload).send().await?;
let mut stream = response.bytes_stream();
while let Some(chunk) = stream.next().await { /* ... */ }

// ❌ Wrong: reusing the shared client for streaming leaks CLOSE_WAIT sockets
```

### 2. Model Name Normalization

Model names are normalized before resolution:

```text
Client sends: "claude-haiku-4-5-20251001"
Normalized to: "claude-haiku-4.5"
Sent to Kiro:  "claude-haiku-4.5"
```

### 3. Tool Call Parsing

Kiro API may return tool calls in bracket format `[{...}]` instead of proper JSON. The parser handles this:

```text
Kiro returns: "[{\"name\":\"get_weather\",\"arguments\":{...}}]"
Parser extracts: [{"name": "get_weather", "arguments": {...}}]
```

### 4. Thinking Block Extraction

Extended thinking mode uses a finite state machine (FSM) to extract thinking blocks:

```text
Input:               "Let me think...<thinking>reasoning here</thinking>The answer is..."
Extracted thinking:  "reasoning here"
Extracted content:   "Let me think...The answer is..."
```

### 5. Network Error Classification

Network errors are classified into user-friendly categories:

```rust
// reqwest::Error::is_timeout() → "Connection timeout"
// reqwest::Error::is_connect() → "DNS resolution failed"
// upstream 5xx + body parse → "Server response timeout"
```

### 6. Authentication Auto-Detection

Auth type is auto-detected based on credentials:

```text
Has clientId/clientSecret → AWS SSO OIDC
No clientId/clientSecret  → Kiro Desktop Auth
```

### 7. Debug Logging Modes

Debug logging has three modes:

- `off`: Disabled (default, production)
- `errors`: Save logs only for failed requests (4xx, 5xx) - **recommended for troubleshooting**
- `all`: Save logs for every request (development)

Logs are saved to `debug_logs/` directory.

### 8. VPN/Proxy Support

For users in restricted networks (China, corporate):

```bash
VPN_PROXY_URL="http://127.0.0.1:7890"      # HTTP proxy
VPN_PROXY_URL="socks5://127.0.0.1:1080"    # SOCKS5 proxy
VPN_PROXY_URL="http://user:pass@proxy:8080" # With auth
```

## Common Tasks

### Adding a New Endpoint

1. Define request/response types in `src/models/openai.rs` or `src/models/anthropic.rs`
2. Add route handler in `src/routes/openai.rs` or `src/routes/anthropic.rs`
3. Add format conversion in `src/converters/openai.rs` or `src/converters/anthropic.rs` (and shared logic in `src/converters/core.rs` if needed)
4. If streaming, extend `src/streaming/openai.rs` / `src/streaming/anthropic.rs`
5. Add `#[cfg(test)] mod tests` colocated with the new code

### Adding a New Model

Models are dynamically fetched from Kiro API. To add a hidden model, edit `HIDDEN_MODELS` in `src/config.rs`:

```rust
pub const HIDDEN_MODELS: &[&str] = &[
    "claude-new-model-1.0",
];
```

### Debugging Issues

1. Enable debug logging: `DEBUG_MODE="errors"` in `.env`
2. Check `debug_logs/` directory for request/response logs
3. Run tests: `cargo test --bin kiro-gateway <module>`
4. Run with `RUST_LOG=debug ./target/release/kiro-gateway` for full tracing output

### Making Changes

1. **Read before editing**: Always view files before modifying
2. **Follow existing patterns**: Check similar code for style
3. **Add tests**: Write tests for new functionality (`#[cfg(test)] mod tests`)
4. **Run tests**: `cargo test --bin kiro-gateway` before committing
5. **Check types**: Rely on the type system; never use unchecked casts
6. **Document**: Add `///` doc comments where intent isn't obvious from the name

## API Endpoints

### OpenAI-Compatible API

- `GET /`: Health check
- `GET /health`: Detailed health check
- `GET /v1/models`: List available models
- `POST /v1/chat/completions`: Chat completions (streaming and non-streaming)

### Anthropic-Compatible API

- `POST /v1/messages`: Messages API (streaming and non-streaming)

### Authentication

All endpoints require authentication:

```bash
# OpenAI format
Authorization: Bearer {PROXY_API_KEY}

# Anthropic format
x-api-key: {PROXY_API_KEY}
```

## Dependencies and Imports

Main dependencies live in `Cargo.toml`. Inside `src/`, modules use Rust path imports:

```rust
use crate::error::{Error, Result};
use crate::auth::AuthManager;
use crate::config::AppConfig;
use crate::http::client::KiroHttpClient;
use crate::model_resolver::ModelResolver;
use crate::converters::{convert_openai_to_kiro, convert_anthropic_to_kiro};
use crate::streaming::parser::AwsEventStreamParser;
use crate::streaming::{openai as sse_openai, anthropic as sse_anthropic};
use crate::utils::thinking::ThinkingParser;

use axum::{Router, routing::{get, post}, extract::State, Json};
use axum::response::sse::{Event, Sse};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::{Mutex, RwLock};
use tracing::{info, warn, error, debug};
use std::sync::Arc;
```

## Git Workflow

### Recent Changes

Check recent commits for context:

```bash
git log --oneline -20
```

Recent features:
- Network error classification with user-friendly messages
- Per-request clients for streaming (CLOSE_WAIT leak fix)
- Cursor flat format support
- Inverted model names support
- HTTP/SOCKS5 proxy support
- Enterprise Kiro IDE support
- AWS SSO OIDC authentication

### Making Commits

Follow existing commit message style:

```bash
# Format: <type>(<scope>): <description> (#issue)
# Types: feat, fix, docs, test, refactor, chore

git commit -m "feat(auth): add support for new auth method"
git commit -m "fix(streaming): handle empty chunks correctly"
git commit -m "docs: update configuration examples"
```

## Security Considerations

1. **Never log credentials**: Tokens, API keys, passwords
2. **Sanitize errors**: Don't expose internal details to clients
3. **Validate input**: Use serde-typed structs (`src/models/`) — invalid payloads are rejected at deserialization
4. **Use HTTPS**: In production, always use HTTPS
5. **Rate limiting**: Consider adding rate limiting (e.g. `tower::limit::RateLimitLayer`) for production

## Performance Considerations

1. **Connection pooling**: Reuse the shared `reqwest::Client` for non-streaming requests
2. **Per-request clients**: Use a per-request `reqwest::Client` (with `pool_max_idle_per_host(0)`) for streaming to prevent CLOSE_WAIT leaks
3. **Async everywhere**: All I/O operations run on Tokio
4. **Caching**: Model metadata is cached to reduce API calls
5. **Streaming**: Use streaming (`async_stream` + axum SSE) for large responses to reduce memory pressure

## Troubleshooting

### Tests Failing

```bash
# Make sure the toolchain is installed
rustup install stable

# Run specific test with verbose output
cargo test --bin kiro-gateway test_<name> -- --nocapture

# Tests use base-URL overrides for network isolation; pure logic tests touch
# no network at all.
```

### Server Not Starting

```bash
# Check if port is already in use
lsof -i :8000  # Linux/macOS
netstat -ano | findstr :8000  # Windows

# Use a different port
PORT=9000 ./target/release/kiro-gateway

# Inspect environment variables
cat .env
```

### Authentication Errors

```bash
# Check credentials file exists
ls -la ~/.aws/sso/cache/

# Check environment variables
echo $REFRESH_TOKEN
echo $KIRO_CREDS_FILE

# Enable debug logging
DEBUG_MODE="errors" RUST_LOG=debug ./target/release/kiro-gateway
```

## Resources

- **README.md**: User-facing documentation
- **docs/dev/**: Developer documentation (architecture, handoff, protocol notes)
- **.env.example**: Configuration template
- **GitHub Issues**: https://github.com/jwadow/kiro-gateway/issues

## Summary

Kiro Gateway is a Rust (Axum + Tokio) proxy:

- ✅ Modular design with clear separation of concerns
- ✅ 124+ unit tests colocated with each module
- ✅ Doc comments on public API surfaces; idiomatic enums + `Result`
- ✅ Async/await across the entire I/O surface (Tokio)
- ✅ Automatic retry logic and error handling (403/429/5xx)
- ✅ Dynamic model resolution + cache
- ✅ Multiple authentication methods (Kiro Desktop / refresh token / kiro-cli SQLite / AWS SSO refresh)
- ✅ Streaming support for both OpenAI and Anthropic APIs (per-request client, first-token timeout)
- ✅ Debug logging system (DEBUG_MODE=errors|all)
- ✅ VPN/Proxy support for restricted networks

When working in this codebase:
1. **Read before editing** - Always view files first
2. **Follow patterns** - Check similar code for style
3. **Test everything** - Run `cargo test --bin kiro-gateway` after changes
4. **Type-safe** - Lean on the type system; no unchecked casts on the request path
5. **Document changes** - Add `///` doc comments where intent isn't obvious
6. **Isolate tests** - Use `KIRO_API_BASE_URL` / `KIRO_AUTH_BASE_URL` overrides instead of real network calls
