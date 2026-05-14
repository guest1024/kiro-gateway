# Rust Technology Stack Guide

## Overview

This guide lists the essential Rust crates (libraries) needed for the kiro-gateway rewrite, with clear explanations of why each was chosen.

## Core Dependencies

### 1. Web Framework: axum

**Version**: `axum = "0.7"`

**What it does**: Modern, ergonomic web framework built on tokio.

**Why we chose it**:
- Type-safe routing with compile-time guarantees
- Excellent async performance
- Native tokio integration (no runtime overhead)
- Minimal boilerplate compared to alternatives
- Great error messages and documentation

**Python equivalent**: FastAPI

**Example**:
```rust
use axum::{Router, routing::get};

let app = Router::new()
    .route("/health", get(health_check));
```

**Alternatives considered**:
- `actix-web`: Faster but more complex, uses actor model
- `warp`: Good but less ergonomic, steeper learning curve

---

### 2. Async Runtime: tokio

**Version**: `tokio = { version = "1", features = ["full"] }`

**What it does**: Asynchronous runtime for Rust - handles async/await execution.

**Why we chose it**:
- Industry standard (used by 90% of async Rust projects)
- Excellent ecosystem support
- Battle-tested in production
- Great debugging tools and documentation

**Python equivalent**: asyncio (but much faster)

**Example**:
```rust
#[tokio::main]
async fn main() {
    // Your async code here
}
```

**Alternatives considered**:
- `async-std`: Good but smaller ecosystem
- `smol`: Lightweight but less mature

---

### 3. HTTP Client: reqwest

**Version**: `reqwest = { version = "0.11", features = ["json", "stream"] }`

**What it does**: High-level HTTP client with connection pooling and retry support.

**Why we chose it**:
- Most popular HTTP client in Rust
- Built on tokio (consistent async runtime)
- Excellent JSON support via serde
- Connection pooling out of the box
- Streaming support for SSE

**Python equivalent**: httpx

**Example**:
```rust
let client = reqwest::Client::new();
let response = client
    .post("https://api.example.com")
    .json(&payload)
    .send()
    .await?;
```

**Alternatives considered**:
- `hyper`: Lower-level, more control but more boilerplate
- `ureq`: Synchronous only, not suitable for async

---

### 4. Serialization: serde + serde_json

**Version**: 
```toml
serde = { version = "1", features = ["derive"] }
serde_json = "1"
```

**What it does**: De-facto standard for serialization/deserialization in Rust.

**Why we chose it**:
- Zero-cost abstractions (no runtime overhead)
- Compile-time type checking
- Excellent error messages
- Supports all common formats (JSON, YAML, TOML, etc.)
- Derive macros reduce boilerplate

**Python equivalent**: Pydantic

**Example**:
```rust
#[derive(Serialize, Deserialize)]
struct Config {
    port: u16,
    host: String,
}

let config: Config = serde_json::from_str(json_str)?;
```

**Alternatives considered**: None - serde is the standard

---

### 5. Error Handling: thiserror + anyhow

**Version**:
```toml
thiserror = "1"
anyhow = "1"
```

**What they do**:
- `thiserror`: Create custom error types with derive macros
- `anyhow`: Ergonomic error handling for applications

**Why we chose them**:
- `thiserror` for library code (typed errors)
- `anyhow` for application code (flexible errors)
- Both are industry standard
- Excellent error messages with context
- Minimal boilerplate

**Python equivalent**: Built-in exceptions (but more type-safe)

**Example**:
```rust
// Library error (thiserror)
#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    #[error("Token expired")]
    TokenExpired,
    #[error("Invalid credentials: {0}")]
    InvalidCredentials(String),
}

// Application error (anyhow)
fn main() -> anyhow::Result<()> {
    let config = load_config()
        .context("Failed to load configuration")?;
    Ok(())
}
```

**Alternatives considered**:
- `eyre`: Similar to anyhow but with more features (overkill for our needs)

---

### 6. Configuration: dotenvy + envy

**Version**:
```toml
dotenvy = "0.15"
envy = "0.4"
```

**What they do**:
- `dotenvy`: Load environment variables from `.env` file
- `envy`: Deserialize environment variables into structs

**Why we chose them**:
- Type-safe configuration loading
- Automatic validation
- Clear error messages for missing/invalid config
- Works seamlessly with serde

**Python equivalent**: python-dotenv + pydantic

**Example**:
```rust
#[derive(Deserialize)]
struct Config {
    proxy_api_key: String,
    #[serde(default = "default_port")]
    port: u16,
}

dotenvy::dotenv().ok();
let config: Config = envy::from_env()?;
```

**Alternatives considered**:
- `config`: More features but more complex
- Manual parsing: Too much boilerplate

---

### 7. Logging: tracing + tracing-subscriber

**Version**:
```toml
tracing = "0.1"
tracing-subscriber = { version = "0.3", features = ["env-filter"] }
```

**What it does**: Structured, async-aware logging framework.

**Why we chose it**:
- Designed for async code (unlike `log` crate)
- Structured logging (key-value pairs)
- Excellent performance
- Integrates with tokio for tracing async tasks
- Flexible filtering and formatting

**Python equivalent**: loguru

**Example**:
```rust
use tracing::{info, error, debug};

info!(port = 8000, "Server starting");
error!(error = ?e, "Failed to connect");
debug!(request_id = %id, "Processing request");
```

**Alternatives considered**:
- `log`: Older, not async-aware
- `env_logger`: Too basic for production use

---

### 8. Testing: Built-in + proptest

**Version**:
```toml
[dev-dependencies]
proptest = "1"
tokio-test = "0.4"
wiremock = "0.5"
```

**What they do**:
- Built-in: Rust's native test framework
- `proptest`: Property-based testing (like Hypothesis)
- `tokio-test`: Utilities for testing async code
- `wiremock`: Mock HTTP server for integration tests

**Why we chose them**:
- Built-in testing is excellent (no external framework needed)
- `proptest` catches edge cases automatically
- `wiremock` makes integration testing easy

**Python equivalent**: pytest + hypothesis

**Example**:
```rust
#[test]
fn test_basic() {
    assert_eq!(2 + 2, 4);
}

#[tokio::test]
async fn test_async() {
    let result = fetch_data().await;
    assert!(result.is_ok());
}

proptest! {
    #[test]
    fn test_property(s in "\\PC*") {
        // Test with random strings
    }
}
```

---

## Additional Dependencies

### 9. Async Utilities: futures

**Version**: `futures = "0.3"`

**What it does**: Additional utilities for working with async code.

**Why we need it**: Stream combinators, async trait support

**Example**:
```rust
use futures::StreamExt;

let stream = response.bytes_stream()
    .map(|chunk| process(chunk));
```

---

### 10. UUID Generation: uuid

**Version**: `uuid = { version = "1", features = ["v4", "serde"] }`

**What it does**: Generate UUIDs for conversation IDs.

**Example**:
```rust
let conversation_id = uuid::Uuid::new_v4().to_string();
```

---

### 11. Time Handling: chrono

**Version**: `chrono = { version = "0.4", features = ["serde"] }`

**What it does**: Date and time handling for token expiration.

**Example**:
```rust
let expires_at = Utc::now() + Duration::seconds(3600);
```

---

### 12. Byte Manipulation: bytes

**Version**: `bytes = "1"`

**What it does**: Efficient byte buffer handling for streaming.

**Why we need it**: Zero-copy streaming, used by axum and reqwest

**Example**:
```rust
use bytes::Bytes;

let chunk: Bytes = response.chunk().await?;
```

---

## Complete Cargo.toml

```toml
[package]
name = "kiro-gateway"
version = "0.1.0"
edition = "2021"

[dependencies]
# Web framework
axum = "0.7"
tower = "0.4"
tower-http = { version = "0.5", features = ["cors", "trace"] }

# Async runtime
tokio = { version = "1", features = ["full"] }
futures = "0.3"

# HTTP client
reqwest = { version = "0.11", features = ["json", "stream"] }

# Serialization
serde = { version = "1", features = ["derive"] }
serde_json = "1"

# Error handling
thiserror = "1"
anyhow = "1"

# Configuration
dotenvy = "0.15"
envy = "0.4"

# Logging
tracing = "0.1"
tracing-subscriber = { version = "0.3", features = ["env-filter", "json"] }

# Utilities
uuid = { version = "1", features = ["v4", "serde"] }
chrono = { version = "0.4", features = ["serde"] }
bytes = "1"

[dev-dependencies]
proptest = "1"
tokio-test = "0.4"
wiremock = "0.5"
```

---

## Dependency Rationale Summary

| Category | Crate | Why | Python Equivalent |
|----------|-------|-----|-------------------|
| Web Framework | axum | Type-safe, fast, tokio-native | FastAPI |
| Async Runtime | tokio | Industry standard | asyncio |
| HTTP Client | reqwest | Popular, feature-rich | httpx |
| Serialization | serde | Zero-cost, type-safe | Pydantic |
| Error Handling | thiserror + anyhow | Ergonomic, typed | exceptions |
| Configuration | dotenvy + envy | Type-safe env loading | python-dotenv |
| Logging | tracing | Async-aware, structured | loguru |
| Testing | built-in + proptest | Comprehensive | pytest + hypothesis |

---

## Version Policy

- **Major versions**: Pin to major version (e.g., `"1"` means `>=1.0.0, <2.0.0`)
- **Patch updates**: Allowed automatically (security fixes)
- **Breaking changes**: Review before upgrading major versions
- **Audit**: Run `cargo audit` regularly for security vulnerabilities

---

## Build Configuration

### Release Profile

```toml
[profile.release]
opt-level = 3          # Maximum optimization
lto = true             # Link-time optimization
codegen-units = 1      # Better optimization, slower compile
strip = true           # Remove debug symbols
panic = "abort"        # Smaller binary size
```

### Development Profile

```toml
[profile.dev]
opt-level = 0          # Fast compilation
debug = true           # Include debug info
```

---

## Next Steps

1. Create `Cargo.toml` with these dependencies
2. Run `cargo build` to download and compile
3. Start implementing Phase 1 (Core Infrastructure)
4. Add dependencies as needed for later phases

---

## Resources

- [Rust Book](https://doc.rust-lang.org/book/)
- [Tokio Tutorial](https://tokio.rs/tokio/tutorial)
- [Axum Documentation](https://docs.rs/axum/)
- [Serde Documentation](https://serde.rs/)
- [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/)
