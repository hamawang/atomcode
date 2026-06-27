# Contributing to AtomCode

Thanks for your interest in contributing to AtomCode! This document explains how to get started.

## Table of Contents

- [Code of Conduct](#code-of-conduct)
- [Ways to Contribute](#ways-to-contribute)
- [Getting Started](#getting-started)
- [Development Setup](#development-setup)
- [Project Structure](#project-structure)
- [Making Changes](#making-changes)
- [Coding Guidelines](#coding-guidelines)
- [Testing](#testing)
- [Submitting a Pull Request](#submitting-a-pull-request)
- [Issue Guidelines](#issue-guidelines)
- [Community](#community)

## Code of Conduct

Please be respectful and constructive in all interactions. We are committed to providing a welcoming and inclusive experience for everyone.

## Ways to Contribute

- **Bug reports** -- Found a bug? Open an issue with steps to reproduce.
- **Feature requests** -- Have an idea? Open an issue describing the use case.
- **Code contributions** -- Fix a bug, implement a feature, or improve performance.
- **Documentation** -- Improve docs, fix typos, add examples.
- **Reviews** -- Review open pull requests and provide constructive feedback.

## Getting Started

1. **Fork** the repository on [AtomGit](https://atomgit.com/atomgit_atomcode/atomcode).
2. **Clone** your fork locally:

```bash
git clone https://atomgit.com/<your-username>/atomcode.git
cd atomcode
```

3. **Add the upstream remote**:

```bash
git remote add upstream https://atomgit.com/atomgit_atomcode/atomcode.git
```

4. **Create a branch** for your change:

```bash
git checkout -b feat/your-feature
# or
git checkout -b fix/your-bugfix
```

## Development Setup

### Prerequisites

- **Rust 1.88+** -- install via [rustup](https://rustup.rs/)
- **Git**
- A supported LLM provider API key (for runtime testing)

### Build

```bash
# Debug build (fast compilation)
cargo build

# Release build (optimized)
cargo build --release
```

### Run

```bash
# Run the TUI
cargo run -p atomcode-cli

# With arguments
cargo run -p atomcode-cli -- -C /path/to/project
cargo run -p atomcode-cli -- --model gpt-4o

# Headless mode
cargo run -p atomcode-cli -- -p "summarize this repo"

# Daemon (HTTP API)
cargo run -p atomcode-daemon
```

## Project Structure

```
atomcode/
  crates/
    atomcode-core/         # Agent engine -- tools, context, LLM communication
    atomcode-tuix/         # Terminal UI -- retained-mode rendering, input, modals
    atomcode-cli/          # CLI entry point -- argument parsing, OAuth login
    atomcode-daemon/       # Background service -- HTTP API server
    atomcode-kernel/       # L0 kernel -- low-level agent primitives
    atomcode-capabilities/ # L1 capabilities -- tool implementations
    atomcode-coding/       # L2 coding agent -- assembles capabilities
    atomcode-review/       # Code review rules
    atomcode-telemetry/    # Usage telemetry
    atomcode-bridge/       # Bridge between layers
    atomcode-clix/         # CLI extensions
  webui/                   # Web-based UI (React + TypeScript + Tailwind)
  docs/                    # Internal documentation and design docs
  examples/                # Example configurations (hooks, etc.)
  scripts/                 # Build, release, and setup scripts
```

## Making Changes

### Branch Naming

| Prefix | Purpose |
|--------|---------|
| eat/ | New feature |
| ix/ | Bug fix |
| efactor/ | Code refactoring (no behavior change) |
| docs/ | Documentation only |
| chore/ | Build, CI, tooling changes |

### Commit Messages

Follow [Conventional Commits](https://www.conventionalcommits.org/):

```
feat: add Python devserver detection
fix: handle empty file in read_symbol
docs: update architecture diagram
chore: bump ratatui to 0.29
```

Keep the subject line under 72 characters. Use the body for additional context when needed.

## Coding Guidelines

### Core Principles

- **Tech-stack neutrality** -- No language/framework-specific logic in the core engine. Detect via probes (package.json, Cargo.toml, pom.xml) and route through adapters.
- **Graceful failures** -- All tool failures must return the error as an observation to the LLM. Never panic.
- **User approval for destructive operations** -- Destructive operations (file writes, shell commands) must require user approval.
- **Keep the system prompt compact** -- Aim for ~1.5K tokens.

### Rust Style

- Run cargo fmt before committing.
- Run cargo clippy and fix all warnings.
- Use nyhow for error handling (no unwrap() in production code).
- Prefer #[serde(default)] for additive schema changes.
- All new kernel additions must be additive (no breaking variant/field changes).

### i18n (WebUI)

- All user-facing strings must go through the i18n.ts message catalog.
- Chinese (zh) is the primary language; English (en) is the secondary.
- Follow the project's [i18n style guide](docs/i18n-style.md) for punctuation and phrasing.
- Use full-width punctuation in Chinese context.
- Never mix half-width punctuation in Chinese strings.

### WebUI Style

- Use Tailwind CSS utility classes.
- Keep components small and focused.
- Test on both desktop and mobile viewports.

## Testing

```bash
# Run all tests
cargo test

# Run tests for a specific crate
cargo test -p atomcode-core

# Run a specific test
cargo test -p atomcode-core test_name

# Check compilation without building
cargo check

# Format code
cargo fmt

# Run linter
cargo clippy
```

### Test Guidelines

- New tools and providers must include conformance-style tests.
- Test both success and error paths.
- Use #[tokio::test] for async tests.
- Keep tests isolated -- no shared state between tests.

## Submitting a Pull Request

1. **Ensure your changes build and pass tests**:

```bash
cargo build && cargo test && cargo clippy
```

2. **Push your branch**:

```bash
git push origin feat/your-feature
```

3. **Open a Pull Request** against main on the upstream repository.
4. **Fill in the PR description** with:
   - What the change does
   - Why the change is needed
   - How it was tested
   - Any related issues (e.g., Closes #42)
5. **Wait for CI** to pass and for a maintainer to review.
6. **Address review feedback** -- push additional commits to your branch as needed.

### PR Tips

- Keep PRs focused -- one logical change per PR.
- Smaller PRs are easier to review and more likely to be merged quickly.
- Add screenshots or terminal output for UI changes.
- Link to related issues or discussions.

## Issue Guidelines

When opening an issue:

- **Bug reports**: Include steps to reproduce, expected behavior, actual behavior, and your environment (OS, Rust version, terminal).
- **Feature requests**: Describe the use case and the problem you are trying to solve.
- **Questions**: Check existing issues and docs first.

## Community

Join the WeChat community group to discuss ideas, ask questions, and connect with other contributors. See the QR code in the [README](README.md#community).

---

Thank you for contributing to AtomCode!
