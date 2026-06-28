#!/bin/bash
# AtomCode 轻量校验 — 提 PR 前的快速 gate (fmt + clippy + build, 不跑测试)
# 用法: ./scripts/check.sh
# 设计: 比 test-all.sh 快 (~30s vs ~5min), 让贡献者提 PR 前能快速catch格式/lint/编译错误.
# test-all.sh 是完整 gate, check.sh 是快速预检 — 两者共同构成 SSOT 校验入口.

set -uo pipefail

echo "=== AtomCode Pre-PR Check (fast gate) ==="
FAIL=0

echo -n "cargo fmt --check ... "
if cargo fmt --all -- --check >/dev/null 2>&1; then
    echo "pass"
else
    echo "FAIL (run `cargo fmt --all` to fix)"
    FAIL=1
fi

echo -n "cargo clippy --workspace --all-targets ... "
if cargo clippy --workspace --all-targets -- -D warnings >/dev/null 2>&1; then
    echo "pass"
else
    echo "FAIL (run `cargo clippy --workspace --all-targets --fix`)"
    FAIL=1
fi

echo -n "cargo build --workspace ... "
if cargo build --workspace >/dev/null 2>&1; then
    echo "pass"
else
    echo "FAIL (compile error)"
    FAIL=1
fi

echo ""
if [[ "$FAIL" -ne 0 ]]; then
    echo "CHECK FAILED — fix above before opening PR"
    exit 1
else
    echo "CHECK PASSED — ready for PR (run ./scripts/test-all.sh for full gate)"
    exit 0
fi
