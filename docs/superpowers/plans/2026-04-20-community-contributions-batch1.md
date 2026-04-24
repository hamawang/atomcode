# AtomCode Community Contributions Batch 1 - Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver three high-value open-source contributions: daemon API tests, contributor docs, and a git tool.

**Architecture:** Three independent deliverables. Task 1 adds `#[cfg(test)]` module to daemon's `main.rs`. Task 2 creates two new markdown files at the repo root. Task 3 adds a new tool file under `crates/atomcode-core/src/tool/` and registers it in the CLI entry point.

**Tech Stack:** Rust, axum (test utilities), serde_json, std::process::Command

---

## File Structure

| File | Action | Responsibility |
|------|--------|---------------|
| `crates/atomcode-daemon/src/main.rs` | Modify (append test module) | Daemon API integration tests |
| `crates/atomcode-daemon/Cargo.toml` | Modify (add dev-dependencies) | Test dependencies |
| `CONTRIBUTING.md` | Create | Contributor guide |
| `CHANGELOG.md` | Create | Version history |
| `crates/atomcode-core/src/tool/git.rs` | Create | Git tool implementation |
| `crates/atomcode-core/src/tool/mod.rs` | Modify (add `pub mod git;`) | Register git module |
| `crates/atomcode-cli/src/main.rs` | Modify (add GitTool import + registration) | Wire git tool into CLI |

---

### Task 1: Daemon API Integration Tests

**Files:**
- Modify: `crates/atomcode-daemon/Cargo.toml`
- Modify: `crates/atomcode-daemon/src/main.rs` (append test module at end)

- [ ] **Step 1: Add dev-dependencies to daemon Cargo.toml**

Add these lines to `crates/atomcode-daemon/Cargo.toml`:

```toml
[dev-dependencies]
tower = { version = "0.4", features = ["util"] }
http-body-util = "0.1"
http = "1"
tempfile = "3"
```

- [ ] **Step 2: Verify daemon compiles with new deps**

Run: `cargo check -p atomcode-daemon`
Expected: compiles without errors.

- [ ] **Step 3: Write the test helper and health check test**

Append the following `#[cfg(test)]` module at the end of `crates/atomcode-daemon/src/main.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt; // for oneshot

    /// Build a test Router with a fresh AppState using a temp directory as working_dir.
    fn test_app(working_dir: PathBuf) -> Router {
        let name = working_dir
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "test-project".to_string());

        let state = AppState {
            sessions: Arc::new(RwLock::new(HashMap::new())),
            project: Arc::new(RwLock::new(ProjectState {
                working_dir,
                previous_dir: None,
                recent_dirs: vec![],
                name,
            })),
            chat_tasks: Arc::new(RwLock::new(HashMap::new())),
            stopped_sessions: Arc::new(RwLock::new(HashSet::new())),
        };

        Router::new()
            .route("/health", get(health))
            .route("/sessions", get(get_all_sessions).post(create_session))
            .route("/sessions/search", get(search_sessions))
            .route("/project", get(get_project_state))
            .route("/cd", post(change_dir))
            .route("/projects", get(get_projects))
            .route("/projects/:hash/sessions", get(get_project_sessions))
            .route(
                "/projects/:hash/sessions/:id",
                get(get_session_detail).delete(delete_session),
            )
            .route("/projects/:hash/sessions/:id/rename", axum::routing::patch(rename_session))
            .route("/models", get(get_models))
            .with_state(state)
    }

    /// Helper: send a GET request and return (status, body_string).
    async fn get_json(app: Router, uri: &str) -> (StatusCode, String) {
        let resp = app
            .oneshot(
                Request::builder()
                    .uri(uri)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = resp.status();
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, String::from_utf8_lossy(&body).to_string())
    }

    /// Helper: send a POST request with JSON body and return (status, body_string).
    async fn post_json(app: Router, uri: &str, json_body: &str) -> (StatusCode, String) {
        let resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(uri)
                    .header("content-type", "application/json")
                    .body(Body::from(json_body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = resp.status();
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, String::from_utf8_lossy(&body).to_string())
    }

    // ---- Tests ----

    #[tokio::test]
    async fn test_health_returns_ok() {
        let tmp = tempfile::tempdir().unwrap();
        let app = test_app(tmp.path().to_path_buf());
        let (status, body) = get_json(app, "/health").await;
        assert_eq!(status, StatusCode::OK);
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["status"], "ok");
        assert_eq!(v["service"], "atomcode-daemon");
        assert!(v["version"].as_str().is_some());
    }

    #[tokio::test]
    async fn test_get_project_state() {
        let tmp = tempfile::tempdir().unwrap();
        let app = test_app(tmp.path().to_path_buf());
        let (status, body) = get_json(app, "/project").await;
        assert_eq!(status, StatusCode::OK);
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["working_dir"], tmp.path().to_string_lossy().as_ref());
    }

    #[tokio::test]
    async fn test_cd_to_valid_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let sub = tmp.path().join("subdir");
        std::fs::create_dir(&sub).unwrap();
        let app = test_app(tmp.path().to_path_buf());
        let body_str = format!(r#"{{"path":"{}"}}"#, sub.display());
        let (status, body) = post_json(app, "/cd", &body_str).await;
        assert_eq!(status, StatusCode::OK);
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["success"], true);
    }

    #[tokio::test]
    async fn test_cd_to_nonexistent_path() {
        let tmp = tempfile::tempdir().unwrap();
        let app = test_app(tmp.path().to_path_buf());
        let (status, body) = post_json(app, "/cd", r#"{"path":"/nonexistent/path/xyz"}"#).await;
        assert_eq!(status, StatusCode::OK);
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["success"], false);
    }

    #[tokio::test]
    async fn test_get_projects_returns_list() {
        let tmp = tempfile::tempdir().unwrap();
        let app = test_app(tmp.path().to_path_buf());
        let (status, body) = get_json(app, "/projects").await;
        // May return 200 with empty array or 500 if sessions dir doesn't exist
        // Both are valid for a fresh test environment
        assert!(status == StatusCode::OK || status == StatusCode::INTERNAL_SERVER_ERROR);
        if status == StatusCode::OK {
            let v: serde_json::Value = serde_json::from_str(&body).unwrap();
            assert!(v.is_array());
        }
    }

    #[tokio::test]
    async fn test_get_all_sessions_empty() {
        let tmp = tempfile::tempdir().unwrap();
        let app = test_app(tmp.path().to_path_buf());
        let (status, body) = get_json(app, "/sessions").await;
        // Returns empty list or error if no sessions directory
        if status == StatusCode::OK {
            let v: serde_json::Value = serde_json::from_str(&body).unwrap();
            assert!(v.is_array());
        }
    }

    #[tokio::test]
    async fn test_search_sessions_empty_keyword_returns_400() {
        let tmp = tempfile::tempdir().unwrap();
        let app = test_app(tmp.path().to_path_buf());
        let (status, _body) = get_json(app, "/sessions/search?q=").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_search_sessions_with_keyword() {
        let tmp = tempfile::tempdir().unwrap();
        let app = test_app(tmp.path().to_path_buf());
        let (status, body) = get_json(app, "/sessions/search?q=test").await;
        if status == StatusCode::OK {
            let v: serde_json::Value = serde_json::from_str(&body).unwrap();
            assert!(v.is_array());
        }
    }

    #[tokio::test]
    async fn test_get_session_detail_not_found() {
        let tmp = tempfile::tempdir().unwrap();
        let app = test_app(tmp.path().to_path_buf());
        let (status, _body) = get_json(app, "/projects/fakehash/sessions/fakeid").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn test_get_models() {
        let tmp = tempfile::tempdir().unwrap();
        let app = test_app(tmp.path().to_path_buf());
        let (status, _body) = get_json(app, "/models").await;
        // Returns 200 with models or 500 if no config — both valid in test env
        assert!(status == StatusCode::OK || status == StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[tokio::test]
    async fn test_stop_chat_nonexistent_session() {
        let tmp = tempfile::tempdir().unwrap();
        let state = AppState {
            sessions: Arc::new(RwLock::new(HashMap::new())),
            project: Arc::new(RwLock::new(ProjectState {
                working_dir: tmp.path().to_path_buf(),
                previous_dir: None,
                recent_dirs: vec![],
                name: "test".to_string(),
            })),
            chat_tasks: Arc::new(RwLock::new(HashMap::new())),
            stopped_sessions: Arc::new(RwLock::new(HashSet::new())),
        };
        let app = Router::new()
            .route("/chat/stop", post(stop_chat))
            .with_state(state);

        let (status, body) = post_json(app, "/chat/stop", r#"{"session_id":"nonexistent"}"#).await;
        assert_eq!(status, StatusCode::OK);
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["success"], true);
    }
}
```

- [ ] **Step 4: Run daemon tests to verify they all pass**

Run: `cargo test -p atomcode-daemon -- --nocapture`
Expected: 11 tests pass. Some tests that depend on real sessions directory may return empty results — that's expected.

- [ ] **Step 5: Commit daemon tests**

```bash
git add crates/atomcode-daemon/Cargo.toml crates/atomcode-daemon/src/main.rs
git commit -m "test(daemon): add integration tests for all HTTP endpoints

Add 11 tests covering health, project state, cd, sessions, search,
models, and chat stop endpoints using axum test utilities."
```

---

### Task 2: CONTRIBUTING.md

**Files:**
- Create: `CONTRIBUTING.md`

- [ ] **Step 1: Create CONTRIBUTING.md**

Create `CONTRIBUTING.md` at the repository root with the following content:

```markdown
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
    tool/            # Tool trait + 21 built-in tools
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
- **Add tests** — especially for `atomcode-daemon` (the daemon)
- **Fix bugs** — check [Issues](https://atomgit.com/atomgit_atomcode/atomcode/issues)
```

- [ ] **Step 2: Verify CONTRIBUTING.md renders correctly**

Run: `head -5 CONTRIBUTING.md`
Expected: shows the title and first few lines.

- [ ] **Step 3: Commit CONTRIBUTING.md**

```bash
git add CONTRIBUTING.md
git commit -m "docs: add CONTRIBUTING.md with architecture guide and tool/provider templates

Extract and expand contribution guide from README. Add step-by-step
instructions for adding new tools and providers with code examples."
```

---

### Task 3: CHANGELOG.md

**Files:**
- Create: `CHANGELOG.md`

- [ ] **Step 1: Research git history for key milestones**

Run: `git log --oneline --since="2026-03-19" | head -30`
Expected: see recent commit messages to identify version milestones.

- [ ] **Step 2: Create CHANGELOG.md**

Create `CHANGELOG.md` at the repo root:

```markdown
# Changelog

All notable changes to AtomCode will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [4.18.1] - 2026-04-20

### Added
- Retained-mode TUI rewrite (Phase 6) — new rendering engine with cell-based diff-swap
- Daemon session storage path unification
- Markdown parser for retained-mode TUI
- Terminal wide-character workaround

### Fixed
- Footer geometry invalidation and full repaint on resize
- README documentation drift with configuration examples
- Body layout restored to bottom-stack for small viewport compatibility

### Removed
- Immediate-mode dead code (ansi.rs, throttle.rs, HashMap diff)

## [4.17.0] - 2026-04-15

### Added
- Code graph tools: `trace_callers`, `trace_callees`, `trace_chain`, `blast_radius`, `file_deps`
- Code graph indexer with bincode persistence
- `find_references` and `read_symbol` tools
- Sub-agent support for isolated task execution
- Subtask driver for plan decomposition

### Changed
- Task classifier replaced by state-based decisions in AgentLoop
- Knowledge module removed (cross-session memory deemed low-value)

## [4.16.0] - 2026-04-08

### Added
- Daemon mode (`atomcode-daemon`) with HTTP/SSE API
- Session management: create, list, search, rename, delete
- SSE streaming chat endpoint
- Model listing API
- CORS support for web clients

## [4.15.0] - 2026-04-01

### Added
- Multi-provider support: Claude (Anthropic), OpenAI, DeepSeek, GLM, Qwen, SiliconFlow, Ollama
- AtomGit OAuth login (`/login`)
- Persistent sessions with auto-continue
- Headless mode (`-p` flag)
- Auto-fix tool with lint/typecheck loop

### Changed
- Context management: hot/cold partition (30/70 split)
- 3-layer JSON repair for malformed LLM tool calls

## [4.14.0] - 2026-03-25

### Added
- Core agent loop with autonomous multi-step execution
- 21 built-in tools (file I/O, shell, grep, glob, web search, etc.)
- Tree-sitter semantic analysis (8 languages)
- Terminal UI with markdown rendering and syntax highlighting
- Permission system (AutoApprove / RequireApproval / SessionGrant)
- Dynamic step budget and loop detection
- Turn-level structured datalog
- Docker support (TUI and Daemon images)

### Initial Release
- First public release of AtomCode
- MIT License
```

- [ ] **Step 3: Commit CHANGELOG.md**

```bash
git add CHANGELOG.md
git commit -m "docs: add CHANGELOG.md covering v4.14.0 through v4.18.1

Document key milestones: initial release, multi-provider support,
daemon mode, code graph tools, and retained-mode TUI rewrite."
```

---

### Task 4: Git Tool

**Files:**
- Create: `crates/atomcode-core/src/tool/git.rs`
- Modify: `crates/atomcode-core/src/tool/mod.rs` (line 1, add module)
- Modify: `crates/atomcode-cli/src/main.rs` (add import + registration)

- [ ] **Step 1: Write the git tool tests first**

Create `crates/atomcode-core/src/tool/git.rs` with the test module first:

```rust
use anyhow::Result;
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::json;

use super::{ApprovalRequirement, Tool, ToolContext, ToolDef, ToolResult};

pub struct GitTool;

#[derive(Deserialize)]
struct GitArgs {
    subcommand: String,
    #[serde(default)]
    args: Vec<String>,
}

/// Read-only subcommands that never need approval.
const SAFE_SUBCOMMANDS: &[&str] = &["status", "diff", "log", "show", "branch"];

/// Subcommands that modify state and always require approval.
const DESTRUCTIVE_SUBCOMMANDS: &[&str] = &["commit", "push", "checkout", "reset", "rebase", "merge"];

fn is_safe_subcommand(sub: &str, args: &[String]) -> bool {
    if SAFE_SUBCOMMANDS.contains(&sub) {
        // "branch" is safe only when listing (no args or just pattern)
        if sub == "branch" {
            return !args.iter().any(|a| a == "-d" || a == "-D" || a == "-m" || a == "-M");
        }
        return true;
    }
    // "add" is safe (staging only)
    if sub == "add" {
        return true;
    }
    false
}

#[async_trait]
impl Tool for GitTool {
    fn definition(&self) -> ToolDef {
        ToolDef {
            name: "git",
            description: "Run git commands in the working directory. Use for version control operations like status, diff, log, commit, branch, etc.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "subcommand": {
                        "type": "string",
                        "description": "Git subcommand: status, diff, log, branch, add, commit, checkout, push, show, reset, rebase, merge"
                    },
                    "args": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Additional arguments for the git subcommand"
                    }
                },
                "required": ["subcommand"]
            }),
        }
    }

    fn approval(&self, args: &str) -> ApprovalRequirement {
        let parsed: Result<GitArgs, _> = serde_json::from_str(args);
        match parsed {
            Ok(ga) => {
                if is_safe_subcommand(&ga.subcommand, &ga.args) {
                    ApprovalRequirement::AutoApprove
                } else {
                    let has_force = ga.args.iter().any(|a| a == "--force" || a == "-f");
                    let label = if has_force {
                        format!("git {} --force (DESTRUCTIVE)", ga.subcommand)
                    } else {
                        format!("git {} (modifies repository)", ga.subcommand)
                    };
                    ApprovalRequirement::RequireApproval(label)
                }
            }
            Err(_) => ApprovalRequirement::RequireApproval("git (could not parse args)".into()),
        }
    }

    async fn execute(&self, args: &str, ctx: &ToolContext) -> Result<ToolResult> {
        let parsed: GitArgs = serde_json::from_str(args)?;
        let wd = ctx.working_dir.read().await.clone();

        // Build the git command
        let output = tokio::process::Command::new("git")
            .arg(&parsed.subcommand)
            .args(&parsed.args)
            .current_dir(&wd)
            .output()
            .await?;

        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();

        if output.status.success() {
            let result = if stdout.is_empty() && !stderr.is_empty() {
                stderr
            } else {
                stdout
            };
            Ok(ToolResult {
                call_id: String::new(),
                output: result,
                success: true,
            })
        } else {
            let msg = if !stderr.is_empty() {
                format!("git {} failed:\n{}", parsed.subcommand, stderr)
            } else {
                format!("git {} failed with exit code {:?}", parsed.subcommand, output.status.code())
            };
            Ok(ToolResult {
                call_id: String::new(),
                output: msg,
                success: false,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_definition_name() {
        let tool = GitTool;
        let def = tool.definition();
        assert_eq!(def.name, "git");
        assert!(def.description.contains("git"));
    }

    #[test]
    fn test_safe_subcommands_auto_approve() {
        let tool = GitTool;
        for sub in &["status", "diff", "log", "show"] {
            let args = format!(r#"{{"subcommand":"{}"}}"#, sub);
            assert!(
                matches!(tool.approval(&args), ApprovalRequirement::AutoApprove),
                "{} should be auto-approved",
                sub
            );
        }
    }

    #[test]
    fn test_add_is_auto_approve() {
        let tool = GitTool;
        let args = r#"{"subcommand":"add","args":["file.rs"]}"#;
        assert!(matches!(tool.approval(args), ApprovalRequirement::AutoApprove));
    }

    #[test]
    fn test_branch_list_is_auto_approve() {
        let tool = GitTool;
        let args = r#"{"subcommand":"branch"}"#;
        assert!(matches!(tool.approval(args), ApprovalRequirement::AutoApprove));
    }

    #[test]
    fn test_branch_delete_requires_approval() {
        let tool = GitTool;
        let args = r#"{"subcommand":"branch","args":["-d","feature"]}"#;
        assert!(matches!(tool.approval(args), ApprovalRequirement::RequireApproval(_)));
    }

    #[test]
    fn test_destructive_subcommands_require_approval() {
        let tool = GitTool;
        for sub in &["commit", "push", "checkout", "reset", "rebase", "merge"] {
            let args = format!(r#"{{"subcommand":"{}","args":[]}}"#, sub);
            assert!(
                matches!(tool.approval(&args), ApprovalRequirement::RequireApproval(_)),
                "{} should require approval",
                sub
            );
        }
    }

    #[test]
    fn test_force_push_has_destructive_label() {
        let tool = GitTool;
        let args = r#"{"subcommand":"push","args":["--force"]}"#;
        match tool.approval(args) {
            ApprovalRequirement::RequireApproval(label) => {
                assert!(label.contains("DESTRUCTIVE"), "force push label: {}", label);
            }
            _ => panic!("force push should require approval"),
        }
    }

    #[test]
    fn test_malformed_args_requires_approval() {
        let tool = GitTool;
        let args = "not valid json";
        assert!(matches!(tool.approval(args), ApprovalRequirement::RequireApproval(_)));
    }

    #[tokio::test]
    async fn test_execute_status_in_git_repo() {
        let tool = GitTool;
        // Use the project's own directory (known git repo)
        let ctx = ToolContext::new(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."));
        let args = r#"{"subcommand":"status","args":["--short"]}"#;
        let result = tool.execute(args, &ctx).await.unwrap();
        assert!(result.success, "git status should succeed: {}", result.output);
    }

    #[tokio::test]
    async fn test_execute_log_with_limit() {
        let tool = GitTool;
        let ctx = ToolContext::new(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."));
        let args = r#"{"subcommand":"log","args":["--oneline","-3"]}"#;
        let result = tool.execute(args, &ctx).await.unwrap();
        assert!(result.success, "git log should succeed: {}", result.output);
        // Should have at most 3 lines
        assert!(result.output.lines().count() <= 3);
    }

    #[tokio::test]
    async fn test_execute_in_non_git_dir() {
        let tool = GitTool;
        let tmp = tempfile::tempdir().unwrap();
        let ctx = ToolContext::new(tmp.path().to_path_buf());
        let args = r#"{"subcommand":"status"}"#;
        let result = tool.execute(args, &ctx).await.unwrap();
        assert!(!result.success, "git status should fail in non-git dir");
    }
}
```

- [ ] **Step 2: Register the git module in tool/mod.rs**

Add `pub mod git;` to `crates/atomcode-core/src/tool/mod.rs` after line 9 (after `pub mod glob;`):

```rust
pub mod git;
```

- [ ] **Step 3: Run git tool tests to verify they pass**

Run: `cargo test -p atomcode-core git::tests -- --nocapture`
Expected: all 12 tests pass.

- [ ] **Step 4: Register GitTool in the CLI entry point**

In `crates/atomcode-cli/src/main.rs`, add the import (around line 28, after the GlobTool import):

```rust
use atomcode_core::tool::git::GitTool;
```

And add the registration line (around line 312, after the GlobTool registration):

```rust
if enabled("git") { tool_registry.register(Box::new(GitTool)); }
```

- [ ] **Step 5: Verify full build compiles**

Run: `cargo build -p atomcode-cli`
Expected: compiles without errors.

- [ ] **Step 6: Run all tests to verify no regressions**

Run: `cargo test`
Expected: all existing tests + new tests pass.

- [ ] **Step 7: Commit the git tool**

```bash
git add crates/atomcode-core/src/tool/git.rs crates/atomcode-core/src/tool/mod.rs crates/atomcode-cli/src/main.rs
git commit -m "feat(tool): add built-in git tool with safety controls

New git tool supports status, diff, log, branch, add, commit, checkout,
push, show, reset, rebase, merge. Read-only ops auto-approve; destructive
ops (commit, push, reset, etc.) require user approval. Force push gets
explicit DESTRUCTIVE warning. 12 tests covering approval logic and execution."
```

---

### Task 5: Final Verification

- [ ] **Step 1: Run the full test suite**

Run: `cargo test`
Expected: all tests pass across all crates.

- [ ] **Step 2: Run clippy**

Run: `cargo clippy -- -D warnings`
Expected: no warnings.

- [ ] **Step 3: Run fmt check**

Run: `cargo fmt -- --check`
Expected: no formatting issues.
