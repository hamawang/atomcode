# Vision (Multimodal) + Git Worktree

Date: 2026-04-21

## Overview

Two independent features:
1. **Vision/Multimodal**: send images to LLM via file attachment, enabling screenshot analysis and UI bug diagnosis
2. **Git Worktree**: create isolated git worktrees via `/worktree` slash command for branch-level task isolation

---

## Feature 1: Vision/Multimodal Support

### Scope

- **In scope**: File attachment images (png/jpg/jpeg/gif/webp), base64 encoding, Claude/OpenAI/Ollama provider support
- **Out of scope**: Clipboard paste, URL images, video, PDF rendering

### Data Model

New variant in `MessageContent` (conversation/message.rs):

```rust
UserWithImages {
    text: String,
    images: Vec<ImageContent>,
}
```

```rust
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ImageContent {
    pub media_type: String,  // "image/png", "image/jpeg", etc.
    pub data: String,         // base64 encoded
}
```

### Provider Serialization

**Claude** (claude.rs):
```json
{
  "role": "user",
  "content": [
    {"type": "text", "text": "What's in this screenshot?"},
    {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "..."}}
  ]
}
```

**OpenAI** (openai.rs):
```json
{
  "role": "user",
  "content": [
    {"type": "text", "text": "What's in this screenshot?"},
    {"type": "image_url", "image_url": {"url": "data:image/png;base64,..."}}
  ]
}
```

**Ollama** (ollama.rs):
```json
{
  "role": "user",
  "content": "What's in this screenshot?",
  "images": ["<base64 data>"]
}
```

### File Processing

In `file_attach.rs`, change image handling from text description to base64:

- Read file as raw bytes
- Base64 encode via `base64::engine::general_purpose::STANDARD.encode()`
- Determine media_type from extension (png→image/png, jpg/jpeg→image/jpeg, gif→image/gif, webp→image/webp)
- Return structured ImageContent instead of text placeholder

### Size Limit

- Maximum image file size: 20MB
- Files exceeding limit: return error message, do not attempt encoding

### Integration Points

**Files to modify:**
- `crates/atomcode-core/src/conversation/message.rs` — add `UserWithImages` + `ImageContent`
- `crates/atomcode-core/src/provider/claude.rs` — serialize UserWithImages as content blocks
- `crates/atomcode-core/src/provider/openai.rs` — serialize UserWithImages as content array
- `crates/atomcode-core/src/provider/ollama.rs` — serialize UserWithImages with `images` field
- `crates/atomcode-tui/src/file_attach.rs` — base64 encode images
- `crates/atomcode-tui/src/app.rs` — construct UserWithImages when image attachments present
- `crates/atomcode-core/src/conversation/mod.rs` — handle UserWithImages in compression/token counting

**New dependency:**
- `base64` crate (in atomcode-core Cargo.toml, or atomcode-tui)

### Testing

- Unit: ImageContent serialization for each provider format
- Unit: base64 encoding of small test image
- Unit: size limit rejection
- Unit: media_type detection from extension

---

## Feature 2: Git Worktree Isolation

### Scope

- **In scope**: `/worktree <branch>`, `/worktree leave`, `/worktree list` slash commands
- **Out of scope**: LLM-triggered worktree creation, parallel worktrees, worktree-aware agent

### Commands

| Command | Action |
|---------|--------|
| `/worktree <branch>` | Create worktree at `.atomcode/worktrees/<branch>`, checkout new branch from HEAD, switch working_dir |
| `/worktree leave` | Switch back to original directory, remove worktree |
| `/worktree list` | Show active worktrees (`git worktree list`) |

### Implementation

**Create worktree:**
1. Run `git worktree add .atomcode/worktrees/<branch> -b <branch>` in current working_dir
2. Save current working_dir as `worktree_origin`
3. Use existing `AgentCommand::ChangeDir` to switch to worktree path
4. Display status message: "Entered worktree: .atomcode/worktrees/<branch>"

**Leave worktree:**
1. Check `worktree_origin` is set
2. Switch back to original dir via `AgentCommand::ChangeDir`
3. Run `git worktree remove .atomcode/worktrees/<branch>`
4. Clear `worktree_origin`

**List:**
1. Run `git worktree list` in current dir
2. Display output

### State

Add to TUI app state (not AgentLoop — worktree is a UI-level concern):

```rust
/// Original working directory before entering a worktree. None = not in worktree.
worktree_origin: Option<PathBuf>,
/// Branch name of current worktree (for leave/cleanup).
worktree_branch: Option<String>,
```

### Cleanup on Exit

When the TUI exits while in a worktree, automatically run cleanup:
1. `git worktree remove <path>` (best-effort, don't block exit on failure)

### Error Handling

| Scenario | Behavior |
|----------|----------|
| Not a git repo | Error: "Not a git repository" |
| Branch already exists | Error: "Branch '<name>' already exists" |
| Dirty working tree | Proceed (worktree add works with dirty state) |
| `/worktree leave` when not in worktree | Error: "Not in a worktree" |
| Worktree remove fails (uncommitted changes) | Warn but proceed with dir switch |

### Integration Points

**Files to modify:**
- `crates/atomcode-tui/src/app.rs` — add `/worktree` command handling + state fields
- `crates/atomcode-tuix/src/event_loop/commands.rs` — add `/worktree` command for tuix TUI

**Zero changes to:**
- AgentLoop, TurnRunner, ToolContext (reuse existing ChangeDir mechanism)

### Testing

- Unit: worktree path construction
- Integration: create/list/leave cycle in a temp git repo
