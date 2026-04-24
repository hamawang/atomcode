# AtomCode Community Contributions - Batch 1

Date: 2026-04-20

## Overview

Three high-value contributions for AtomCode, prioritized by impact and feasibility:

1. **Daemon API Tests** — fill the 0-test gap in `atomcode-daemon`
2. **CONTRIBUTING.md + CHANGELOG.md** — lower the barrier for new contributors
3. **Git Tool** — add a built-in `git` tool to the agent's toolset

## 1. Daemon API Tests

### Problem
`atomcode-daemon` has 1882 lines of code, 14 HTTP endpoints, and zero tests. This is the most obvious gap in the project.

### Design

Add integration tests using `axum::test` utilities. Tests will exercise the HTTP layer with a real Router but without requiring a running LLM provider.

**File:** `crates/atomcode-daemon/src/main.rs` (add `#[cfg(test)] mod tests` at the bottom)

**Test coverage plan:**

| Endpoint | Method | Test Cases |
|----------|--------|------------|
| `/health` | GET | Returns 200 OK |
| `/sessions` | GET | Returns empty list when no sessions exist |
| `/sessions` | POST | Creates a session and returns its ID |
| `/sessions/search` | GET | Search by keyword returns matching sessions |
| `/project` | GET | Returns current project state with working_dir |
| `/cd` | POST | Changes directory successfully; fails on invalid path |
| `/projects` | GET | Lists historical projects |
| `/models` | GET | Returns model list from config |

**Approach:**
- Build a test `AppState` with a temporary directory for session storage
- Use `axum::Router` + `tower::ServiceExt` + `http::Request` for in-process HTTP testing
- No real LLM calls — tests focus on routing, serialization, and session storage logic
- Skip `/chat` and `/chat/stop` (require LLM provider) — test only stateless/storage endpoints

**Dependencies to add (dev-only):**
- `tower` with `util` feature (for `ServiceExt::oneshot`)
- `http-body-util` (for response body extraction)

### Not in scope
- Authentication middleware (separate future contribution)
- SSE streaming tests for `/chat` endpoint (requires mocking LLM provider)

---

## 2. CONTRIBUTING.md + CHANGELOG.md

### Problem
Contribution guide is buried inside README.md. No CHANGELOG exists despite 942+ commits and version 4.18.1. New contributors lack clear onboarding.

### CONTRIBUTING.md Design

Extract and expand the README's contributing section into a standalone file:

1. **Quick Start for Contributors** — fork, clone, branch, build, test, PR
2. **Development Environment** — Rust version, recommended tools, cargo commands
3. **Architecture Overview** — 4-crate workspace, what each crate does, key abstractions (Tool trait, LlmProvider trait, AgentLoop)
4. **How to Add a New Tool** — step-by-step with code template
5. **How to Add a New Provider** — step-by-step with code template
6. **Code Style & Conventions** — cargo fmt, clippy, naming, error handling
7. **PR Process** — branch naming, commit format, what reviewers look for

### CHANGELOG.md Design

Create a changelog following [Keep a Changelog](https://keepachangelog.com/) format. Cover key milestones from git history:

- v4.18.x (current) — retained mode TUI rewrite, daemon session unification
- v4.17.x — code graph tools, blast_radius
- Earlier — initial agent loop, tool system, multi-provider support

Only document the most recent versions with notable changes; older history is in git.

---

## 3. Git Tool

### Problem
Currently, git operations require the agent to use `BashTool` with raw `git` commands. A dedicated `git` tool provides:
- Structured output (parsed, not raw terminal text)
- Safety controls (destructive ops like `push --force` require approval)
- Better token efficiency (no shell overhead, clean output)

### Design

**File:** `crates/atomcode-core/src/tool/git.rs`

**Struct:** `GitTool`

**Supported subcommands:**

| Subcommand | Approval | Description |
|------------|----------|-------------|
| `status` | AutoApprove | Show working tree status |
| `diff` | AutoApprove | Show changes (staged, unstaged, or between refs) |
| `log` | AutoApprove | Show commit history (default last 10) |
| `branch` | AutoApprove (list) / RequireApproval (create/delete) | List, create, or delete branches |
| `add` | AutoApprove | Stage files |
| `commit` | RequireApproval | Create a commit with a message |
| `checkout` | RequireApproval | Switch branches or restore files |
| `push` | RequireApproval | Push to remote |

**Parameter schema:**
```json
{
  "type": "object",
  "properties": {
    "subcommand": {
      "type": "string",
      "enum": ["status", "diff", "log", "branch", "add", "commit", "checkout", "push"],
      "description": "Git subcommand to execute"
    },
    "args": {
      "type": "array",
      "items": { "type": "string" },
      "description": "Additional arguments for the subcommand"
    }
  },
  "required": ["subcommand"]
}
```

**Safety rules (in `approval()`):**
- `status`, `diff`, `log`: always `AutoApprove` (read-only)
- `branch` (list): `AutoApprove`; `branch -d/-D`: `RequireApproval`
- `add`: `AutoApprove`
- `commit`, `checkout`, `push`: always `RequireApproval`
- `push --force`: `RequireApproval` with explicit warning message

**Implementation:** Uses `std::process::Command` to run git, same pattern as `BashTool` but with structured argument validation and safety checks.

**Registration:** Add `GitTool` to the registration block in `crates/atomcode-cli/src/main.rs` alongside existing tools.

---

## Implementation Order

1. Daemon tests (independent, no code changes to existing files)
2. CONTRIBUTING.md + CHANGELOG.md (documentation only)
3. Git tool (new file + registration in main.rs)

All three are independent and can be developed in parallel.
