# Python to Rust Migration Mapping Guide

## Overview

This guide provides a direct mapping between Python/FastAPI patterns used in the current kiro-gateway and their Rust equivalents. Use this as a quick reference when translating Python code to Rust.

## Language Fundamentals

### Variables and Types

**Python**:
```python
# Dynamic typing
name = "kiro"
port = 8000
is_enabled = True
optional_value = None
```

**Rust**:
```rust
// Static typing (type inference)
let name = "kiro";           // &str
let port = 8000;             // i32
let is_enabled = true;       // bool
let optional_value: Option<String> = None;
```

### Functions

**Python**:
```python
def greet(name: str) -> str:
    return f"Hello, {name}"

async def fetch_data(url: str) -> dict:
    response = await client.get(url)
    return response.json()
```

**Rust**:
```rust
fn greet(name: &str) -> String {
    format!("Hello, {}", name)
}

async fn fetch_data(url: &str) -> Result<serde_json::Value> {
    let response = client.get(url).send().await?;
    let data = response.json().await?;
    Ok(data)
}
```

### Error Handling

**Python**:
```python
try:
    result = risky_operation()
except ValueError as e:
    logger.error(f"Error: {e}")
    raise HTTPException(status_code=400, detail=str(e))
```

**Rust**:
```rust
match risky_operation() {
    Ok(result) => result,
    Err(e) => {
        tracing::error!("Error: {}", e);
        return Err(Error::InvalidRequest(e.to_string()));
    }
}

// Or using ? operator
let result = risky_operation()
    .map_err(|e| Error::InvalidRequest(e.to_string()))?;
```

### Collections

**Python**:
```python
# List
messages = ["hello", "world"]
messages.append("!")

# Dictionary
config = {"host": "0.0.0.0", "port": 8000}
config["debug"] = True
```

**Rust**:
```rust
// Vec (growable array)
let mut messages = vec!["hello", "world"];
messages.push("!");

// HashMap
use std::collections::HashMap;
let mut config = HashMap::new();
config.insert("host", "0.0.0.0");
config.insert("port", "8000");
```

---

## Web Framework Patterns

### Application Setup

**Python (FastAPI)**:
```python
from fastapi import FastAPI

app = FastAPI()

@app.get("/health")
async def health_check():
    return {"status": "ok"}

if __name__ == "__main__":
    uvicorn.run(app, host="0.0.0.0", port=8000)
```

**Rust (axum)**:
```rust
use axum::{Router, routing::get, Json};
use serde_json::json;

async fn health_check() -> Json<serde_json::Value> {
    Json(json!({"status": "ok"}))
}

#[tokio::main]
async fn main() {
    let app = Router::new()
        .route("/health", get(health_check));
    
    let addr = SocketAddr::from(([0, 0, 0, 0], 8000));
    axum::Server::bind(&addr)
        .serve(app.into_make_service())
        .await
        .unwrap();
}
```

### Route Handlers

**Python**:
```python
from fastapi import HTTPException, Header

@app.post("/v1/chat/completions")
async def chat_completions(
    request: ChatCompletionRequest,
    authorization: str = Header(None)
):
    if not authorization:
        raise HTTPException(status_code=401, detail="Unauthorized")
    
    # Process request
    return {"id": "chatcmpl-123", "choices": [...]}
```

**Rust**:
```rust
use axum::{Json, http::StatusCode, extract::TypedHeader};
use headers::Authorization;

async fn chat_completions(
    TypedHeader(auth): TypedHeader<Authorization<Bearer>>,
    Json(request): Json<ChatCompletionRequest>,
) -> Result<Json<ChatCompletionResponse>, Error> {
    // Authorization is automatically validated by TypedHeader
    
    // Process request
    Ok(Json(ChatCompletionResponse {
        id: "chatcmpl-123".to_string(),
        choices: vec![...],
    }))
}
```

### Dependency Injection / Shared State

**Python**:
```python
from fastapi import Depends

def get_auth_manager():
    return auth_manager

@app.post("/endpoint")
async def handler(auth: AuthManager = Depends(get_auth_manager)):
    token = await auth.get_valid_token()
    # ...
```

**Rust**:
```rust
use axum::extract::State;
use std::sync::Arc;

#[derive(Clone)]
struct AppState {
    auth_manager: Arc<AuthManager>,
}

async fn handler(
    State(state): State<AppState>,
) -> Result<Json<Response>> {
    let token = state.auth_manager.get_valid_token().await?;
    // ...
}

// In main.rs
let state = AppState {
    auth_manager: Arc::new(AuthManager::new()?),
};

let app = Router::new()
    .route("/endpoint", post(handler))
    .with_state(state);
```

### Streaming Responses

**Python**:
```python
from fastapi.responses import StreamingResponse

async def generate_stream():
    for chunk in data:
        yield f"data: {chunk}\n\n"

@app.post("/stream")
async def stream_handler():
    return StreamingResponse(
        generate_stream(),
        media_type="text/event-stream"
    )
```

**Rust**:
```rust
use axum::response::sse::{Event, Sse};
use futures::stream::{self, Stream};

async fn stream_handler() -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let stream = stream::iter(data)
        .map(|chunk| Ok(Event::default().data(chunk)));
    
    Sse::new(stream)
}
```

---

## Data Models

### Pydantic Models → Serde Structs

**Python**:
```python
from pydantic import BaseModel, Field
from typing import Optional, List

class ChatMessage(BaseModel):
    role: str
    content: str
    name: Optional[str] = None
    
class ChatCompletionRequest(BaseModel):
    model: str
    messages: List[ChatMessage]
    temperature: float = Field(default=1.0, ge=0, le=2)
    stream: bool = False
```

**Rust**:
```rust
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ChatCompletionRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
    #[serde(default = "default_temperature")]
    pub temperature: f32,
    #[serde(default)]
    pub stream: bool,
}

fn default_temperature() -> f32 { 1.0 }
```

### Enums

**Python**:
```python
from enum import Enum

class AuthType(str, Enum):
    KIRO_DESKTOP = "kiro_desktop"
    AWS_SSO_OIDC = "aws_sso_oidc"
    KIRO_CLI = "kiro_cli"
```

**Rust**:
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthType {
    KiroDesktop,
    AwsSsoOidc,
    KiroCli,
}

// With serde for serialization
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthType {
    KiroDesktop,
    AwsSsoOidc,
    KiroCli,
}
```

---

## HTTP Client

### Making Requests

**Python (httpx)**:
```python
import httpx

async with httpx.AsyncClient() as client:
    response = await client.post(
        url,
        json=payload,
        headers={"Authorization": f"Bearer {token}"},
        timeout=30.0
    )
    data = response.json()
```

**Rust (reqwest)**:
```rust
use reqwest::Client;
use std::time::Duration;

let client = Client::new();
let response = client
    .post(url)
    .json(&payload)
    .bearer_auth(&token)
    .timeout(Duration::from_secs(30))
    .send()
    .await?;

let data: ResponseType = response.json().await?;
```

### Retry Logic

**Python**:
```python
for attempt in range(max_retries):
    try:
        response = await client.post(url, json=payload)
        if response.status_code == 403:
            await refresh_token()
            continue
        return response
    except httpx.TimeoutException:
        await asyncio.sleep(2 ** attempt)
```

**Rust**:
```rust
for attempt in 0..max_retries {
    match client.post(url).json(&payload).send().await {
        Ok(response) if response.status() == StatusCode::FORBIDDEN => {
            refresh_token().await?;
            continue;
        }
        Ok(response) => return Ok(response),
        Err(e) if e.is_timeout() => {
            tokio::time::sleep(Duration::from_secs(2_u64.pow(attempt))).await;
        }
        Err(e) => return Err(e.into()),
    }
}
```

---

## Async/Await

### Basic Async Functions

**Python**:
```python
async def fetch_user(user_id: int) -> User:
    response = await db.query("SELECT * FROM users WHERE id = ?", user_id)
    return User(**response)

# Calling
user = await fetch_user(123)
```

**Rust**:
```rust
async fn fetch_user(user_id: i32) -> Result<User> {
    let response = db.query("SELECT * FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_one()
        .await?;
    Ok(User::from(response))
}

// Calling
let user = fetch_user(123).await?;
```

### Concurrent Execution

**Python**:
```python
import asyncio

results = await asyncio.gather(
    fetch_user(1),
    fetch_user(2),
    fetch_user(3)
)
```

**Rust**:
```rust
use tokio::try_join;

let (user1, user2, user3) = try_join!(
    fetch_user(1),
    fetch_user(2),
    fetch_user(3)
)?;
```

---

## Configuration

### Environment Variables

**Python**:
```python
import os
from dotenv import load_dotenv

load_dotenv()

PROXY_API_KEY = os.getenv("PROXY_API_KEY", "default-key")
PORT = int(os.getenv("PORT", "8000"))
DEBUG = os.getenv("DEBUG", "false").lower() == "true"
```

**Rust**:
```rust
use serde::Deserialize;

#[derive(Deserialize)]
struct Config {
    #[serde(default = "default_api_key")]
    proxy_api_key: String,
    #[serde(default = "default_port")]
    port: u16,
    #[serde(default)]
    debug: bool,
}

fn default_api_key() -> String { "default-key".to_string() }
fn default_port() -> u16 { 8000 }

// Load config
dotenvy::dotenv().ok();
let config: Config = envy::from_env()?;
```

---

## Logging

### Basic Logging

**Python (loguru)**:
```python
from loguru import logger

logger.info("Server starting on port {}", port)
logger.warning("Token expiring soon")
logger.error("Failed to connect: {}", error)
logger.debug("Request payload: {}", payload)
```

**Rust (tracing)**:
```rust
use tracing::{info, warn, error, debug};

info!(port = port, "Server starting");
warn!("Token expiring soon");
error!(error = %error, "Failed to connect");
debug!(payload = ?payload, "Request payload");
```

### Structured Logging

**Python**:
```python
logger.bind(request_id=request_id, user_id=user_id).info("Processing request")
```

**Rust**:
```rust
info!(
    request_id = %request_id,
    user_id = user_id,
    "Processing request"
);
```

---

## Testing

### Unit Tests

**Python (pytest)**:
```python
import pytest

def test_addition():
    assert 2 + 2 == 4

@pytest.mark.asyncio
async def test_async_function():
    result = await fetch_data()
    assert result is not None
```

**Rust**:
```rust
#[test]
fn test_addition() {
    assert_eq!(2 + 2, 4);
}

#[tokio::test]
async fn test_async_function() {
    let result = fetch_data().await.unwrap();
    assert!(result.is_some());
}
```

### Mocking

**Python**:
```python
from unittest.mock import patch, AsyncMock

@patch('module.http_client')
async def test_with_mock(mock_client):
    mock_client.post = AsyncMock(return_value={"status": "ok"})
    result = await function_under_test()
    assert result == expected
```

**Rust**:
```rust
// Use wiremock for HTTP mocking
use wiremock::{MockServer, Mock, ResponseTemplate};
use wiremock::matchers::{method, path};

#[tokio::test]
async fn test_with_mock() {
    let mock_server = MockServer::start().await;
    
    Mock::given(method("POST"))
        .and(path("/api"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"status": "ok"})))
        .mount(&mock_server)
        .await;
    
    let result = function_under_test(&mock_server.uri()).await.unwrap();
    assert_eq!(result.status, "ok");
}
```

---

## Common Patterns

### Singleton / Global State

**Python**:
```python
# Global variable
auth_manager = None

def initialize():
    global auth_manager
    auth_manager = AuthManager()
```

**Rust**:
```rust
// Use Arc for shared ownership
use std::sync::Arc;

struct AppState {
    auth_manager: Arc<AuthManager>,
}

// Pass state through function parameters or axum State
```

### Thread Safety

**Python**:
```python
import asyncio

# asyncio.Lock for async code
lock = asyncio.Lock()

async with lock:
    # Critical section
    pass
```

**Rust**:
```rust
use tokio::sync::Mutex;

let lock = Mutex::new(data);

let mut guard = lock.lock().await;
// Critical section
*guard = new_value;
```

### Optional Values

**Python**:
```python
value: Optional[str] = None

if value is not None:
    print(value)

# Or
result = value or "default"
```

**Rust**:
```rust
let value: Option<String> = None;

if let Some(v) = value {
    println!("{}", v);
}

// Or
let result = value.unwrap_or_else(|| "default".to_string());
```

---

## Key Differences to Remember

### 1. Ownership and Borrowing

**Python**: Everything is a reference, garbage collected
**Rust**: Explicit ownership, borrowing rules enforced at compile time

```rust
let s1 = String::from("hello");
let s2 = s1;  // s1 is moved, can't use it anymore

// Use borrowing instead
let s1 = String::from("hello");
let s2 = &s1;  // s2 borrows s1, both can be used
```

### 2. Mutability

**Python**: Everything is mutable by default
**Rust**: Immutable by default, must explicitly mark as `mut`

```rust
let x = 5;      // Immutable
// x = 6;       // Error!

let mut y = 5;  // Mutable
y = 6;          // OK
```

### 3. Error Handling

**Python**: Exceptions (try/except)
**Rust**: Result type (Ok/Err), no exceptions

```rust
// Return Result
fn divide(a: i32, b: i32) -> Result<i32, String> {
    if b == 0 {
        Err("Division by zero".to_string())
    } else {
        Ok(a / b)
    }
}

// Use ? operator to propagate errors
let result = divide(10, 2)?;
```

### 4. Null Safety

**Python**: `None` can cause runtime errors
**Rust**: `Option<T>` enforced at compile time

```rust
fn find_user(id: i32) -> Option<User> {
    // Returns Some(user) or None
}

// Must handle None case
match find_user(123) {
    Some(user) => println!("Found: {}", user.name),
    None => println!("Not found"),
}
```

---

## Migration Checklist

When translating a Python module to Rust:

- [ ] Identify all types and define structs/enums
- [ ] Add serde derives for serialization
- [ ] Convert functions to use Result for error handling
- [ ] Replace None with Option<T>
- [ ] Add async/await where needed
- [ ] Use Arc for shared state
- [ ] Use Mutex/RwLock for mutable shared state
- [ ] Add proper error types with thiserror
- [ ] Write unit tests
- [ ] Add documentation comments (///)

---

## Quick Reference Table

| Python | Rust | Notes |
|--------|------|-------|
| `None` | `Option::None` | Explicit null handling |
| `try/except` | `Result<T, E>` | No exceptions |
| `async def` | `async fn` | Similar syntax |
| `await` | `.await` | Postfix syntax |
| `List[T]` | `Vec<T>` | Growable array |
| `Dict[K, V]` | `HashMap<K, V>` | Hash map |
| `str` | `String` or `&str` | Owned vs borrowed |
| `int` | `i32`, `i64`, `usize` | Explicit sizes |
| `float` | `f32`, `f64` | Explicit precision |
| `bool` | `bool` | Same |
| `@dataclass` | `struct` with `#[derive]` | Similar concept |
| `Enum` | `enum` | More powerful in Rust |
| `with` | RAII (Drop trait) | Automatic cleanup |
| `global` | `static` or `Arc` | Avoid globals |

---

## Resources

- [Rust Book](https://doc.rust-lang.org/book/) - Start here
- [Rust by Example](https://doc.rust-lang.org/rust-by-example/)
- [Tokio Tutorial](https://tokio.rs/tokio/tutorial)
- [Axum Examples](https://github.com/tokio-rs/axum/tree/main/examples)
- [Serde Documentation](https://serde.rs/)
