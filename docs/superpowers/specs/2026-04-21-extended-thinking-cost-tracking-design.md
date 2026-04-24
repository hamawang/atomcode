# Extended Thinking + Cost Tracking

Date: 2026-04-21

## Overview

Two small P0 features:
1. **Extended Thinking**: Enable Claude's native thinking mode for deeper reasoning
2. **Cost Tracking**: Show dollar cost in `/cost` based on token usage × model pricing

## Feature 1: Extended Thinking

### Scope
- Claude provider only (OpenAI/Ollama unaffected)
- Config-driven: `thinking_budget` field in provider config
- Response handling: already supported via existing `StreamEvent::Reasoning`

### Implementation

In `claude.rs` `build_request_body()`, add `thinking` parameter when `thinking_budget > 0`:

```json
{
  "thinking": {
    "type": "enabled",
    "budget_tokens": 10000
  }
}
```

Config addition in `ProviderConfig`:
```toml
[providers.claude]
type = "claude"
thinking_budget = 10000  # 0 = disabled (default)
```

### Response Handling
Claude returns thinking content as `content_block_start` with `type: "thinking"`, followed by `content_block_delta` with `type: "thinking_delta"`. These need to be parsed and emitted as `StreamEvent::Reasoning`.

### Files to modify
- `crates/atomcode-core/src/config/provider.rs` — add `thinking_budget` field
- `crates/atomcode-core/src/provider/claude.rs` — inject thinking param + parse thinking blocks

## Feature 2: Cost Tracking

### Scope
- Price table for major models
- Track prompt/completion/cached tokens separately in UiState
- `/cost` shows dollar amount

### Pricing Module

New file `crates/atomcode-core/src/pricing.rs`:

```rust
pub fn cost_per_million(model: &str) -> (f64, f64) {
    // Returns (input_price, output_price) per million tokens
    match model {
        // Claude
        m if m.contains("opus") => (15.0, 75.0),
        m if m.contains("sonnet") => (3.0, 15.0),
        m if m.contains("haiku") => (0.25, 1.25),
        // OpenAI
        m if m.contains("gpt-4o") => (2.5, 10.0),
        m if m.contains("gpt-4.1") => (2.0, 8.0),
        // DeepSeek
        m if m.contains("deepseek") => (0.27, 1.1),
        // Qwen
        m if m.contains("qwen") => (0.5, 2.0),
        // Default
        _ => (1.0, 3.0),
    }
}
```

### Token Tracking

In `UiState`, extend from single `total_tokens` to:
```rust
pub prompt_tokens: usize,
pub completion_tokens: usize,
pub cached_tokens: usize,
```

Update on each `AgentEvent::Usage`.

### `/cost` Display
```
  Session cost: $0.42
    Prompt:     12,345 tokens
    Completion:  3,456 tokens
    Cached:      8,000 tokens
    Model:       deepseek-chat
```

### Files to modify
- `crates/atomcode-core/src/pricing.rs` — new file, price table
- `crates/atomcode-core/src/lib.rs` — add `pub mod pricing;`
- `crates/atomcode-tuix/src/state.rs` — extend token tracking fields
- `crates/atomcode-tuix/src/event_loop/commands.rs` — enhance `/cost` display
- `crates/atomcode-tuix/src/event_loop/mod.rs` — update token tracking on Usage event
