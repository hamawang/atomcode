# Contributing to AtomCode

Thank you for your interest in contributing to AtomCode! This guide will help you get started.

## Quick Start

1. **Fork** the repository on [AtomGit](https://atomgit.com/atomgit_atomcode/atomcode)
2. **Clone** your fork:
   ```bash
   git clone https://atomgit.com/<your-username>/atomcode.git
   cd atomcode
   ```
3. **Create a branch**:
   ```bash
   git checkout -b feat/your-feature
   ```
4. **Build and test**:
   ```bash
   cargo build && cargo test && cargo clippy
   ```
5. **Push** and open a **Pull Request** against `main`

## Development Environment

### Prerequisites

- **Rust 1.75+** — install via [rustup](https://rustup.rs/)
- **Git**
- A supported LLM provider API key (for runtime testing only — unit tests don't require one)

### Build Commands

```bash
# Debug build (fast compile)
cargo build

# Release build (optimized)
cargo build --release

# Run TUI in dev mode
cargo run -p atomcode-cli

# Run daemon
cargo run -p atomcode-daemon

# Run all tests
cargo test

# Run tests for a specific crate
cargo test -p atomcode-core
cargo test -p atomcode-daemon

# Lint
cargo clippy

# Format
cargo fmt
```

## Architecture Overview

AtomCode is a Rust workspace with four crates:

```
crates/
  atomcode-core/     # Headless library — no TUI dependency
    agent/           # AgentLoop: autonomous tool-use loop
    turn/            # TurnRunner, permission decider, datalog
    tool/            # Tool trait + built-in tools
    provider/        # LlmProvider trait (OpenAI, Claude, Ollama)
    conversation/    # Message types, context windowing
    session/         # Persistent session management
    semantic/        # tree-sitter based code analysis
    graph/           # Code graph (symbols, references, callers)

  atomcode-tui/      # Terminal UI (ratatui + crossterm)
  atomcode-tuix/     # New Terminal UI (retained mode, crossterm native)
  atomcode-cli/      # Binary entry point (CLI args, first-run wizard)
  atomcode-daemon/   # HTTP/SSE API server
```

### Key Abstractions

- **`Tool` trait** (`crates/atomcode-core/src/tool/mod.rs`) — every built-in tool implements this. Three methods: `definition()`, `approval()`, `execute()`.
- **`LlmProvider` trait** (`crates/atomcode-core/src/provider/mod.rs`) — abstracts LLM API calls. Implement this to add a new model provider.
- **`AgentLoop`** (`crates/atomcode-core/src/agent/mod.rs`) — the main agent loop that orchestrates tool calls, manages context, and drives conversations.

## How to Add a New Tool

1. Create a new file in `crates/atomcode-core/src/tool/`, e.g., `my_tool.rs`
2. Define your struct and implement the `Tool` trait:

```rust
use anyhow::Result;
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::json;

use super::{ApprovalRequirement, Tool, ToolContext, ToolDef, ToolResult};

pub struct MyTool;

#[derive(Deserialize)]
struct MyArgs {
    input: String,
}

#[async_trait]
impl Tool for MyTool {
    fn definition(&self) -> ToolDef {
        ToolDef {
            name: "my_tool",
            description: "Description of what this tool does".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "input": {
                        "type": "string",
                        "description": "The input parameter"
                    }
                },
                "required": ["input"]
            }),
        }
    }

    fn approval(&self, _args: &str) -> ApprovalRequirement {
        // AutoApprove for read-only operations
        // RequireApproval("reason".into()) for destructive operations
        ApprovalRequirement::AutoApprove
    }

    async fn execute(&self, args: &str, ctx: &ToolContext) -> Result<ToolResult> {
        let parsed: MyArgs = serde_json::from_str(args)?;
        let wd = ctx.working_dir.read().await.clone();
        // ... your logic here ...
        Ok(ToolResult {
            call_id: String::new(),
            output: format!("Result: {}", parsed.input),
            success: true,
        })
    }
}
```

3. Add `pub mod my_tool;` to `crates/atomcode-core/src/tool/mod.rs`
4. Register it in `crates/atomcode-cli/src/main.rs`:

```rust
use atomcode_core::tool::my_tool::MyTool;
// ...
if enabled("my_tool") { tool_registry.register(Box::new(MyTool)); }
```

5. Write tests and run `cargo test`

## How to Add a New Provider

1. Create a new file in `crates/atomcode-core/src/provider/`, e.g., `my_provider.rs`
2. Implement the `LlmProvider` trait (see `openai.rs` or `claude.rs` for examples)
3. Add `pub mod my_provider;` to `crates/atomcode-core/src/provider/mod.rs`
4. Register it in `create_provider()` function

## Branch Naming

| Prefix | Purpose |
|--------|---------|
| `feat/` | New feature |
| `fix/` | Bug fix |
| `refactor/` | Code refactoring (no behavior change) |
| `docs/` | Documentation only |
| `chore/` | Build, CI, tooling changes |
| `test/` | Adding or improving tests |

## Code Guidelines

- **Tech-stack neutral** — never hardcode language-specific logic in the core engine
- **Graceful tool failures** — return errors as observations to the LLM, never panic
- **Destructive operations require approval** — use `RequireApproval` in `approval()`
- **Keep system prompt compact** — ~1.5K tokens
- **Run `cargo fmt` and `cargo clippy`** before submitting
- **Write tests** for new functionality

## Where to Start

- **Add a new tool** — implement `Tool` trait in `crates/atomcode-core/src/tool/`
- **Add a new provider** — implement `LlmProvider` in `crates/atomcode-core/src/provider/`
- **Improve the TUI** — rendering in `crates/atomcode-tuix/src/`
- **Add tests** — especially for `atomcode-daemon`
- **Fix bugs** — check [Issues](https://atomgit.com/atomgit_atomcode/atomcode/issues)
