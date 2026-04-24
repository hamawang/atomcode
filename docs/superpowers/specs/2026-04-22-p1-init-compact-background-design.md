# P1: /init + /compact + /background

Date: 2026-04-22

## Overview

Three P1 features to close the gap with Claude Code:
1. `/init` — generate .atomcode.md project instructions from project scan
2. `/compact` — manual conversation compression trigger
3. `/background` — user-triggered background agent for parallel tasks

## Feature 1: /init

### Scope
- Scan project structure (reuse project_context.rs detection)
- Generate .atomcode.md with project name, tech stack, build commands
- Warn if file already exists, require confirmation to overwrite

### Implementation

New module `crates/atomcode-core/src/init.rs`:
```rust
pub fn generate_project_instructions(working_dir: &Path) -> String
```

Detects:
- `Cargo.toml` → Rust project, `cargo build/test/clippy`
- `package.json` → Node.js, `npm install/test/lint`
- `pom.xml` → Java/Maven, `mvn compile/test`
- `pyproject.toml` / `requirements.txt` → Python, `pip install/pytest`
- `go.mod` → Go, `go build/test`
- Fallback: generic instructions

Slash command in `commands.rs`:
```
/init        — generate .atomcode.md
/init --force — overwrite existing
```

### Files
- Create: `crates/atomcode-core/src/init.rs`
- Modify: `crates/atomcode-core/src/lib.rs` (add pub mod init)
- Modify: `crates/atomcode-tuix/src/event_loop/commands.rs` (/init command)
- Modify: `crates/atomcode-tuix/src/commands.rs` (register in help)

## Feature 2: /compact

### Scope
- Manual trigger for conversation compression
- Reuse existing compression infrastructure in conversation/mod.rs
- Report compression results to user

### Implementation

New `AgentCommand::CompactConversation` variant:
- AgentLoop handler calls `self.conversation.apply_compression()`
- Emits `AgentEvent::CompactionComplete { before, after }` with message counts
- TUI displays: "Compacted: 45 messages → 12 messages"

### Files
- Modify: `crates/atomcode-core/src/agent/mod.rs` (AgentCommand + handler)
- Modify: `crates/atomcode-tuix/src/event_loop/commands.rs` (/compact)
- Modify: `crates/atomcode-tuix/src/event_loop/mod.rs` (handle CompactionComplete event)
- Modify: `crates/atomcode-tuix/src/commands.rs` (register)

## Feature 3: /background

### Scope
- User-triggered via `/background "task description"`
- Independent agent with own Conversation + TurnRunner
- Shares working_dir and ToolRegistry with main agent
- Results displayed in chat area on completion
- Max 1 concurrent background task

### Architecture

```
/background "fix all clippy warnings"
  → AgentCommand::BackgroundTask(String)
  → AgentLoop spawns tokio::spawn:
      1. Create fresh Conversation
      2. Create TurnRunner (shared provider, tools, context)
      3. Permission: AcceptEdits (allow edits, deny bash/destructive)
      4. Run up to 10 turns
      5. Collect final assistant text + files edited
      6. Send AgentEvent::BackgroundComplete { summary, files_edited }
  → TUI renders result notification in chat
```

### AgentCommand / AgentEvent additions

```rust
// In AgentCommand:
BackgroundTask(String),       // task description

// In AgentEvent:
BackgroundStarted(String),    // task description echo
BackgroundComplete {
    summary: String,          // final assistant text (truncated to 500 chars)
    files_edited: Vec<String>, // list of files modified
    turns: usize,
    success: bool,
},
```

### Background agent constraints
- **Permission**: `AutoPermissionMode::AcceptEdits` — can edit files, denied bash/git
- **Max turns**: 10 (prevent runaway)
- **Shared state**: working_dir (Arc<RwLock>), ToolRegistry (Arc), provider (Arc)
- **Independent**: own Conversation, own TurnRunner, own file_history
- **Concurrency**: reject if a background task is already running

### Error handling
| Scenario | Behavior |
|----------|----------|
| Already running | "A background task is already running. Wait for it to complete." |
| Task fails | BackgroundComplete with success=false, summary=error message |
| Provider error | Same as task failure |

### Files
- Create: `crates/atomcode-core/src/agent/background.rs`
- Modify: `crates/atomcode-core/src/agent/mod.rs` (command/event variants + handler)
- Modify: `crates/atomcode-tuix/src/event_loop/commands.rs` (/background)
- Modify: `crates/atomcode-tuix/src/event_loop/mod.rs` (render BackgroundComplete)
- Modify: `crates/atomcode-tuix/src/commands.rs` (register)

## Testing

- `/init`: unit test for generate_project_instructions with temp dirs containing various project files
- `/compact`: unit test for AgentCommand dispatch (existing compression logic already tested)
- `/background`: unit test for BackgroundTask command parsing; integration tested manually
