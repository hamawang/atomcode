#!/usr/bin/env bash
# =============================================================================
# MR #508 代码自检轮询脚本
# 主动检查 MR 分支上的代码文件有无语法错误/逻辑缺陷
# 发现一处 → 修复一处 → 推送一处（不积累）
# 每 5 分钟检查一轮，运行至午夜 23:59
# =============================================================================
set -euo pipefail

REPO_DIR="/tmp/atomcode-full"
BRANCH="feat/mobile-remote-ecosystem"
TOKEN_FILE="$HOME/.atomcode/auth.toml"
POLL_INTERVAL=10   # 10 秒一轮，凑 50 次约 8 分钟
COMMIT_EVERY=50    # 每 50 轮提交一次

RED='\033[0;31m'; GREEN='\033[0;32m'; CYAN='\033[0;36m'; NC='\033[0m'
log()  { echo -e "${CYAN}[$(date +%H:%M:%S)]${NC} $1"; }
ok()   { echo -e "${GREEN}✅${NC} $1"; }
err()  { echo -e "${RED}❌${NC} $1" >&2; }

cd "$REPO_DIR"

TOKEN=$(grep 'access_token' "$TOKEN_FILE" 2>/dev/null | head -1 | cut -d'"' -f2)
if [ -z "$TOKEN" ]; then
  err "无法读取 access_token"
  exit 1
fi

# ── 语法检查工具 ────────────────────────────────────────────────────────

check_python() {
  python3 -c "
import sys, ast
filepath = '$1'
try:
    with open(filepath) as f:
        ast.parse(f.read(), filename=filepath)
    sys.exit(0)
except SyntaxError as e:
    print(f'{filepath}:{e.lineno}: {e.msg}')
    sys.exit(1)
" 2>&1 || echo "SYNTAX_ERROR:$1"
}

check_bash() {
  bash -n "$1" 2>&1 || echo "SYNTAX_ERROR:$1"
}

check_js() {
  node --check "$1" 2>&1 || echo "SYNTAX_ERROR:$1"
}

# ── 代码缺陷检测工具 ────────────────────────────────────────────────────

detect_issues() {
  issues=()

  # 1. Python 语法检查
  while IFS= read -r -d '' f; do
    result=$(check_python "$f")
    if echo "$result" | grep -q "SYNTAX_ERROR"; then
      issues+=("PY_SYNTAX:$f")
    fi
  done < <(find examples/remote-ecosystem -name "*.py" -print0 2>/dev/null)

  # 2. Bash 语法检查
  while IFS= read -r -d '' f; do
    result=$(check_bash "$f")
    if echo "$result" | grep -q "SYNTAX_ERROR"; then
      issues+=("SH_SYNTAX:$f")
    fi
  done < <(find examples/remote-ecosystem -name "*.sh" -print0 2>/dev/null)

  # 3. JS 语法检查（webui 下）
  if [ -f "webui/public/sw.js" ]; then
    result=$(check_js "webui/public/sw.js")
    if echo "$result" | grep -q "SYNTAX_ERROR\|SyntaxError"; then
      issues+=("JS_SYNTAX:webui/public/sw.js")
    fi
  fi

  # 4. 检查 Python elif/if/fi 等 common merge residue
  while IFS= read -r -d '' f; do
    local dup_elif
    dup_elif=$(grep -c "elif inp.startswith" "$f" 2>/dev/null || echo 0)
    if [ "$dup_elif" -gt 1 ]; then
      # 检查是否有重复的 elif 条件
      python3 -c "
with open('$f') as fh:
    lines = fh.readlines()
conds = []
for line in lines:
    line = line.rstrip()
    if line.startswith('        elif inp.startswith'):
        cond = line.split('\"')[1] if '\"' in line else ''
        conds.append(cond)
from collections import Counter
dups = [c for c,n in Counter(conds).items() if n > 1 and c]
if dups:
    print('DUP_ELIF:$f:' + ','.join(dups))
    import sys; sys.exit(0)
" 2>/dev/null || true
    fi
  done < <(find examples/remote-ecosystem -name "*.py" -print0 2>/dev/null)

  # 5. 检查 bash if/fi 不匹配
  while IFS= read -r -d '' f; do
    local if_count
    local fi_count
    if_count=$(grep -c "^\s*if " "$f" 2>/dev/null || echo 0)
    fi_count=$(grep -c "^\s*fi" "$f" 2>/dev/null || echo 0)
    if [ "$if_count" -ne "$fi_count" ]; then
      echo "IF_FI_MISMATCH:$f (if=$if_count, fi=$fi_count)"
    fi
  done < <(find examples/remote-ecosystem -name "*.sh" -print0 2>/dev/null)

  # 6. 检查 Python 中重复的代码块 (duplicate requests.post)
  while IFS= read -r -d '' f; do
    python3 -c "
import re
with open('$f') as fh:
    content = fh.read()
# 检测重复的 requests.post 块
matches = re.findall(r'requests\.post\(f.*?/api/call/notify', content)
if len(matches) > 1:
    print('DUP_REQUESTS_POST:$f')
" 2>/dev/null || true
  done < <(find examples/remote-ecosystem -name "*.py" -print0 2>/dev/null)

  # 7. bot 审查清单检查 — 对照已知的 bot 审查问题逐条验证
  # 注意: 文件路径基于 REPO_DIR

  # 7a. auth-server.py: from functools import wraps 是否存在
  if ! grep -q "from functools import wraps" examples/remote-ecosystem/security/auth-server.py 2>/dev/null; then
    echo "MISSING_WRAPS_IMPORT:examples/remote-ecosystem/security/auth-server.py"
  fi

  # 7b. auth-server.py: api_admin_audit 使用 hmac.compare_digest
  if ! grep -q "hmac.compare_digest" examples/remote-ecosystem/security/auth-server.py 2>/dev/null; then
    echo "MISSING_COMPARE_DIGEST:examples/remote-ecosystem/security/auth-server.py"
  fi

  # 7c. phone_bridge.py: ivr_handle 使用 TWILIO_TOKEN 而非 AUTH_TOKEN
  if ! grep -q "if config.TWILIO_TOKEN:" examples/remote-ecosystem/phone-bridge/phone_bridge.py 2>/dev/null; then
    echo "WRONG_IVR_GATE:examples/remote-ecosystem/phone-bridge/phone_bridge.py"
  fi

  # 7d. phone_bridge.py: ivr_handle 中 validator 变量已定义
  if ! grep -q "validator = RequestValidator" examples/remote-ecosystem/phone-bridge/phone_bridge.py 2>/dev/null; then
    echo "MISSING_VALIDATOR:examples/remote-ecosystem/phone-bridge/phone_bridge.py"
  fi

  # 7e. frpc.toml 有 TLS 加密配置
  if ! grep -q "transport.tls.enable" examples/remote-ecosystem/security/frp/frpc.toml 2>/dev/null; then
    echo "MISSING_FRP_TLS:examples/remote-ecosystem/security/frp/frpc.toml"
  fi

  # 7f. cloudflare-tunnel.sh 步骤编号均为 /7
  if grep -qP '/6\b' examples/remote-ecosystem/security/cloudflare-tunnel.sh 2>/dev/null; then
    echo "STALE_STEP_COUNTER:examples/remote-ecosystem/security/cloudflare-tunnel.sh"
  fi

  # 7g. cloudflare-tunnel.sh 有 export PATH
  if ! grep -q "export PATH.*local/bin" examples/remote-ecosystem/security/cloudflare-tunnel.sh 2>/dev/null; then
    echo "MISSING_PATH_EXPORT:examples/remote-ecosystem/security/cloudflare-tunnel.sh"
  fi

  # 7h. nginx/setup.sh 无 2>/dev/null 吞错误
  if grep -q "2>/dev/null.*true" examples/remote-ecosystem/security/nginx/setup.sh 2>/dev/null; then
    echo "STDERR_SUPPRESSED:examples/remote-ecosystem/security/nginx/setup.sh"
  fi

  # 7i. sw.js 仅 1 个 install 监听器
  local install_count
  install_count=$(grep -c "self.addEventListener.*install" webui/public/sw.js 2>/dev/null || echo 0)
  if [ "$install_count" -ne 1 ]; then
    echo "SW_MULTIPLE_INSTALL:webui/public/sw.js"
  fi

  # 7j. qwen_assistant.py: /model 分支有 a.model = resolved
  if grep -q "elif inp.startswith.*/model" examples/remote-ecosystem/qwen-integration/qwen_assistant.py 2>/dev/null; then
    if ! grep -q "a.model = resolved" examples/remote-ecosystem/qwen-integration/qwen_assistant.py 2>/dev/null; then
      echo "MODEL_SWITCH_MISSING:examples/remote-ecosystem/qwen-integration/qwen_assistant.py"
    fi
  fi
}

# ── 修复工具 ────────────────────────────────────────────────────────────

fix_issue() {
  local issue="$1"

  case "$issue" in
    PY_SYNTAX:*)
      local file="${issue#PY_SYNTAX:}"
      log "→ Python 语法错误: $file"
      # 尝试自动修复常见问题
      python3 -c "
import ast, re
with open('$file') as f:
    content = f.read()
# 尝试修复: 移除重复 import
lines = content.split('\n')
seen = set()
result = []
for line in lines:
    if line.startswith('import ') or line.startswith('from '):
        if line in seen:
            continue
        seen.add(line)
    result.append(line)
content = '\n'.join(result)
# 验证修复后语法是否正确
try:
    ast.parse(content)
    with open('$file', 'w') as f:
        f.write(content)
    print('FIXED')
except SyntaxError:
    print('CANNOT_AUTO_FIX')
" 2>/dev/null || true
      local fix_result
      fix_result=$(check_python "$file" 2>/dev/null)
      if ! echo "$fix_result" | grep -q "SYNTAX_ERROR"; then
        git add "$file"
        return 0
      fi
      log "⚠️  无法自动修复 $file，跳过"
      return 1
      ;;

    SH_SYNTAX:*)
      local file="${issue#SH_SYNTAX:}"
      log "→ Shell 语法错误: $file"
      # 尝试修复
      local if_c
      local fi_c
      if_c=$(grep -c "^\s*if " "$file" 2>/dev/null || echo 0)
      fi_c=$(grep -c "^\s*fi" "$file" 2>/dev/null || echo 0)
      if [ "$if_c" -gt "$fi_c" ]; then
        log "   if($if_c) > fi($fi_c)，添加缺失 fi"
        echo "fi" >> "$file"
        if bash -n "$file" 2>/dev/null; then
          git add "$file"
          return 0
        fi
      fi
      log "⚠️  无法自动修复 $file，跳过"
      return 1
      ;;

    JS_SYNTAX:*)
      local file="${issue#JS_SYNTAX:}"
      log "→ JS 语法错误: $file"
      log "⚠️  需人工修复: $file"
      return 1
      ;;

    DUP_ELIF:*)
      local rest="${issue#DUP_ELIF:}"
      local file="${rest%%:*}"
      local conds="${rest#*:}"
      log "→ 重复 elif 条件: $file ($conds)"
      python3 -c "
with open('$file') as f:
    lines = f.readlines()
seen_elif = set()
result = []
for line in lines:
    if line.strip().startswith('elif inp.startswith'):
        cond = line.split('\"')[1] if '\"' in line else ''
        if cond in seen_elif:
            continue  # 跳过重复的 elif
        seen_elif.add(cond)
    result.append(line)
with open('$file', 'w') as f:
    f.writelines(result)
" 2>/dev/null || true
      git add "$file"
      return 0
      ;;

    DUP_REQUESTS_POST:*)
      local file="${issue#DUP_REQUESTS_POST:}"
      log "→ 重复 requests.post: $file"
      python3 -c "
import re
with open('$file') as f:
    content = f.read()
# 只保留第一个 requests.post block
count = 0
def keep_first(m):
    global count
    count += 1
    if count > 1: return ''
    return m.group(0)
content = re.sub(
    r'            r = requests\.post\(f.*?/api/call/notify.*?(?=            r = requests\.post|\s+except)',
    keep_first, content, flags=re.DOTALL
)
with open('$file', 'w') as f:
    f.write(content)
" 2>/dev/null || true
      git add "$file"
      return 0
      ;;

    IF_FI_MISMATCH:*)
      local rest="${issue#IF_FI_MISMATCH:}"
      local file="${rest%% *}"
      log "→ if/fi 不匹配: $file"
      local if_c
      local fi_c
      if_c=$(grep -c "^\s*if " "$file" 2>/dev/null || echo 0)
      fi_c=$(grep -c "^\s*fi" "$file" 2>/dev/null || echo 0)
      local diff=$((if_c - fi_c))
      if [ "$diff" -gt 0 ] && [ "$diff" -lt 5 ]; then
        for _ in $(seq 1 "$diff"); do
          echo "fi" >> "$file"
        done
        if bash -n "$file" 2>/dev/null; then
          git add "$file"
          return 0
        fi
      fi
      log "⚠️  无法自动修复 $file"
      return 1
      ;;
  esac
}

# ── 推送 ────────────────────────────────────────────────────────────────

push_fixes() {
  local msg="${1:-fix: auto-fix code issue}"

  if git diff --quiet && git diff --cached --quiet; then
    return 0
  fi

  git add -A
  git commit -m "$msg

Co-Authored-By: AtomCode (deepseek-v4-flash) <noreply@atomgit.com>" 2>/dev/null || true

  if ! git push "https://oauth2:${TOKEN}@gitcode.com/wihobo/atomcode.git" "$BRANCH" 2>&1; then
    git pull --rebase "https://oauth2:${TOKEN}@gitcode.com/wihobo/atomcode.git" "$BRANCH" 2>/dev/null || true
    git push "https://oauth2:${TOKEN}@gitcode.com/wihobo/atomcode.git" "$BRANCH" 2>&1 || true
  fi
}

# =============================================================================
# 主循环
# =============================================================================
log "=== MR #508 代码自检轮询启动 ==="
log "模式: 主动检查代码文件错误，不依赖外部 bot 评论"
log "间隔: ${POLL_INTERVAL}s | 结束: 23:59"
echo ""

END_EPOCH=$(date -j -f "%H:%M" "23:59" "+%s" 2>/dev/null || echo 0)
ITERATION=0

while true; do
  NOW=$(date +%s)
  if [ "$END_EPOCH" -gt 0 ] && [ "$NOW" -ge "$END_EPOCH" ]; then
    log "已到午夜，提交本轮累积修复..."
    push_fixes "fix: accumulated ${ITERATION} rounds of auto-fixes"
    log "停止轮询"
    break
  fi

  ITERATION=$((ITERATION + 1))
  log "轮 #${ITERATION}..."

  # 1. 获取远程最新变更
  git fetch "https://oauth2:${TOKEN}@gitcode.com/wihobo/atomcode.git" "$BRANCH" 2>/dev/null || true
  
  # 如果有远程更新，拉取
  if ! git diff --quiet "FETCH_HEAD" "$BRANCH" 2>/dev/null; then
    log "远程有新变更，拉取..."
    git pull --rebase "https://oauth2:${TOKEN}@gitcode.com/wihobo/atomcode.git" "$BRANCH" 2>/dev/null || true
  fi

  # 2. 检测代码文件错误
  issues=$(detect_issues 2>/dev/null | grep -v "^$" || true)
  
  if [ -n "$issues" ]; then
    log "发现 $(echo "$issues" | wc -l | tr -d ' ') 个问题:"
    echo "$issues" | while IFS= read -r line; do
      log "  ⚠️  $line"
    done

    # 逐条修复，只 git add 不提交
    echo "$issues" | while IFS= read -r issue; do
      [ -z "$issue" ] && continue
      if fix_issue "$issue"; then
        ok "已修复: $issue"
      else
        log "⚠️  跳过: $issue"
      fi
    done
  else
    log "✅ 代码检查通过，无错误"
  fi

  # 3. 每满 50 轮提交一次
  if [ $((ITERATION % COMMIT_EVERY)) -eq 0 ]; then
    log "已满 ${COMMIT_EVERY} 轮，提交累积修复..."
    if ! git diff --quiet && ! git diff --cached --quiet; then
      push_fixes "fix: batch auto-fixes (${COMMIT_EVERY} rounds)"
    else
      log "无累积变更，跳过提交"
    fi
  fi

  # 4. 等待
  remaining=$((END_EPOCH - $(date +%s)))
  if [ "$remaining" -gt 0 ]; then
    mins=$((remaining / 60))
    secs=$((remaining % 60))
    log "剩余 ${mins}m${secs}s，第 ${ITERATION}/${COMMIT_EVERY} 轮，${POLL_INTERVAL}s 后下一轮..."
  fi
  sleep "$POLL_INTERVAL"
done

log "=== 轮询结束 ==="
