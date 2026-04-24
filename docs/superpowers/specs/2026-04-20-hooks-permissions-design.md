# Hooks System + Permission Persistence

Date: 2026-04-20

## Overview

Add a unified settings infrastructure (`settings.json`) supporting two features:
1. **Hooks**: shell commands triggered before/after tool execution (PreToolUse / PostToolUse)
2. **Permission Persistence**: cross-session tool permissions saved to file

Both features share the settings file and integrate into the existing permission/tool-dispatch pipeline with minimal changes to core modules.

## Scope

- **In scope**: Settings infrastructure, PreToolUse/PostToolUse hooks, permission allow/deny persistence, `/settings` command, `--no-hooks` flag, project-level trust prompt
- **Out of scope**: PrePrompt/PostResponse/SessionStart hooks, GUI settings editor, permission inheritance chains

## Settings File

### Locations

| Level | Path | Purpose |
|-------|------|---------|
| Global | `~/.atomcode/settings.json` | Personal preferences, permanent permissions |
| Project | `<project>/.atomcode/settings.json` | Project-specific hooks and rules |

### Merge Strategy

Project-level settings override global settings:
- `permissions.allow`: union of both lists
- `permissions.deny`: union of both lists
- `hooks`: union of both lists (project hooks run after global hooks for same event)
- `deny` always takes precedence over `allow`

### Format

```json
{
  "permissions": {
    "allow": ["bash(npm)", "bash(cargo)", "git", "read_file"],
    "deny": ["bash(rm)"]
  },
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "edit_file",
        "command": "cargo fmt --check",
        "timeout": 30
      }
    ],
    "PostToolUse": [
      {
        "matcher": "edit_file",
        "command": "cargo clippy --quiet 2>&1 | head -10",
        "timeout": 30
      }
    ]
  }
}
```

## Permission Persistence

### Pattern Matching

Permission patterns use prefix matching on tool name + arguments:
- `"read_file"` — matches all read_file calls
- `"bash(npm)"` — matches bash calls where the command starts with "npm"
- `"bash(cargo test)"` — matches bash calls starting with "cargo test"
- `"git"` — matches all git tool calls
- `"mcp__github__*"` — matches all tools from the github MCP server

Matching logic: for patterns with parentheses like `tool(prefix)`, extract tool name and prefix. Check if `call.name == tool_name` and `call.arguments` contains a command/input field starting with `prefix`.

### Evaluation Order

```
1. deny list (settings.json)     → Deny
2. allow list (settings.json)    → Allow
3. session grants (PermissionStore) → Allow
4. tool.approval()               → AutoApprove or RequireApproval
5. Interactive prompt            → user decides
```

### Interactive Prompt Enhancement

Current prompt: `[Y] Yes  [N] No  [A] Always (session)`

New prompt: `[Y] Yes  [N] No  [A] Always (session)  [P] Always (permanent)  [D] Deny always`

- `[P]` writes the tool pattern to global `~/.atomcode/settings.json` `permissions.allow`
- `[D]` writes to global `permissions.deny`
- Both take effect immediately and persist across sessions

## Hooks

### Hook Definition

```rust
pub struct HookDef {
    /// Tool name to match. "*" matches all tools.
    pub matcher: String,
    /// Shell command to execute. Receives context via environment variables.
    pub command: String,
    /// Timeout in seconds. Default: 30.
    pub timeout: Option<u64>,
}
```

### Environment Variables

Hooks receive context through environment variables:

| Variable | Available In | Description |
|----------|-------------|-------------|
| `TOOL_NAME` | Pre + Post | Tool name (e.g., "bash", "edit_file") |
| `TOOL_ARGS` | Pre + Post | Tool arguments as JSON string |
| `TOOL_RESULT` | Post only | Tool output (truncated to 10KB) |
| `TOOL_SUCCESS` | Post only | "true" or "false" |
| `WORKING_DIR` | Pre + Post | Current working directory |

### Execution Semantics

**PreToolUse:**
- Runs before tool execution
- Exit code 0: proceed with tool execution
- Exit code non-0: **block** tool execution, return stderr as rejection reason to agent
- Timeout (default 30s): treat as pass (do not block)
- Multiple matching hooks run sequentially; first failure blocks

**PostToolUse:**
- Runs after tool execution completes
- Exit code non-0: print warning to stderr, do not affect result
- Timeout: kill and warn, do not affect result
- Multiple matching hooks run sequentially

### Hook Matcher

- `"bash"` — matches tool named "bash"
- `"edit_file"` — matches tool named "edit_file"
- `"*"` — matches all tools
- `"mcp__*"` — matches all MCP tools (prefix match with wildcard)

## Project-Level Trust

When AtomCode detects a project-level `.atomcode/settings.json` containing hooks for the first time, it displays a trust prompt:

```
[atomcode] Project settings detected at .atomcode/settings.json
           Contains 2 hooks (PreToolUse: 1, PostToolUse: 1)
           Trust this project's hooks? [Y]es / [N]o / [V]iew
```

- `[Y]`: mark project as trusted, hooks take effect
- `[N]`: skip project hooks for this session
- `[V]`: display hook commands, then ask again

Trust decisions are stored in global settings under `"trusted_projects"` (list of absolute paths).

## Module Structure

```
atomcode-core/src/settings/
  mod.rs          # Settings struct, load/merge from global+project, serialize/save
  permissions.rs  # Pattern matching, permission evaluation, write-back for [P]/[D]
  hooks.rs        # HookRunner: execute Pre/Post hooks with env vars and timeout
```

## Integration Points

### Files to create:
- `crates/atomcode-core/src/settings/mod.rs`
- `crates/atomcode-core/src/settings/permissions.rs`
- `crates/atomcode-core/src/settings/hooks.rs`

### Files to modify:
- `crates/atomcode-core/src/lib.rs` — add `pub mod settings;`
- `crates/atomcode-core/src/turn/runner.rs` — inject HookRunner, call pre/post hooks around tool execution
- `crates/atomcode-core/src/turn/permission.rs` — add settings-based permission check before session store check
- `crates/atomcode-cli/src/main.rs` — load settings, pass to TurnRunner, add `--no-hooks` flag
- `crates/atomcode-tui/src/app.rs` (or tuix equivalent) — add `[P]`/`[D]` options to approval prompt, add `/settings` command

### Zero changes to:
- `agent/mod.rs` (AgentLoop)
- `tool/mod.rs` (Tool trait)
- `config/mod.rs` (Config struct)

## CLI Flag

```
atomcode --no-hooks    # Disable all hooks for this session
```

Environment variable alternative: `ATOMCODE_NO_HOOKS=1`

## Error Handling

| Scenario | Behavior |
|----------|----------|
| settings.json malformed | Print warning, use empty settings, continue |
| settings.json not found | Normal, use empty settings |
| Hook command not found | PreToolUse: pass (don't block). PostToolUse: warn |
| Hook timeout | PreToolUse: pass (don't block). PostToolUse: warn and kill |
| Hook stderr output | PreToolUse blocked: show stderr as reason. PostToolUse: print to stderr with `[hook]` prefix |
| Permission write failure | Warn, continue (permission still applies in-memory for session) |

## Testing

### Unit tests:
- Settings JSON parsing and merge logic
- Permission pattern matching (tool name, bash prefix, wildcard)
- Permission evaluation order (deny > allow > session > default)
- Hook matcher logic

### Integration tests:
- Hook execution with mock commands (`echo`, `exit 1`)
- PreToolUse blocking behavior
- PostToolUse warning behavior
- Permission persistence round-trip (write then load)

## `/settings` Command

Displays current effective settings:

```
Permissions:
  allow: bash(npm), bash(cargo), git, read_file
  deny:  bash(rm)
  session grants: bash, edit_file

Hooks:
  PreToolUse:
    edit_file → cargo fmt --check (30s timeout)
  PostToolUse:
    edit_file → cargo clippy --quiet (30s timeout)

Source: ~/.atomcode/settings.json + .atomcode/settings.json
```
