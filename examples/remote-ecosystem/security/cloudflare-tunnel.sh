#!/usr/bin/env bash
# 一键安装脚本: 部署 Cloudflare Tunnel + 自动配置
# 用法: curl -fsSL <URL> -o setup.sh && less setup.sh && bash setup.sh your-domain.com

set -euo pipefail

RED='\033[0;31m'
GREEN='\033[0;32m'
CYAN='\033[0;36m'
NC='\033[0m'

log() { echo -e "${CYAN}[$(date +%H:%M:%S)]${NC} $1"; }
ok()  { echo -e "${GREEN}✅${NC} $1"; }
err() { echo -e "${RED}❌${NC} $1" >&2; }

DOMAIN="${1:-}"
LOCAL_PORT="${LOCAL_PORT:-8080}"
TUNNEL_NAME="${TUNNEL_NAME:-atomcode-webui}"
CRED_DIR="${HOME}/.cloudflared"

if [ -z "$DOMAIN" ]; then
  echo "用法: $0 <你的域名>"
  echo "示例: $0 atomcode.example.com"
  exit 1
fi

echo ""
echo "╔══════════════════════════════════════════════╗"
echo "║   AtomCode Cloudflare Tunnel 自动部署       ║"
echo "╠══════════════════════════════════════════════╣"
echo "║  域名: ${DOMAIN}                              "
echo "║  端口: ${LOCAL_PORT}                                       "
echo "╚══════════════════════════════════════════════╝"
echo ""
echo "⚠️  安全提示: 建议先下载脚本审查后再执行"
echo "   curl -fsSL <URL> -o setup.sh && less setup.sh && bash setup.sh your-domain.com"
echo ""

# ── 步骤 1: 安装 cloudflared ────────────────────────────────────────
step=1
log "[${step}/7] 安装 cloudflared..."

if command -v cloudflared &>/dev/null; then
  ok "cloudflared 已安装 ($(cloudflared version))"
else
  if [[ "$OSTYPE" == "darwin"* ]]; then
    brew install cloudflare/cloudflare/cloudflared
  elif [[ "$OSTYPE" == "linux-gnu"* ]]; then
    mkdir -p ~/.local/bin
    curl -fsSL https://github.com/cloudflare/cloudflared/releases/latest/download/cloudflared-linux-amd64 \
      -o ~/.local/bin/cloudflared
    # 校验下载完整性（SHA256）
    EXPECTED_HASH="${CLOUDFLARED_SHA256:-}"
    if [ -n "$EXPECTED_HASH" ]; then
      ACTUAL_HASH=$(sha256sum ~/.local/bin/cloudflared | cut -d' ' -f1)
      if [ "$ACTUAL_HASH" != "$EXPECTED_HASH" ]; then
        err "SHA256 校验失败 (期望: $EXPECTED_HASH, 实际: $ACTUAL_HASH)"
        rm -f ~/.local/bin/cloudflared
        exit 1
      fi
      ok "SHA256 校验通过"
    else
      log "⚠️ 未设置 CLOUDFLARED_SHA256，跳过完整性校验"
    fi
    chmod +x ~/.local/bin/cloudflared
    export PATH="$HOME/.local/bin:$PATH"
    echo "   ⚠️ ~/.local/bin 已添加到当前会话 PATH，请加入 shell 启动脚本以持久化"
  else
    err "不支持的系统: $OSTYPE"
    err "请手动安装: https://developers.cloudflare.com/cloudflare-one/connections/connect-networks/downloads/"
    exit 1
  fi
  ok "cloudflared 安装完成"
fi

# ── 步骤 2: 登录 ────────────────────────────────────────────────────
step=2
log "[${step}/7] Cloudflare 登录..."
if [ -f "${CRED_DIR}/cert.pem" ]; then
  ok "已登录 Cloudflare"
else
  echo "   ⏳ 即将打开浏览器进行 Cloudflare 授权..."
  cloudflared tunnel login
  if [ -f "${CRED_DIR}/cert.pem" ]; then
    ok "登录成功"
  else
    err "登录失败，请手动运行: cloudflared tunnel login"
    exit 1
  fi
fi

# ── 步骤 3: 创建隧道 ────────────────────────────────────────────────
step=3
log "[${step}/7] 创建隧道: ${TUNNEL_NAME}..."
if cloudflared tunnel list | grep -q "${TUNNEL_NAME}"; then
  ok "隧道已存在: ${TUNNEL_NAME}"
else
  cloudflared tunnel create "${TUNNEL_NAME}"
  ok "隧道创建成功: ${TUNNEL_NAME}"
fi

# ── 步骤 4: 配置 DNS ────────────────────────────────────────────────
if cloudflared tunnel list | grep -q "${TUNNEL_NAME}"; then
  ok "隧道已存在: ${TUNNEL_NAME}"
else
  cloudflared tunnel create "${TUNNEL_NAME}"
  ok "隧道创建成功: ${TUNNEL_NAME}"
fi
log "[${step}/7] 配置 DNS 记录: ${DOMAIN} → ${TUNNEL_NAME}..."
cloudflared tunnel route dns "${TUNNEL_NAME}" "${DOMAIN}" 2>/dev/null && {
  ok "DNS 已配置: ${DOMAIN}"
} || {
  log "⚠️  DNS 配置可能需要手动确认，请检查 Cloudflare Dashboard"
}

# ── 步骤 5: 生成配置文件 ────────────────────────────────────────────
step=5
log "[${step}/7] 生成配置文件..."

CRED_FILE=$(ls -t "${CRED_DIR}"/*.json 2>/dev/null | head -1)
if [ -z "$CRED_FILE" ]; then
  err "未找到认证文件"
  exit 1
fi

mkdir -p "${CRED_DIR}"
cat > "${CRED_DIR}/config.yml" << EOF
tunnel: ${TUNNEL_NAME}
credentials-file: ${CRED_FILE}
ingress:
  - hostname: ${DOMAIN}
    service: http://localhost:${LOCAL_PORT}
  - service: http_status:404
EOF
ok "配置文件已生成: ${CRED_DIR}/config.yml"

# ── 步骤 6: 安装为系统服务（确保重启后自动启动） ──────────────
step=6
log "[${step}/7] 安装系统服务..."

if [[ "$OSTYPE" == "darwin"* ]]; then
  if command -v brew &>/dev/null; then
    brew services restart cloudflared 2>/dev/null && ok "brew services 已启动" || {
      log "⚠️ brew services 启动失败，回退到手动启动"
    }
  else
    cloudflared service install 2>/dev/null && ok "系统服务已安装" || {
      log "⚠️ 服务安装失败，回退到后台进程"
    }
  fi
elif [[ "$OSTYPE" == "linux-gnu"* ]]; then
  cloudflared service install 2>/dev/null && ok "系统服务已安装 (systemd)" || {
    log "⚠️ 服务安装失败，回退到后台进程"
  }
else
  log "⚠️ 请手动配置系统自启动"
fi

# ── 步骤 7: 启动并验证 ──────────────────────────────────────────────
step=7
log "[${step}/7] 启动隧道..."

# 测试配置
cloudflared tunnel ingress validate 2>/dev/null && {
  ok "配置验证通过"
} || {
  err "配置验证失败，请检查 ~/.cloudflared/config.yml"
  exit 1
}

# 后台启动（使用 nohup + disown 防止终端关闭时 SIGHUP 终止）
nohup cloudflared tunnel run "${TUNNEL_NAME}" > /tmp/cloudflared.log 2>&1 &
TUNNEL_PID=$!
disown "${TUNNEL_PID}" 2>/dev/null || true
echo "   PID: ${TUNNEL_PID}"

# 等待启动
sleep 3
if kill -0 "${TUNNEL_PID}" 2>/dev/null; then
  ok "隧道运行中 (PID: ${TUNNEL_PID})"
else
  err "隧道启动失败，查看日志: cat /tmp/cloudflared.log"
  exit 1
fi

echo ""
echo "🎉 部署完成！"
echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"
echo "  访问地址: https://${DOMAIN}"
echo "  本地端口: http://localhost:${LOCAL_PORT}"
echo "  隧道状态: cloudflared tunnel info ${TUNNEL_NAME}"
echo "  查看日志: tail -f /tmp/cloudflared.log"
echo ""
echo "🔒 下一步: 配置安全认证"
echo "  Cloudflare Dashboard → Zero Trust → Access"
echo "  → Applications → Add → Self-hosted"
echo "  → 域名: ${DOMAIN}"
echo "  → 策略: 手机验证码 / 邮件 OTP / 社交登录"
echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"
