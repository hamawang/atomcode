#!/usr/bin/env bash
# Docker Auth Server + Phone Bridge 构建脚本
# 用量: bash docker/build.sh

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
PROJECT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"

echo "🔨 构建 AtomCode Remote Ecosystem 镜像..."

docker build -t atomcode-auth-server:latest \
  -f "$SCRIPT_DIR/docker/Dockerfile.auth" \
  "$PROJECT_DIR/security"

echo "   ✅ auth-server 构建完成"

docker build -t atomcode-phone-bridge:latest \
  -f "$SCRIPT_DIR/docker/Dockerfile.phone" \
  "$PROJECT_DIR/phone-bridge"

echo "   ✅ phone-bridge 构建完成"

echo ""
echo "🎉 全部构建完成！"
echo "   启动: docker compose -f $SCRIPT_DIR/docker/docker-compose.yml up -d"
