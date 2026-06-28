# AtomCode CI & Test SSOT

> **Single Source of Truth** for the project's quality gates. Local and remote
> gates run the **same artifacts** — no drift between "what I ran locally" and
> "what CI ran on my PR".

## Gate hierarchy

| Gate | Artifact | When | Duration | Coverage |
|------|----------|------|----------|----------|
| **Fast** | `scripts/check.sh` | Before opening PR (manual) | ~30s | fmt + clippy + build (no tests) |
| **Full** | `scripts/test-all.sh` | Before merge (manual + CI) | ~5min | fmt + clippy + `cargo test --workspace --all-targets` + doctest |
| **CI** | `.github/workflows/ci.yml` | Every PR/push to `main`/`release/**` | ~8min | fmt + clippy + full test + cross-platform build matrix |
| **Release** | `.github/workflows/build.yml` | Tag `v*` push | ~15min | Release binaries (macOS arm64/x64, Linux, Windows) |

## How to use

### Before opening a PR

```bash
# Fast pre-check (~30s) — catches fmt/lint/compile errors early
./scripts/check.sh

# Full gate (~5min) — the canonical merge gate, identical to CI
./scripts/test-all.sh
```

If `check.sh` passes but `test-all.sh` fails, you have a test-only regression.
If `check.sh` fails, fix fmt/clippy/compile before wasting CI minutes.

### What CI runs on your PR

`.github/workflows/ci.yml` triggers on every PR and push to `main`/`release/**`:

1. **`cargo fmt`** — formatting drift check
2. **`cargo clippy --workspace --all-targets -D warnings`** — lint gate
3. **`./scripts/test-all.sh --no-clippy`** — the full test gate (clippy runs in its own job)
4. **Cross-platform build matrix** — Linux x86_64, macOS arm64, Windows x86_64

All jobs must pass for the PR to be mergeable.

## SSOT contract

`scripts/test-all.sh` is the canonical "full test" definition. CI invokes it
directly (not a re-implementation), so:

- **Local gate == CI gate** — running `./scripts/test-all.sh` locally runs exactly
  what CI runs on your PR.
- **No coverage drift** — if you add a crate to `crates/*`, both local and CI
  pick it up automatically via `--workspace`.
- **Report artifact** — `test-all.sh` writes `test-report.md`; CI uploads it as
  a build artifact for post-failure diagnosis.

## What the full gate covers

`cargo test --workspace --all-targets` covers:

- All workspace members (`crates/*`): core, cli, tui, tuix, daemon, capabilities,
  telemetry, bridge, kernel, coding, clix, contrib
- All target kinds: lib, bins, examples, tests, benches
- Doctests (separate `--doc` stage)

Previously (`#79`, `#120`) the script ran `cargo test -p atomcode-core` only,
mislabeled as "全量测试". The current gate is workspace-complete.

## Release pipeline (unchanged)

`.github/workflows/build.yml` remains the release pipeline, triggered by `v*` tags.
It produces signed release binaries and is **not** a PR gate. The new `ci.yml`
fills the PR/push gap that previously existed.

## Troubleshooting

- **fmt fails locally but passes CI**: run `cargo fmt --all` to fix, then commit.
- **clippy fails with `-D warnings`**: run `cargo clippy --workspace --all-targets --fix`.
- **test-all.sh slow on first run**: subsequent runs use `rust-cache` (CI) or
  incremental compilation (local) and are ~3x faster.
- **Cross-platform build fails on Windows**: check `cmd.exe`/CRLF/path assumptions
  (see `.atomcode/memory/constraints.md`).
