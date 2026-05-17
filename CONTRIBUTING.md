# Contributing to Kiro Gateway

Thanks for your interest in contributing!

## Philosophy

Kiro Gateway is a **transparent proxy** - we fix API-level issues while preserving user intent. When solving problems, we build systems that handle entire classes of issues, not one-off patches. We test paranoidly (happy path + edge cases + error scenarios), write clean code (typed, documented, traced), and make errors actionable for users.

## Getting Started

1. Fork and clone the repo
2. Install Rust 1.75+ via [rustup](https://rustup.rs/)
3. Copy `.env.example` to `.env` and configure
4. Build & test: `cargo test --bin kiro-gateway`

## Development Workflow

```bash
git checkout -b fix/your-fix
git checkout -b feat/your-feature

cargo test --bin kiro-gateway
cargo clippy --bin kiro-gateway --all-targets -- -D warnings
cargo fmt --all -- --check

git commit -m "fix(scope): description"
git push origin your-branch
```

## Standards

- **English only** - All code, comments, docstrings, and identifiers must be in English (except specific cases like Unicode tests).
- **Type-safe** - Idiomatic Rust: prefer enums + `Result` over panics; no `unwrap()` in request paths.
- **Docs** - Public items in `src/` modules deserve doc comments when intent isn't obvious from the name.
- **Logging** - Use `tracing` macros at key decision points (`info!` for business logic, `debug!` for technical detail, `error!` for failures).
- **Error handling** - Use the project `Error` enum; never swallow errors silently.
- **No tech debt** - Clean up hardcoded values and duplication immediately.
- **Complete consistency** - Changes must be applied to BOTH OpenAI and Anthropic APIs, and to BOTH streaming and non-streaming modes.
- **Tests required** - Every commit must include unit tests (edge cases, error scenarios, not just happy path). Use `#[cfg(test)] mod tests` colocated with the module under test, mirroring existing patterns.

## Pull Requests

**Your PR quality reflects your engagement with the project.** PRs without tests, with non-English code, or missing consistency across architecture suggest a quick hack and fix rather than thoughtful contribution. We review all PRs, but those demonstrating care for code quality, comprehensive testing, and architectural understanding receive priority attention and faster merges.

**Before submitting:**
- Tests pass (`cargo test --bin kiro-gateway`), including edge cases
- `cargo clippy --bin kiro-gateway --all-targets -- -D warnings` is clean
- Code follows project style (`cargo fmt`)
- Error messages are user-friendly
- No placeholders or TODOs
- Changes are focused. Don't mix functional changes with mass formatting/whitespace fixes across many files

**PR should include:**
- Clear description of what and why
- Link to related issue
- Test coverage summary

**Keep it reviewable:**
- If fixing formatting, limit it to files you're actually changing
- Avoid auto-formatter changes across the entire codebase in the same PR as functional changes

## CLA

All contributors must sign the Contributor License Agreement (automated via bot).

## Questions?

- **Bug reports:** [Open an issue](https://github.com/jwadow/kiro-gateway/issues)
- **Feature ideas:** Discuss in an issue first
- **Questions:** [Start a discussion](https://github.com/jwadow/kiro-gateway/discussions)

## Recognition

Contributors are listed in [`CONTRIBUTORS.md`](CONTRIBUTORS.md).

---

**For detailed guidelines:** See [`AGENTS.md`](AGENTS.md)
