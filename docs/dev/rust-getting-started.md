# Getting Started with Rust for Kiro Gateway

## Overview

This guide helps newcomers quickly get up to speed with Rust development for the kiro-gateway project. If you're coming from Python, this will help you understand the key concepts and get productive fast.

## Prerequisites

### Install Rust

```bash
# Install rustup (Rust toolchain installer)
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

# Verify installation
rustc --version
cargo --version

# Update to latest stable
rustup update stable
```

### Install Development Tools

```bash
# Rust Language Server (for IDE support)
rustup component add rust-analyzer

# Formatter
rustup component add rustfmt

# Linter
rustup component add clippy
```

### Recommended IDE Setup

**VS Code** (recommended):
```bash
# Install VS Code extensions
code --install-extension rust-lang.rust-analyzer
code --install-extension vadimcn.vscode-lldb  # Debugger
```

**Other options**:
- IntelliJ IDEA with Rust plugin
- Vim/Neovim with rust-analyzer
- Emacs with rust-mode

---

## Rust Basics (10-Minute Crash Course)

### 1. Variables and Mutability

```rust
// Immutable by default (like Python's constants)
let x = 5;
// x = 6;  // Error! Can't mutate immutable variable

// Mutable variables (like normal Python variables)
let mut y = 5;
y = 6;  // OK

// Type annotations (optional, Rust infers types)
let z: i32 = 10;
```

**Key difference from Python**: Variables are immutable by default. You must explicitly use `mut` to make them mutable.

### 2. Functions

```rust
// Function with parameters and return type
fn add(a: i32, b: i32) -> i32 {
    a + b  // No semicolon = return value
}

// Function with no return value
fn print_hello() {
    println!("Hello!");
}

// Async function (like Python's async def)
async fn fetch_data() -> Result<String, Error> {
    // Async code here
    Ok("data".to_string())
}
```

**Key difference**: Return type comes after `->`, and the last expression without `;` is the return value.

### 3. Error Handling (No Exceptions!)

```rust
// Result type: Ok(value) or Err(error)
fn divide(a: i32, b: i32) -> Result<i32, String> {
    if b == 0 {
        Err("Division by zero".to_string())
    } else {
        Ok(a / b)
    }
}

// Using Result
match divide(10, 2) {
    Ok(result) => println!("Result: {}", result),
    Err(e) => println!("Error: {}", e),
}

// Or use ? operator to propagate errors (like Python's raise)
fn calculate() -> Result<i32, String> {
    let result = divide(10, 2)?;  // Returns early if Err
    Ok(result * 2)
}
```

**Key difference**: No try/catch. Use `Result<T, E>` and pattern matching or `?` operator.

### 4. Option Type (No Null!)

```rust
// Option: Some(value) or None
fn find_user(id: i32) -> Option<User> {
    if id == 1 {
        Some(User { name: "Alice".to_string() })
    } else {
        None
    }
}

// Using Option
match find_user(1) {
    Some(user) => println!("Found: {}", user.name),
    None => println!("Not found"),
}

// Or use if let
if let Some(user) = find_user(1) {
    println!("Found: {}", user.name);
}

// Or provide default
let user = find_user(1).unwrap_or(default_user);
```

**Key difference**: No `None` that can cause runtime errors. `Option<T>` is checked at compile time.

### 5. Ownership and Borrowing (Most Important!)

```rust
// Ownership: Each value has one owner
let s1 = String::from("hello");
let s2 = s1;  // s1 is MOVED to s2, s1 is no longer valid
// println!("{}", s1);  // Error! s1 was moved

// Borrowing: Temporarily access without taking ownership
let s1 = String::from("hello");
let s2 = &s1;  // s2 borrows s1 (immutable reference)
println!("{} {}", s1, s2);  // Both work!

// Mutable borrowing
let mut s = String::from("hello");
let r = &mut s;  // Mutable reference
r.push_str(" world");
println!("{}", r);
```

**Key difference**: This is unique to Rust. Think of it as automatic memory management without garbage collection.

**Rules**:
- One value, one owner
- You can have many immutable references (`&T`) OR one mutable reference (`&mut T`)
- References must always be valid (no dangling pointers)

### 6. Structs and Enums

```rust
// Struct (like Python dataclass)
#[derive(Debug)]
struct User {
    name: String,
    age: u32,
}

let user = User {
    name: "Alice".to_string(),
    age: 30,
};

// Enum (more powerful than Python Enum)
enum AuthType {
    KiroDesktop,
    AwsSsoOidc,
    KiroCli,
}

// Enum with data
enum Message {
    Text(String),
    Image { url: String, width: u32, height: u32 },
}
```

---

## Cargo Basics (Rust's Package Manager)

### Project Structure

```
kiro-gateway/
├── Cargo.toml          # Like requirements.txt + package.json
├── Cargo.lock          # Like package-lock.json (auto-generated)
├── src/
│   ├── main.rs         # Entry point
│   ├── lib.rs          # Library root (if building a library)
│   └── module.rs       # Other modules
└── tests/              # Integration tests
```

### Common Commands

```bash
# Create new project
cargo new kiro-gateway
cd kiro-gateway

# Build project (debug mode)
cargo build

# Build for release (optimized)
cargo build --release

# Run project
cargo run

# Run with arguments
cargo run -- --port 9000

# Run tests
cargo test

# Run specific test
cargo test test_name

# Check code without building (fast)
cargo check

# Format code
cargo fmt

# Lint code
cargo clippy

# Update dependencies
cargo update

# Add dependency
cargo add axum
```

### Cargo.toml Basics

```toml
[package]
name = "kiro-gateway"
version = "0.1.0"
edition = "2021"

[dependencies]
axum = "0.7"                    # Latest 0.7.x
tokio = { version = "1", features = ["full"] }
serde = { version = "1", features = ["derive"] }

[dev-dependencies]
proptest = "1"                  # Only for tests
```

---

## Development Workflow

### 1. Start a New Feature

```bash
# Create a new branch
git checkout -b feature/rust-auth

# Make changes to code
# ...

# Check for errors (fast)
cargo check

# Run tests
cargo test

# Format code
cargo fmt

# Lint code
cargo clippy
```

### 2. Iterative Development

```bash
# Terminal 1: Watch mode (auto-rebuild on changes)
cargo watch -x check -x test

# Terminal 2: Edit code
# Your IDE with rust-analyzer
```

### 3. Before Committing

```bash
# Format code
cargo fmt

# Fix clippy warnings
cargo clippy --fix

# Run all tests
cargo test

# Build release to check for warnings
cargo build --release
```

---

## Common Patterns in Kiro Gateway

### 1. Async Functions

```rust
use tokio;

#[tokio::main]
async fn main() {
    let result = fetch_data().await;
}

async fn fetch_data() -> Result<String, Error> {
    // Async operations
    tokio::time::sleep(Duration::from_secs(1)).await;
    Ok("data".to_string())
}
```

### 2. Error Handling with ?

```rust
async fn process_request() -> Result<Response, Error> {
    let token = auth_manager.get_valid_token().await?;  // Propagate error
    let data = http_client.post(url, &payload).await?;  // Propagate error
    let response = convert_response(data)?;             // Propagate error
    Ok(response)
}
```

### 3. Shared State with Arc

```rust
use std::sync::Arc;

#[derive(Clone)]
struct AppState {
    auth_manager: Arc<AuthManager>,
    http_client: Arc<HttpClient>,
}

// Arc = Atomic Reference Counted (thread-safe shared ownership)
let state = AppState {
    auth_manager: Arc::new(AuthManager::new()?),
    http_client: Arc::new(HttpClient::new()?),
};
```

### 4. Mutable Shared State with Mutex

```rust
use tokio::sync::Mutex;

struct AuthManager {
    token: Mutex<Option<String>>,
}

impl AuthManager {
    async fn update_token(&self, new_token: String) {
        let mut token = self.token.lock().await;
        *token = Some(new_token);
    }
}
```

### 5. Serialization with Serde

```rust
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
struct Config {
    pub host: String,
    pub port: u16,
    #[serde(default)]  // Use Default::default() if missing
    pub debug: bool,
}

// Deserialize from JSON
let config: Config = serde_json::from_str(json_str)?;

// Serialize to JSON
let json = serde_json::to_string(&config)?;
```

---

## Debugging Tips

### 1. Print Debugging

```rust
// Simple print
println!("Value: {}", x);

// Debug print (requires #[derive(Debug)])
println!("Struct: {:?}", user);

// Pretty debug print
println!("Struct: {:#?}", user);

// Use dbg! macro (prints to stderr with file:line)
dbg!(&user);
```

### 2. Compiler Errors

Rust compiler errors are very helpful! Read them carefully.

```rust
error[E0382]: borrow of moved value: `s1`
  --> src/main.rs:4:20
   |
2  |     let s1 = String::from("hello");
   |         -- move occurs because `s1` has type `String`
3  |     let s2 = s1;
   |              -- value moved here
4  |     println!("{}", s1);
   |                    ^^ value borrowed here after move
```

**How to fix**: Use borrowing instead of moving:
```rust
let s2 = &s1;  // Borrow instead of move
```

### 3. Using rust-analyzer

- Hover over variables to see types
- Use "Go to Definition" (F12)
- Use "Find All References" (Shift+F12)
- Use "Rename Symbol" (F2)
- Check "Problems" panel for errors

---

## Testing

### Unit Tests

```rust
// In the same file as the code
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_addition() {
        assert_eq!(2 + 2, 4);
    }

    #[test]
    fn test_error_case() {
        let result = divide(10, 0);
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_async_function() {
        let result = fetch_data().await.unwrap();
        assert!(!result.is_empty());
    }
}
```

### Integration Tests

```rust
// In tests/ directory
use kiro_gateway::*;

#[tokio::test]
async fn test_full_flow() {
    let config = Config::load().unwrap();
    let auth = AuthManager::new(config.auth).unwrap();
    let token = auth.get_valid_token().await.unwrap();
    assert!(!token.is_empty());
}
```

---

## Common Mistakes and Solutions

### 1. Moved Value Error

**Problem**:
```rust
let s = String::from("hello");
process(s);
println!("{}", s);  // Error: s was moved
```

**Solution**: Use borrowing
```rust
let s = String::from("hello");
process(&s);  // Borrow instead
println!("{}", s);  // OK
```

### 2. Mutable Borrow While Immutable Borrow Exists

**Problem**:
```rust
let mut v = vec![1, 2, 3];
let first = &v[0];
v.push(4);  // Error: can't mutate while borrowed
println!("{}", first);
```

**Solution**: Limit borrow scope
```rust
let mut v = vec![1, 2, 3];
{
    let first = &v[0];
    println!("{}", first);
}  // Borrow ends here
v.push(4);  // OK
```

### 3. Async Function Not Awaited

**Problem**:
```rust
let result = fetch_data();  // Returns Future, not the value!
```

**Solution**: Add .await
```rust
let result = fetch_data().await?;
```

### 4. Unwrap on None/Err

**Problem**:
```rust
let value = option.unwrap();  // Panics if None!
```

**Solution**: Handle properly
```rust
let value = option.unwrap_or_default();
// Or
let value = match option {
    Some(v) => v,
    None => return Err(Error::NotFound),
};
```

---

## Learning Resources

### Essential Reading (in order)

1. **[The Rust Book](https://doc.rust-lang.org/book/)** - Start here (chapters 1-10)
2. **[Rust by Example](https://doc.rust-lang.org/rust-by-example/)** - Learn by doing
3. **[Tokio Tutorial](https://tokio.rs/tokio/tutorial)** - Async programming
4. **[Axum Examples](https://github.com/tokio-rs/axum/tree/main/examples)** - Web framework

### Quick References

- [Rust Cheat Sheet](https://cheats.rs/)
- [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/)
- [Cargo Book](https://doc.rust-lang.org/cargo/)

### Community

- [Rust Users Forum](https://users.rust-lang.org/)
- [Rust Discord](https://discord.gg/rust-lang)
- [r/rust](https://www.reddit.com/r/rust/)

---

## Your First Task: Phase 1

Ready to start? Here's your first task:

### Step 1: Set Up Project

```bash
cd kiro-gateway
cargo init --name kiro-gateway
```

### Step 2: Add Dependencies

Edit `Cargo.toml`:
```toml
[dependencies]
axum = "0.7"
tokio = { version = "1", features = ["full"] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
```

### Step 3: Create Hello World Server

Edit `src/main.rs`:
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
    
    let listener = tokio::net::TcpListener::bind("0.0.0.0:8000")
        .await
        .unwrap();
    
    println!("Server running on http://0.0.0.0:8000");
    
    axum::serve(listener, app)
        .await
        .unwrap();
}
```

### Step 4: Run It!

```bash
cargo run
```

Visit http://localhost:8000/health - you should see `{"status":"ok"}`

**Congratulations!** You've written your first Rust web server. 🎉

---

## Next Steps

1. Complete Phase 1 from the implementation plan
2. Read Rust Book chapters 1-10
3. Study the existing Python code to understand the logic
4. Start translating Python modules to Rust using the migration guide
5. Write tests as you go
6. Ask questions in the team chat or Rust forums

---

## Tips for Success

1. **Don't fight the compiler** - It's trying to help you. Read error messages carefully.
2. **Start simple** - Don't try to write perfect Rust immediately. Get it working, then refactor.
3. **Use clippy** - It teaches you Rust idioms: `cargo clippy`
4. **Read other people's code** - Check out popular Rust projects on GitHub
5. **Practice ownership** - This is the hardest concept. It gets easier with practice.
6. **Use the community** - Rust community is very helpful and welcoming

---

## Quick Command Reference

```bash
# Development
cargo check          # Fast error checking
cargo build          # Build debug version
cargo run            # Build and run
cargo test           # Run tests
cargo fmt            # Format code
cargo clippy         # Lint code

# Release
cargo build --release    # Optimized build
cargo run --release      # Run optimized version

# Dependencies
cargo add <crate>        # Add dependency
cargo update             # Update dependencies
cargo tree               # Show dependency tree

# Documentation
cargo doc --open         # Generate and open docs

# Cleaning
cargo clean              # Remove build artifacts
```

---

## Getting Help

**Stuck?** Here's how to get help:

1. **Read the error message** - Rust errors are very detailed
2. **Check the docs** - `cargo doc --open`
3. **Search the error** - Copy error code (e.g., E0382) into Google
4. **Ask the team** - We're here to help!
5. **Rust forums** - [users.rust-lang.org](https://users.rust-lang.org/)

Remember: Everyone struggles with Rust at first. The learning curve is steep, but the payoff is worth it!

Good luck! 🦀
