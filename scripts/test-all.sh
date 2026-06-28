#!/bin/bash
# AtomCode 全量测试 — workspace 级别，每次改动前必须通过
# 用法: ./scripts/test-all.sh [--no-clippy]
# 输出: 测试报告到 stdout + test-report.md
#
# SSOT contract: this script is the canonical "full test" gate. It MUST cover
# every workspace member (crates/*), not just atomcode-core. CI (.github/workflows/ci.yml)
# invokes this script on every PR/push, so the local gate and the remote gate are
# the SAME artifact — no drift between "what I ran locally" and "what CI ran".
#
# Fixes #120, #79: previously `cargo test -p atomcode-core` only, mislabeled as
# "全量测试". Now runs `cargo test --workspace --all-targets` + clippy + fmt check.

set -uo pipefail
trap 'jobs -p | xargs kill 2>/dev/null' EXIT INT TERM

REPORT="test-report.md"
RUN_CLIPPY=1
if [[ "${1:-}" == "--no-clippy" ]]; then RUN_CLIPPY=0; fi

echo "# AtomCode Test Report" > "$REPORT"
echo "**Date:** $(date '+%Y-%m-%d %H:%M:%S')" >> "$REPORT"
echo "**Build:** $(git rev-parse --short HEAD 2>/dev/null || echo unknown)" >> "$REPORT"
echo "**Branch:** $(git branch --show-current 2>/dev/null || echo unknown)" >> "$REPORT"
echo "**Scope:** workspace --all-targets" >> "$REPORT"
echo "" >> "$REPORT"

FAIL=0
PASSED=0
FAILED=0
WARNINGS=0

section() {
    echo "" >> "$REPORT"
    echo "## $1" >> "$REPORT"
    echo ""
    echo "=== $1 ==="
}

# ─── Stage 1: fmt check (fast, fail early on style) ───
section "cargo fmt --check"
fmt_out=$(cargo fmt --all -- --check 2>&1) || fmt_rc=$?
fmt_rc=${fmt_rc:-0}
if [[ "$fmt_rc" -ne 0 ]]; then
    echo "FAIL: cargo fmt --check" >&2
    echo '```' >> "$REPORT"
    echo "$fmt_out" | head -50 >> "$REPORT"
    echo '```' >> "$REPORT"
    FAIL=1
else
    echo "ok (no formatting drift)" >> "$REPORT"
fi

# ─── Stage 2: clippy --workspace --all-targets (lint gate) ───
if [[ "$RUN_CLIPPY" -eq 1 ]]; then
    section "cargo clippy --workspace --all-targets"
    clippy_out=$(cargo clippy --workspace --all-targets -- -D warnings 2>&1) || clippy_rc=$?
    clippy_rc=${clippy_rc:-0}
    clippy_warn=$(echo "$clippy_out" | grep -cE "^warning(:|\[)" || true)
    WARNINGS=$((WARNINGS + clippy_warn))
    if [[ "$clippy_rc" -ne 0 ]]; then
        echo "FAIL: cargo clippy --workspace --all-targets" >&2
        echo '```' >> "$REPORT"
        echo "$clippy_out" | grep -E "^(error|warning)" | head -40 >> "$REPORT"
        echo '```' >> "$REPORT"
        FAIL=1
    else
        echo "ok (0 clippy errors, $clippy_warn warnings)" >> "$REPORT"
    fi
fi

# ─── Stage 3: workspace test --all-targets (the real full test) ───
section "cargo test --workspace --all-targets"
echo "Compiling & running all workspace tests..."
# Use --workspace --all-targets so EVERY crate (core, cli, tui, tuix, daemon,
# capabilities, telemetry, bridge, kernel, coding, clix, contrib) is covered —
# not just atomcode-core. This is the SSOT contract: "test-all" means ALL.
test_out=$(cargo test --workspace --all-targets 2>&1) || test_rc=$?
test_rc=${test_rc:-0}

# Extract compile warnings
test_warn=$(echo "$test_out" | grep -cE "^warning(:|\[)" || true)
WARNINGS=$((WARNINGS + test_warn))
echo "done ($test_warn compile warnings)"

# Parse per-suite "test result:" lines
while IFS= read -r line; do
    if [[ "$line" =~ "test result:" ]]; then
        p=$(echo "$line" | grep -oE '[0-9]+ passed' | grep -oE '[0-9]+' || echo 0)
        f=$(echo "$line" | grep -oE '[0-9]+ failed' | grep -oE '[0-9]+' || echo 0)
        PASSED=$((PASSED + p))
        FAILED=$((FAILED + f))
    fi
done <<< "$test_out"

# Fallback: count "... ok" / "FAILED" lines
if [[ "$PASSED" -eq 0 ]] && [[ "$FAILED" -eq 0 ]]; then
    PASSED=$(echo "$test_out" | grep -c "... ok" || true)
    FAILED=$(echo "$test_out" | grep -c "FAILED" || true)
fi

if [[ "$test_rc" -ne 0 ]] || [[ "$FAILED" -gt 0 ]]; then
    echo '```' >> "$REPORT"
    echo "$test_out" | grep -E "FAILED|panicked|assertion|error\[" | head -30 >> "$REPORT"
    echo '```' >> "$REPORT"
    FAIL=1
fi

# ─── Stage 4: doctest (often missed) ───
section "cargo test --workspace --doc"
doc_out=$(cargo test --workspace --doc 2>&1) || doc_rc=$?
doc_rc=${doc_rc:-0}
if [[ "$doc_rc" -ne 0 ]]; then
    echo '```' >> "$REPORT"
    echo "$doc_out" | grep -E "error|FAILED" | head -20 >> "$REPORT"
    echo '```' >> "$REPORT"
    FAIL=1
else
    echo "ok (doctests pass)" >> "$REPORT"
fi

# ─── Summary ───
echo "" >> "$REPORT"
echo "---" >> "$REPORT"
echo "## Summary" >> "$REPORT"
echo "- **Passed:** $PASSED" >> "$REPORT"
echo "- **Failed:** $FAILED" >> "$REPORT"
echo "- **Warnings:** $WARNINGS" >> "$REPORT"
echo "- **fmt:** $([[ $fmt_rc -eq 0 ]] && echo pass || echo FAIL)" >> "$REPORT"
echo "- **clippy:** $([[ $clippy_rc -eq 0 ]] && echo pass || echo FAIL)" >> "$REPORT"
echo "- **test:** $([[ $test_rc -eq 0 ]] && echo pass || echo FAIL)" >> "$REPORT"
echo "- **doc:** $([[ $doc_rc -eq 0 ]] && echo pass || echo FAIL)" >> "$REPORT"

echo ""
echo "=== Summary ==="
echo "  Passed: $PASSED"
echo "  Failed: $FAILED"
echo "  Warnings: $WARNINGS"
echo "  Report: $REPORT"

if [[ "$FAIL" -ne 0 ]] || [[ "$FAILED" -gt 0 ]]; then
    echo "- **Status: FAILED**" >> "$REPORT"
    echo ""
    echo "TESTS FAILED" >&2
    exit 1
else
    echo "- **Status: ALL PASSED**" >> "$REPORT"
    echo ""
    echo "ALL TESTS PASSED"
    exit 0
fi
