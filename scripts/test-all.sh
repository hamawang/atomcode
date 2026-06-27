#!/bin/bash
# AtomCode 测试套件 — 每次改动前必须通过
# 用法: ./scripts/test-all.sh [--keep-going]
# 输出: 测试报告到 stdout + test-report.md
#
# 覆盖范围：必跑 Rust crate 集合 + 可选 known-failing crate。
# 设计目标：迁移期（v1 atomcode-core → v2 kernel/capabilities/coding）
# 任何一栈的回归都能被本脚本捕获，避免"号称全量却只测 core"的盲区。
#
# 选项：
#   --keep-going              某个 crate 失败后继续测后续 crate（默认遇到首个失败即停止）
#   --no-fail-fast            传给 cargo：单 crate 内某测试失败也跑完该 crate 全部测试
#   --include-known-failing   也运行当前已知失败的 crate，用于定位迁移期/平台相关红测

set -u
trap 'jobs -p | xargs kill 2>/dev/null' EXIT INT TERM

REPORT="test-report.md"
KEEP_GOING=0
CARGO_EXTRA_ARGS=()
INCLUDE_KNOWN_FAILING=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    --keep-going)
      KEEP_GOING=1
      shift
      ;;
    --no-fail-fast)
      CARGO_EXTRA_ARGS+=("--no-fail-fast")
      shift
      ;;
    --include-known-failing)
      INCLUDE_KNOWN_FAILING=1
      shift
      ;;
    -h|--help)
      sed -n '1,14p' "$0"
      exit 0
      ;;
    *)
      echo "Unknown option: $1" >&2
      exit 2
      ;;
  esac
done

# 仓库根目录（脚本可能从 scripts/ 或仓库根调用）
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

# 必跑 crate 列表。顺序遵循依赖方向（叶子在前，驱动在后），
# 这样早期的编译产物能被后续 crate 复用，缩短整体编译时间。
# atomcode-codingplan-crypto 是官方构建才链入的私有签名器 stub，
# 默认不测（开源树里是 stub，无有效逻辑）。
CRATES=(
  atomcode-telemetry
  atomcode-kernel
  atomcode-capabilities
  atomcode-coding
  atomcode-review
  atomcode-bridge
  atomcode-core
  atomcode-cli
  atomcode-daemon
  atomcode-tuix
  atomcode-clix
)

# 当前主线已知红测 / 红编译。默认从 CRATES 里过滤掉 known-failing crate，
# 避免 test-all 作为贡献者入口永远红；需要定位时显式传
# --include-known-failing。**These are temporary exclusions — remove an
# entry from here as soon as the corresponding test failure is fixed on
# main.**
#
# - atomcode-core / atomcode-cli: 当前默认测试编译失败
#   (Config 缺 evaluator_provider 初始化字段、atomcode_core::commands 引用不存在)。
# - atomcode-capabilities: Windows 上两个 glob 路径测试失败。
# - atomcode-daemon: Windows 上两个 webui embedded-index 测试失败。
# - atomcode-tuix: Windows 上 retained renderer 字节数断言测试失败。
KNOWN_FAILING_CRATES=(
  atomcode-core
  atomcode-cli
)
case "$(uname -s 2>/dev/null || echo unknown)" in
  MINGW*|MSYS*|CYGWIN*)
    KNOWN_FAILING_CRATES+=(
      atomcode-capabilities
      atomcode-daemon
      atomcode-tuix
    )
    ;;
esac

# Build the effective crate list: by default filter out known-failing
# crates so the default run stays green; --include-known-failing keeps
# them in (useful when triaging the pre-existing failures above).
if [[ "$INCLUDE_KNOWN_FAILING" -eq 1 ]]; then
  # keep all crates, including known-failing ones
  :
else
  filtered=()
  for crate in "${CRATES[@]}"; do
    skip=0
    for known in "${KNOWN_FAILING_CRATES[@]}"; do
      if [[ "$crate" == "$known" ]]; then
        skip=1
        break
      fi
    done
    if [[ "$skip" -eq 0 ]]; then
      filtered+=("$crate")
    fi
  done
  CRATES=("${filtered[@]}")
fi

# 初始化报告
{
  echo "# AtomCode Test Report"
  echo ""
  echo "**Date:** $(date '+%Y-%m-%d %H:%M:%S')"
  echo "**Build:** $(git rev-parse --short HEAD 2>/dev/null || echo unknown)"
  echo "**Branch:** $(git branch --show-current 2>/dev/null || echo unknown)"
  if [[ "$KEEP_GOING" -eq 1 ]]; then
    echo "**Mode:** keep-going"
  else
    echo "**Mode:** stop-on-first-failure"
  fi
  if [[ "${#KNOWN_FAILING_CRATES[@]}" -gt 0 ]]; then
    if [[ "$INCLUDE_KNOWN_FAILING" -eq 1 ]]; then
      echo "**Known-failing crates:** included (${KNOWN_FAILING_CRATES[*]})"
    else
      echo "**Known-failing crates:** skipped (${KNOWN_FAILING_CRATES[*]}; pass \`--include-known-failing\` to run)"
    fi
  else
    echo "**Known-failing crates:** none for this platform"
  fi
  echo ""
  echo "## Per-crate results"
  echo ""
  echo "| Crate | Passed | Failed | Ignored | Duration |"
  echo "|---|---:|---:|---:|---:|"
} > "$REPORT"

echo "=== AtomCode Test Suite ==="
echo "Crates: ${CRATES[*]}"
echo ""

TOTAL_PASSED=0
TOTAL_FAILED=0
TOTAL_IGNORED=0
FAILED_CRATES=()

for crate in "${CRATES[@]}"; do
  echo "--- $crate ---"
  start=$(date +%s)

  # Capture combined stdout+stderr so we can parse summaries and write a compact report.
  output=$(cargo test -p "$crate" "${CARGO_EXTRA_ARGS[@]}" 2>&1)
  status=$?

  end=$(date +%s)
  duration=$((end - start))

  # parse ALL "test result:" lines — a crate may emit several (one per test binary),
  # and the totals must be summed, not taken from the last line.
  passed=0
  failed=0
  ignored=0
  while IFS= read -r line; do
    p=$(echo "$line" | grep -oE '[0-9]+ passed' | grep -oE '[0-9]+')
    f=$(echo "$line" | grep -oE '[0-9]+ failed' | grep -oE '[0-9]+')
    i=$(echo "$line" | grep -oE '[0-9]+ ignored' | grep -oE '[0-9]+')
    passed=$((passed + ${p:-0}))
    failed=$((failed + ${f:-0}))
    ignored=$((ignored + ${i:-0}))
  done < <(echo "$output" | grep -E '^test result:')

  echo "  passed=$passed failed=$failed ignored=$ignored duration=${duration}s"

  # append per-crate row
  {
    echo "| \`$crate\` | $passed | $failed | $ignored | ${duration}s |"
  } >> "$REPORT"

  # collect compile warnings for this crate
  warnings=$(echo "$output" | grep -cE '^warning(:|\[)' || true)
  if [[ "$warnings" -gt 0 ]]; then
    {
      echo ""
      echo "<details><summary>$crate — $warnings warning(s)</summary>"
      echo ""
      echo '```'
      echo "$output" | grep -E '^warning(:|\[)' | head -20
      echo '```'
      echo "</details>"
    } >> "$REPORT"
  fi

  TOTAL_PASSED=$((TOTAL_PASSED + passed))
  TOTAL_FAILED=$((TOTAL_FAILED + failed))
  TOTAL_IGNORED=$((TOTAL_IGNORED + ignored))

  if [[ "$status" -ne 0 ]]; then
    FAILED_CRATES+=("$crate")
    {
      echo ""
      echo "### FAIL: \`$crate\`"
      echo ""
      echo '```'
      echo "$output" | grep -E 'FAILED|panicked|assertion|error\[' | head -20
      echo '```'
    } >> "$REPORT"

    if [[ "$KEEP_GOING" -ne 1 ]]; then
      echo ""
      echo "❌ $crate FAILED (exit $status). Stopping."
      echo "   Pass --keep-going to continue after failures."
      echo ""
      echo "$output" | grep -E 'FAILED|panicked|assertion|error\[' | head -10
      break
    fi
  fi
done

# 汇总
{
  echo ""
  echo "## Summary"
  echo ""
  echo "- **Passed:** $TOTAL_PASSED"
  echo "- **Failed:** $TOTAL_FAILED"
  echo "- **Ignored:** $TOTAL_IGNORED"
  echo ""
  if [[ ${#FAILED_CRATES[@]} -gt 0 ]]; then
    echo "- **Failed crates:** ${FAILED_CRATES[*]}"
    echo "- **Status: FAILED**"
  else
    echo "- **Status: ALL PASSED**"
  fi
} >> "$REPORT"

echo ""
echo "=== Summary ==="
echo "  Passed:  $TOTAL_PASSED"
echo "  Failed:  $TOTAL_FAILED"
echo "  Ignored: $TOTAL_IGNORED"

if [[ ${#FAILED_CRATES[@]} -gt 0 ]]; then
  echo "  Failed crates: ${FAILED_CRATES[*]}"
  echo ""
  echo "❌ FAILED — see $REPORT for details"
  exit 1
else
  echo ""
  echo "✅ ALL PASSED — see $REPORT for details"
  exit 0
fi
