#!/usr/bin/env bash
# security/nginx/setup.sh — Nginx 反向代理自动配置
set -euo pipefail

DOMAIN="${1:-}"
CERT_EMAIL="${2:-admin@${DOMAIN}}"

if [ -z "$DOMAIN" ]; then
  echo "用法: $0 <域名> [邮箱]"
  echo "示例: $0 atomcode.example.com admin@example.com"
  exit 1
fi

echo "🔧 Nginx 反向代理配置"
echo "━━━━━━━━━━━━━━━━━━━━━━━━━"

# 安装 Nginx
if ! command -v nginx &> /dev/null; then
  echo "📦 安装 Nginx..."
  if [[ "$OSTYPE" == "darwin"* ]]; then
    brew install nginx
  else
    sudo apt update && sudo apt install -y nginx
  fi
fi

# 安装 SSL 证书 (Let's Encrypt)
if ! command -v certbot &> /dev/null; then
  echo "📦 安装 Certbot..."
  if [[ "$OSTYPE" == "darwin"* ]]; then
    brew install certbot
  else
    sudo apt install -y certbot python3-certbot-nginx
  fi
fi

# 生成 Nginx 配置
CONF_PATH="/etc/nginx/sites-available/${DOMAIN}"
if [[ "$OSTYPE" == "darwin"* ]]; then
  CONF_PATH="$(brew --prefix)/etc/nginx/servers/${DOMAIN}.conf"
fi

cat > "/tmp/nginx-${DOMAIN}.conf" << NGINX
# AtomCode WebUI — SSL 反向代理（首次运行 certbot 后自动启用 SSL）

# 速率限制（必须在 http 上下文）
limit_req_zone \$binary_remote_addr zone=webui:10m rate=30r/s;

server {
    listen 80;
    server_name ${DOMAIN};
    location / {
        return 301 https://\$server_name\$request_uri;
    }
    # ACME 挑战路径（certbot webroot 验证）
    location ^~ /.well-known/acme-challenge/ {
        root /tmp/letsencrypt;
    }
}

server {
    listen 443 ssl http2;
    server_name ${DOMAIN};

    # SSL（首次运行 certbot 后自动配置）
    ssl_certificate     /etc/letsencrypt/live/${DOMAIN}/fullchain.pem;
    ssl_certificate_key /etc/letsencrypt/live/${DOMAIN}/privkey.pem;
    ssl_protocols TLSv1.2 TLSv1.3;
    ssl_ciphers HIGH:!aNULL:!MD5;

    # 安全头
    add_header Strict-Transport-Security "max-age=31536000; includeSubDomains" always;
    add_header X-Content-Type-Options "nosniff" always;
    add_header X-Frame-Options "DENY" always;
    add_header X-XSS-Protection "1; mode=block" always;

    # WebUI 反向代理（含速率限制）
    location / {
        limit_req zone=webui burst=50 nodelay;
        proxy_pass http://127.0.0.1:8080;
        proxy_http_version 1.1;
        proxy_set_header Upgrade \$http_upgrade;
        proxy_set_header Connection "upgrade";
        proxy_set_header Host \$host;
        proxy_set_header X-Real-IP \$remote_addr;
        proxy_set_header X-Forwarded-For \$proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto \$scheme;
        proxy_read_timeout 86400s;
        proxy_send_timeout 86400s;
    }

    # WebSocket 支持（Streaming）
    location /ws {
        proxy_pass http://127.0.0.1:8080;
        proxy_http_version 1.1;
        proxy_set_header Upgrade \$http_upgrade;
        proxy_set_header Connection "upgrade";
        proxy_set_header Host \$host;
        proxy_read_timeout 86400s;
    }

    # 认证服务器
    location /auth {
        proxy_pass http://127.0.0.1:5000;
        proxy_http_version 1.1;
        proxy_set_header Host \$host;
        proxy_set_header X-Real-IP \$remote_addr;
    }

    # 静态资源缓存
    location ~* \.(jpg|jpeg|png|gif|ico|css|js|svg|woff2)$ {
        proxy_pass http://127.0.0.1:8080;
        expires 7d;
        add_header Cache-Control "public, immutable";
    }
}
NGINX

echo "   ✅ Nginx 配置已生成: /tmp/nginx-${DOMAIN}.conf"

# 部署配置
if [[ "$OSTYPE" == "darwin"* ]]; then
  # macOS: 先用纯 HTTP 临时配置启动 Nginx，以便 certbot webroot 验证
  cat > "/tmp/nginx-${DOMAIN}-http-only.conf" << HTTP_NGINX
server {
    listen 80;
    server_name ${DOMAIN};
    root /tmp/letsencrypt;
}
HTTP_NGINX
  cp "/tmp/nginx-${DOMAIN}-http-only.conf" "$CONF_PATH"
  brew services restart nginx || echo "⚠️ nginx 重启失败，请检查配置"
else
  # Linux: 同 macOS 方案，先用纯 HTTP 临时配置启动 Nginx
  cat > "/tmp/nginx-${DOMAIN}-http-only.conf" << HTTP_NGINX
server {
    listen 80;
    server_name ${DOMAIN};
    root /tmp/letsencrypt;
    location ^~ /.well-known/acme-challenge/ {
        root /tmp/letsencrypt;
    }
    location / {
        return 301 https://\$server_name\$request_uri;
    }
}
HTTP_NGINX
  sudo cp "/tmp/nginx-${DOMAIN}-http-only.conf" "$CONF_PATH"
  sudo ln -sf "$CONF_PATH" "/etc/nginx/sites-enabled/"
  sudo nginx -t && sudo systemctl reload nginx || echo "⚠️ nginx 重载失败，请检查配置"
fi

# 申请 SSL 证书（此时 nginx 已在 80 端口响应 ACME 挑战）
echo "🔒 申请 Let's Encrypt SSL 证书..."
mkdir -p /tmp/letsencrypt
if [[ "$OSTYPE" == "darwin"* ]]; then
  certbot certonly --webroot -w /tmp/letsencrypt -d "${DOMAIN}" \
    --non-interactive --agree-tos -m "${CERT_EMAIL}" || {
    echo "⚠️  certbot 申请失败，请手动运行: certbot certonly --webroot -w /tmp/letsencrypt -d ${DOMAIN}"
  }
  # 证书就绪后，部署含 SSL 的完整配置并重启
  if [ -f "/etc/letsencrypt/live/${DOMAIN}/fullchain.pem" ]; then
    cp "/tmp/nginx-${DOMAIN}.conf" "$CONF_PATH"
    brew services restart nginx
  fi
else
  certbot certonly --webroot -w /tmp/letsencrypt -d "${DOMAIN}" \
    --non-interactive --agree-tos -m "${CERT_EMAIL}" || {
    echo "⚠️  certbot 申请失败，请手动运行: certbot certonly --webroot -w /tmp/letsencrypt -d ${DOMAIN}"
  }
  # 证书就绪后，部署含 SSL 的完整配置并重启
  if [ -f "/etc/letsencrypt/live/${DOMAIN}/fullchain.pem" ]; then
    sudo cp "/tmp/nginx-${DOMAIN}.conf" "$CONF_PATH"
    sudo nginx -t && sudo systemctl reload nginx
  fi
fi

echo ""
echo "🎉 Nginx 配置完成！"
echo "   访问地址: https://${DOMAIN}"
echo "   本地端口: http://localhost:8080"
echo "   认证入口: https://${DOMAIN}/auth"
