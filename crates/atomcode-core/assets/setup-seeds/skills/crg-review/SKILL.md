---
name: crg-review
description: >
  Use code-review-graph (CRG) for context-aware code review.
  CRG builds a local code graph via Tree-sitter, then exposes MCP
  tools like get_minimal_context (~100 tokens vs full file read).
  Typical on a 3.8k-file project: 85k nodes, 700k edges, <10s build.
user_invocable: true
argument_hint: "[file or directory to review]"
allowed_tools: Read, Glob, Grep, Bash, MCP
---

# CRG Review — code-review-graph Powered Code Review

Read only the minimal context needed. Save 80%+ tokens on every review.

## How It Works

Instead of `read_file` on every related file (which can consume 5K–50K
tokens per file), CRG builds a local code graph and exposes:

| MCP Tool | Tokens | Use Case |
|----------|--------|----------|
| `get_minimal_context` | ~100 | Quick understanding of a symbol/module |
| `get_impact_radius` | ~200 | Find everything affected by a change |
| `get_review_context` | ~300–500 | Full review context for a PR diff |
| `search_nodes` | ~100 | AST-aware symbol search |

## Workflow

### Phase 1: Setup CRG

```bash
# Install (one-time, pin version for reproducibility)
uv tool install code-review-graph==2.3.6

# Build graph for current project (run once after clone)
code-review-graph build

# Start MCP server (agent: use bash/terminal, NOT background &)
# Background processes (&) may outlive the agent session.
# Run serve in a separate terminal or configure as a system service.
# The MCP config below (Phase 4) is the recommended approach.
code-review-graph serve
```

### Phase 2: Review with CRG

When asked to review code:

1. **If reviewing a diff / PR**: call `get_review_context` with the
   changed files. This returns only the relevant symbols and their
   immediate neighbors — not the entire file.

2. **If investigating a bug**: call `get_impact_radius` with the
   suspicious function name. This traces callers and callees up to the
   configured depth.

3. **If exploring a new module**: call `get_minimal_context` with the
   module path. This returns type signatures and key docstrings, not
   the full implementation.

4. **Only as last resort**: fall back to `read_file` when CRG's graph
   doesn't cover the language well (dynamic dispatch, eval, etc.).

### Phase 3: Report

```json
{
  "status": "approved|changes_requested",
  "files": 3,
  "tokens_saved": 12500,
  "issues": [
    {"file": "src/auth.rs", "line": 42, "severity": "medium", "summary": "Missing timeout on HTTP call"}
  ]
}
```

## When NOT to use CRG

- The project is < 50 files (plain `read_file` is faster)
- The language isn't supported by Tree-sitter (rare DSLs)
- Dynamic features (Python `eval`, metaprogramming) — CRG's static
  analysis misses these; fall back to grep + read_file

## CRG MCP Config

Add to `.mcp.json` or `~/.atomcode/mcp.json`:

```json
{
  "mcpServers": {
    "code-review-graph": {
      "command": "code-review-graph",
      "args": ["serve"],
      "cwd": "/path/to/your/project"
    }
  }
}
```

> **Note**: Replace `cwd` with the project root. CRG reads the graph
> file from the directory where `code-review-graph build` was run.

## Real-world Benchmark

| Metric | Without CRG | With CRG | Savings |
|--------|-------------|----------|---------|
| Context per file | 5K–50K tokens | ~100–500 tokens | 96–99% |
| Build time (3.8K files) | N/A | <10s incremental | N/A |
| PR review tokens | ~85K | ~4.2K | 95% |
| Bug investigation | Full file reads | Impact radius only | 80%+ |
