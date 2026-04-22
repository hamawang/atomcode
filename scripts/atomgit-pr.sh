#!/usr/bin/env bash
# AtomGit PR 评论工具：列出 / 回复 PR 下面的评论
#
# Auth: 需要 Personal Access Token（https://atomgit.com/setting/token-classic）
# 放到环境变量 ATOMGIT_TOKEN。scope 至少需要 read_projects；发评论还需 write_pulls。
#
# 用法：
#   scripts/atomgit-pr.sh list   <owner> <repo> <pr_number>
#   scripts/atomgit-pr.sh reply  <owner> <repo> <pr_number> "评论正文"
#
# 说明：AtomGit 的 PR 有两类评论——
#   1. issue comments：PR 讨论区的普通回复（GitHub 里 "Conversation" 那些）
#   2. pull review comments：代码行内的 review 评论
# 这个脚本默认同时列出两类；发送回复用 issue comments（最常见的"在 PR 下面回复"）。

set -euo pipefail

BASE="https://api.atomgit.com/api/v5"
: "${ATOMGIT_TOKEN:?请先 export ATOMGIT_TOKEN=<你的 PAT>}"

api() {
  local method=$1 path=$2
  shift 2
  # Pass the auth header via stdin (-K -) so the token never appears in argv /
  # `ps` output. `header = "..."` is curl's -K syntax.
  curl -sS -X "$method" \
    -K - \
    -H "Content-Type: application/json" \
    "$@" \
    "$BASE$path" <<EOF
header = "PRIVATE-TOKEN: $ATOMGIT_TOKEN"
EOF
}

cmd_list() {
  local owner=$1 repo=$2 num=$3
  echo "=== 讨论区评论（issue comments） ==="
  api GET "/repos/$owner/$repo/issues/$num/comments" | jq '.[] | {id, user: .user.login, created_at, body}'
  echo
  echo "=== 行内 review 评论（pull comments） ==="
  api GET "/repos/$owner/$repo/pulls/$num/comments" | jq '.[] | {id, user: .user.login, path, line, created_at, body}'
}

cmd_reply() {
  local owner=$1 repo=$2 num=$3 body=$4
  # PR 评论必须走 /pulls/{num}/comments。/issues/{num}/comments 会落到
  # 同编号的 Issue（AtomGit 里 PR 和 Issue 是独立对象），在 PR 页面看不到。
  api POST "/repos/$owner/$repo/pulls/$num/comments" \
    --data "$(jq -n --arg b "$body" '{body:$b}')" | jq '{note_id, id, body: (.body[0:80])}'
}

case "${1:-}" in
  list)  shift; cmd_list  "$@" ;;
  reply) shift; cmd_reply "$@" ;;
  *) echo "用法: $0 list|reply <owner> <repo> <pr_number> [body]" >&2; exit 2 ;;
esac
