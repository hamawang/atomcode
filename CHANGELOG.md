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
