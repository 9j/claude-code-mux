# Claude Code Mux (ccm) - AI Assistant Guide

## Project Overview

Claude Code Mux is a high-performance, Rust-powered intelligent router and proxy that bridges Claude Code with multiple AI service providers. It exposes a fully Anthropic-compatible API while routing requests to 18+ providers (Anthropic, OpenAI, Google Gemini, Groq, OpenRouter, etc.) based on request characteristics.

**Binary name:** `ccm`
**Default config:** `~/.claude-code-mux/config.toml`
**Default port:** `13456`
**Architecture:** `Claude Code -> ccm (Anthropic API) -> Multiple AI Providers`

## Quick Reference

```bash
cargo build                # Debug build
cargo build --release      # Optimized release build (LTO + stripped)
cargo test                 # Run all tests (16 unit tests in router)
cargo test -- --nocapture  # Tests with stdout
cargo fmt                  # Format code
cargo fmt --check          # Check formatting without modifying
cargo clippy               # Lint check (must pass with no warnings)
cargo bench                # Run criterion benchmarks
cargo run -- start         # Run dev server
```

## Project Structure

```
src/
  main.rs                         # CLI entry point (clap), commands: start/stop/restart/status/init/model
  pid.rs                          # PID file management for process lifecycle
  cli/mod.rs                      # AppConfig, ServerConfig, RouterConfig, ModelConfig; TOML parsing; env var resolution
  models/mod.rs                   # Anthropic API data models (AnthropicRequest, MessageContent, Tool, etc.)
  router/mod.rs                   # Intelligent routing engine with priority-based model selection + 16 unit tests
  auth/
    mod.rs                        # Auth module exports
    oauth.rs                      # OAuth 2.0 PKCE client (Anthropic, OpenAI, Google)
    token_store.rs                # Persistent OAuth token storage and refresh
  providers/
    mod.rs                        # AnthropicProvider trait, AuthType enum
    registry.rs                   # Provider factory: config -> provider instances
    openai.rs                     # OpenAI + 10 OpenAI-compatible providers (OpenRouter, Groq, etc.)
    anthropic_compatible.rs       # Anthropic + z.ai, Minimax, ZenMux, Kimi
    gemini.rs                     # Google Gemini (OAuth, API key, Vertex AI)
    streaming.rs                  # SSE parsing and streaming utilities
    error.rs                      # ProviderError type
  server/
    mod.rs                        # Axum HTTP server, all API routes, AppState, streaming handler
    oauth_handlers.rs             # OAuth endpoints (/api/oauth/*)
    openai_compat.rs              # OpenAI-compatible /v1/chat/completions endpoint
config/                           # Example TOML configs and provider templates
docs/                             # Architecture docs, OAuth setup, design principles
benches/routing.rs                # Criterion benchmark (placeholder)
examples/oauth_login.rs           # OAuth login flow example
rapidspec/                        # RapidSpec workflow artifacts (AGENTS.md, specs)
```

## Architecture

### Core Data Flow

All requests are normalized to Anthropic API format internally. Providers handle format translation at their boundaries:

1. Client sends Anthropic-format request to ccm
2. Router inspects request and selects model based on priority rules
3. Provider translates Anthropic format -> provider-native format
4. Provider sends request, receives response
5. Provider translates response back to Anthropic format
6. ccm streams/returns Anthropic-format response to client

### Routing Priority (highest to lowest)

```
WebSearch > Subagent > Think > Background > Auto-map > Default
```

- **WebSearch**: Detected by `web_search*` tool type in request
- **Subagent**: `<CCM-SUBAGENT-MODEL>` XML tag in system prompt
- **Think**: `thinking.type == "enabled"` (Plan Mode)
- **Background**: Configurable regex match on requested model (default: `(?i)claude.*haiku`)
- **Auto-map**: Regex-based model name transformation (default: strip `^claude-` prefix)
- **Default**: Fallback model from config

### Provider Pattern

All providers implement the `AnthropicProvider` trait:
- `send_message()` - Non-streaming request
- `send_message_stream()` - SSE streaming request
- `count_tokens()` - Token counting
- `supports_model()` - Model capability check

Provider types: `anthropic`, `openai`, `gemini`, `openrouter`, `groq`, `together`, `fireworks`, `deepinfra`, `cerebras`, `moonshot`, `nebius`, `novitaai`, `baseten`, `z.ai`, `minimax`, `zenmux`, `kimi`

### Server Routes

| Route | Purpose |
|---|---|
| `/` | Admin UI (embedded HTML) |
| `/v1/messages` | Anthropic Messages API (main endpoint) |
| `/v1/messages/count_tokens` | Token counting |
| `/v1/chat/completions` | OpenAI-compatible endpoint |
| `/health` | Health check |
| `/api/models`, `/api/providers` | Config read APIs |
| `/api/config` | TOML config management |
| `/api/config/json` | JSON config management |
| `/api/restart` | Server restart |
| `/api/oauth/*` | OAuth flow endpoints |

## Key Conventions

### Rust Code Style

- Follow official Rust Style Guide; `cargo fmt` and `cargo clippy` must pass
- Use `anyhow::Result<T>` for general error propagation
- Use `thiserror` for domain-specific error types (`ProviderError`)
- Async code uses `tokio` runtime with `async-trait` for trait methods
- `#[serde(skip_serializing_if = "Option::is_none")]` for clean JSON serialization
- Tests are co-located with implementations in `#[cfg(test)] mod tests { ... }`

### Commit Messages

Follow [Conventional Commits](https://www.conventionalcommits.org/):

```
<type>(<scope>): <subject>
```

Types: `feat`, `fix`, `docs`, `style`, `refactor`, `perf`, `test`, `chore`
Scopes: `router`, `server`, `providers`, `auth`, `cli`, `admin`

### Configuration

- TOML format with sections: `[server]`, `[router]`, `[[providers]]`, `[[models]]`
- API keys support `$ENV_VAR_NAME` syntax for environment variable resolution
- Models have priority-based provider mappings for failover
- Config path auto-migrates from old locations on startup

## Architecture Guidelines

### Admin UI State Management

The admin UI (`src/server/admin.html`) uses two complementary state management patterns:

#### 1. URL-based State Management
See `@docs/url-state-management.md` for detailed documentation.

- Navigation state (tabs, views) is stored in URL parameters
- Enables shareable URLs, browser history, and bookmarking
- Example: `?tab=providers&view=add`

#### 2. LocalStorage-based State Management
See `@docs/localstorage-state-management.md` for detailed documentation.

**Critical Architecture Decision**: The server loads TOML config on startup and **does not reload until restart**. Therefore:

- **Correct**: Use localStorage as client-side cache
  - Page load: Fetch from server -> save to localStorage
  - All operations (add/delete/edit): Update localStorage only
  - "저장" button: Sync localStorage -> server
  - "저장 & 재시작" button: Sync -> restart server

- **Wrong**: Fetch from server after each operation
  - Server returns stale data until restart
  - Causes inconsistent UI state

**Key Functions**:
- `loadConfig()` - Fetch from server (only on page load)
- `saveToLocalStorage(config)` - Save to localStorage
- `syncToServer()` - Sync localStorage to server (only called by save buttons)
- All CRUD operations update localStorage only, then call `saveToLocalStorage()`

**When modifying admin UI**:
1. Never add server fetches in CRUD operations
2. All operations must update `appState.config` -> `saveToLocalStorage()`
3. Only save buttons call `syncToServer()`
4. Always notify user: "(저장 버튼을 눌러 적용하세요)"

## RapidSpec Workflow

This project uses the RapidSpec spec-driven development workflow. Reference `@/rapidspec/AGENTS.md` when:
- Planning features or changes
- Creating proposals or specs
- Making architectural decisions
- Need clarification on workflow

Keep this file so `rapid update` can refresh instructions.

## Tech Stack

| Component | Technology |
|---|---|
| Language | Rust 2021 edition (1.70+) |
| Web framework | Axum 0.7 |
| Async runtime | Tokio 1 |
| HTTP client | reqwest 0.12 (native-tls) |
| CLI | clap 4 |
| Config | TOML (serde + toml 0.8) |
| Auth | oauth2 4.0 with PKCE |
| Concurrency | dashmap 5 (concurrent HashMap) |
| Token counting | tiktoken-rs 0.5 |
| Logging | tracing 0.1 + tracing-subscriber |
| Testing | tokio-test, mockito, criterion, proptest |
| License | MIT |
