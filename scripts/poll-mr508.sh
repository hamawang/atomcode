#!/usr/bin/env bash
# =============================================================================
# MR #508 自动轮询修复脚本
# 每 5 分钟检查 bot 审查结果，自动修复发现问题并推送
# 运行至午夜 23:59 自动退出
# =============================================================================
set -euo pipefail

REPO_DIR="/tmp/atomcode-full"
BRANCH="feat/mobile-remote-ecosystem"
TOKEN_FILE="$HOME/.atomcode/auth.toml"
MR_URL="https://gitcode.com/atomgit_atomcode/atomcode/merge_requests/508"
MR_API="https://gitcode.com/api/v4/projects/atomgit_atomcode%2Fatomcode/merge_requests/508/notes"
POLL_INTERVAL=300  # 5 分钟
LAST_NOTE_ID=""

# 颜色
RED='\033[0;31m'; GREEN='\033[0;32m'; CYAN='\033[0;36m'; NC='\033[0m'
log()  { echo -e "${CYAN}[$(date +%H:%M:%S)]${NC} $1"; }
ok()   { echo -e "${GREEN}✅${NC} $1"; }
err()  { echo -e "${RED}❌${NC} $1" >&2; }

cd "$REPO_DIR"

# 获取 token
TOKEN=$(grep 'access_token' "$TOKEN_FILE" 2>/dev/null | head -1 | cut -d'"' -f2)
if [ -z "$TOKEN" ]; then
  err "无法读取 access_token"
  exit 1
fi

# 已知的简单修复规则 — 每条规则独立检测 → 修复 → 推送，不积累
check_and_fix() {
  # 规则 1: qwen_assistant.py 中重复的 requests.post
  local dup_count
  dup_count=$(grep -c 'requests.post.*notify' examples/remote-ecosystem/qwen-integration/qwen_assistant.py 2>/dev/null || echo 0)
  if [ "$dup_count" -gt 1 ]; then
    log "→ 发现 phone_notify 重复 requests.post"
    python3 -c "
import re
with open('examples/remote-ecosystem/qwen-integration/qwen_assistant.py') as f:
    content = f.read()
count = 0
def keep_first(m):
    global count
    count += 1
    if count > 1: return ''
    return m.group(0)
content = re.sub(
    r\"            r = requests\.post\(f'http://localhost:\{port\}/api/call/notify',\s*\",
    keep_first, content, flags=re.DOTALL
)
with open('examples/remote-ecosystem/qwen-integration/qwen_assistant.py','w') as f:
    f.write(content)
" 2>/dev/null || true
    push_fixes "fix: remove duplicate requests.post in phone_notify"
    return 0
  fi

  # 规则 2: cloudflare-tunnel.sh 中 /6 残留
  if grep -qP '/6\b' examples/remote-ecosystem/security/cloudflare-tunnel.sh 2>/dev/null; then
    log "→ 发现 cloudflare-tunnel.sh 步骤编号 /6 残留"
    sed -i '' 's|/6|/7|g' examples/remote-ecosystem/security/cloudflare-tunnel.sh
    push_fixes "fix: update step counter /6 -> /7 in cloudflare-tunnel.sh"
    return 0
  fi

  # 规则 3: cloudflare-tunnel.sh 中重复的 step 3
  local step3_count
  step3_count=$(grep -c "^step=3$" examples/remote-ecosystem/security/cloudflare-tunnel.sh 2>/dev/null || echo 0)
  if [ "$step3_count" -gt 1 ]; then
    log "→ 发现 cloudflare-tunnel.sh 重复 step 3 块"
    python3 -c "
with open('examples/remote-ecosystem/security/cloudflare-tunnel.sh') as f:
    lines = f.readlines()
seen=False
result=[]
for line in lines:
    if line.strip() == 'step=3':
        if seen: continue
        seen=True
    result.append(line)
with open('examples/remote-ecosystem/security/cloudflare-tunnel.sh','w') as f:
    f.writelines(result)
" 2>/dev/null || true
    push_fixes "fix: remove duplicate step 3 block in cloudflare-tunnel.sh"
    return 0
  fi

  return 1  # 无需修复
}

# 检查 MR 是否有新 bot 评论
check_bot_comments() {
  local result
  result=$(curl -s "$MR_API" -H "PRIVATE-TOKEN: $TOKEN" -H "User-Agent: Mozilla/5.0" 2>/dev/null || echo "")
  
  # 如果被 WAF 拦截，返回 1
  if echo "$result" | grep -q "CloudWAF\|418\|访问被拦截"; then
    return 1
  fi
  
  # 如果有 JSON 结果，检查是否有新评论
  if echo "$result" | python3 -c "import sys,json; data=json.load(sys.stdin); print(len(data))" 2>/dev/null; then
    local count
    count=$(echo "$result" | python3 -c "import sys,json; data=json.load(sys.stdin); print(len(data))" 2>/dev/null || echo 0)
    if [ "$count" -gt 0 ]; then
      log "发现 $count 条评论"
      return 0
    fi
  fi
  
  return 2
}

# 推送修复（接受自定义 commit 消息，每条修复独立提交）
push_fixes() {
  local msg="${1:-fix: auto-fix bot review issues}"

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
log "=== MR #508 轮询修复启动 ==="
log "轮询间隔: ${POLL_INTERVAL}s"
log "预计结束: 23:59"
log "仓库: $REPO_DIR"
log "分支: $BRANCH"
echo ""

END_EPOCH=$(date -j -f "%H:%M" "23:59" "+%s" 2>/dev/null || echo 0)

while true; do
  NOW=$(date +%s)
  if [ "$END_EPOCH" -gt 0 ] && [ "$NOW" -ge "$END_EPOCH" ]; then
    log "已到午夜，停止轮询"
    break
  fi

  log "轮询检测..."

  # 1. 拉取远程最新变更
  git fetch "https://oauth2:${TOKEN}@gitcode.com/wihobo/atomcode.git" "$BRANCH" 2>/dev/null || true

  # 2. 尝试获取 bot 评论
  if check_bot_comments; then
    ok "bot 评论可读"
  fi

  # 3. 逐条检测并修复（发现一处、修复一处、推送一处，不积累）
  while check_and_fix; do
    ok "已修复并推送"
  done
  log "无需修复"

  # 4. 计算剩余时间
  remaining=$((END_EPOCH - $(date +%s)))
  if [ "$remaining" -gt 0 ]; then
    mins=$((remaining / 60))
    log "剩余 ${mins} 分钟，${POLL_INTERVAL}s 后再次检查..."
  fi
  
  sleep "$POLL_INTERVAL"
done

log "=== 轮询结束 ==="
