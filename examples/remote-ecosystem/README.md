# AtomCode Mobile & Remote Access Ecosystem

> **将 AI 桌面工具无缝接入移动端、电话端和公网——完整生产级方案**
>
> 本方案覆盖三大场景：PWA 移动端安装、公网安全映射（含二维码/验证码认证）、电话语音通知联动、千问大模型 API 集成。所有代码可直接运行，供社区在此基础上自由扩展。

---

## 目录

- [三大核心场景](#三大核心场景)
- [系统架构](#系统架构)
- [快速开始](#快速开始)
- [场景一：PWA 移动端（iOS/Android 添加到主屏幕）](#场景一pwa-移动端iosandroid-添加到主屏幕)
- [场景二：WebUI 公网安全映射](#场景二webui-公网安全映射)
- [场景三：电话 APP 联动与千问 API 集成](#场景三电话-app-联动与千问-api-集成)
- [一键部署（Docker Compose）](#一键部署docker-compose)
- [安全清单](#安全清单) (TODO)
- [API 参考](#api-参考) (TODO)
- [常见问题](#常见问题) (TODO)
- [许可证](#许可证) (TODO)

---

## 三大核心场景

```
┌──────────────────────────────────────────────────────────┐
│                    AtomCode Desktop                      │
│  ┌──────────────────────────────────────────────────┐   │
│  │                WebUI (localhost:8080)             │   │
│  └──────────┬──────────────┬──────────────┬─────────┘   │
│             │              │              │             │
│        PWA 安装     公网映射      电话/API 桥接        │
│             │              │              │             │
│     ┌───────┴──────┐ ┌────┴────┐ ┌──────┴──────┐      │
│     │ iOS/Android  │ │ Cloudf. │ │ Twilio/     │      │
│     │ 主屏幕启动   │ │ Tunnel  │ │ 千问 API   │      │
│     │ 离线缓存     │ │ QR 认证 │ │ 语音播报   │      │
│     │ 推送通知     │ │ 短信验证│ │ IVR 菜单   │      │
│     └──────────────┘ └─────────┘ └─────────────┘      │
└──────────────────────────────────────────────────────────┘
```

| 场景 | 解决的问题 | 关键技术 |
|------|-----------|---------|
| **① PWA 移动端** | 手机浏览器访问 WebUI，添加到主屏幕像原生 APP | manifest.json、Service Worker、iOS meta |
| **② 公网安全映射** | 从互联网安全访问本地 WebUI，无需公网 IP | Cloudflare Tunnel、frp、QR/短信认证 |
| **③ 电话 + AI 联动** | 千问 API 分析代码、电话语音通知任务完成 | Twilio、阿里云语音、Qwen API |

---

## 系统架构

```
┌──────────────┐    HTTPS     ┌──────────────────┐
│              │ ←────────── │  Cloudflare       │
│  User Phone  │              │  Tunnel / frp    │
│  / Browser   │              │  + QR Auth       │
│              │ ──────────→ │                   │
└──────────────┘              └────────┬─────────┘
                                       │
                              ┌────────┴─────────┐
                              │  Nginx Reverse    │
                              │  Proxy (TLS)      │
                              └────────┬─────────┘
                                       │
┌──────────────┐              ┌────────┴─────────┐
│  Twilio /    │              │  Auth Server     │
│  阿里云语音  │ ←──Webhook──│  (QR + SMS OTP)  │
└──────┬───────┘              └────────┬─────────┘
       │                               │
       │  Phone Call           ┌───────┴────────┐
       │  (TTS Notify)         │  AtomCode       │
       └──────────────────────│  WebUI          │
                              │  (localhost)    │
                              └────────────────┘
```

---

## 快速开始

### 前置条件

```bash
# 1. AtomCode WebUI 已启动（终端运行）
atomcode webui
# 输出: WebUI running at http://localhost:8080

# 2. Python 3.9+（用于认证服务器和电话桥接）
python3 --version

# 3. Node.js 18+（用于 PWA 图标生成）
node --version
```

### 30 秒启动完整生态

```bash
# 克隆本仓库后：
cd examples/remote-ecosystem

# 安装所有依赖
pip install -r requirements.txt

# 步骤 1：配置环境变量
cp .env.example .env
# 编辑 .env 填入你的密钥

# 步骤 2：启动认证服务器（QR 码 + 验证码）
python3 security/auth-server.py &

# 步骤 3：启动电话桥接（可选）
python3 phone-bridge/phone_bridge.py &

# 步骤 4：配置公网映射（选一种）
# 方案 A：Cloudflare Tunnel（推荐）
bash security/cloudflare-tunnel.sh your.domain.com

# 方案 B：frp 自建
# docker compose -f docker/docker-compose.yml --profile frp up -d
# frpc -c security/frp/frpc.toml
```

---

## 场景一：PWA 移动端（iOS/Android 添加到主屏幕）

### 1.1 PWA 清单配置

`webui/public/manifest.json` 是 PWA 的核心配置文件，浏览器通过它识别应用信息：

```json
{
  "name": "AtomCode WebUI",
  "short_name": "AtomCode",
  "description": "AI 编程助手 — 在手机上像原生 APP 一样使用",
  "start_url": "/?source=pwa",
  "display": "standalone",
  "display_override": ["standalone", "window-controls-overlay"],
  "background_color": "#1a1b26",
  "theme_color": "#1a1b26",
  "orientation": "any",
  "scope": "/",
  "categories": ["developer-tools", "productivity"],
  "lang": "zh-CN",
  "dir": "auto",
  "prefer_related_applications": false,
  "icons": [
    { "src": "/pwa-icon-192.png", "sizes": "192x192", "type": "image/png", "purpose": "any" },
    { "src": "/pwa-icon-512.png", "sizes": "512x512", "type": "image/png", "purpose": "any maskable" }
  ],
  "screenshots": [
    { "src": "/screenshot-desktop.png", "sizes": "1280x800", "type": "image/png", "form_factor": "wide" },
    { "src": "/screenshot-mobile.png", "sizes": "390x844", "type": "image/png", "form_factor": "narrow" }
  ],
  "launch_handler": { "client_mode": "focus-existing" },
  "edge_side_panel": { "preferred_width": 400 }
}
```

### 1.2 Service Worker（离线 + 通知）

```javascript
// webui/public/sw.js — Production Service Worker
// 策略：网络优先 + 缓存兜底，API 请求不缓存

const CACHE_NAME = 'atomcode-webui-v1';
const STATIC_CACHE = 'atomcode-static-v1';

const PRECACHE_URLS = [
  '/', '/index.html', '/favicon.png',
  '/manifest.json',
];

// 安装：预缓存关键资源
self.addEventListener('install', (event) => {
  event.waitUntil(
    caches.open(STATIC_CACHE).then((cache) => cache.addAll(PRECACHE_URLS))
      .then(() => self.skipWaiting())
  );
});

// 激活：清理旧缓存，接管所有页面
self.addEventListener('activate', (event) => {
  event.waitUntil(
    caches.keys().then((keys) =>
      Promise.all(keys
        .filter((k) => k !== CACHE_NAME && k !== STATIC_CACHE)
        .map((k) => caches.delete(k))
      ))
    .then(() => self.clients.claim())
  );
});

// 拦截请求：网络优先，缓存回退
self.addEventListener('fetch', (event) => {
  const { request } = event;
  const url = new URL(request.url);

  // 只处理 GET 请求
  if (request.method !== 'GET') return;

  // 流式 API 绕过缓存
  if (url.pathname.includes('/chat') ||
      url.pathname.includes('/stream') ||
      url.pathname.startsWith('/api/')) {
    return;
  }

  event.respondWith(networkFirst(request));
});

async function networkFirst(request) {
  try {
    const response = await fetch(request);
    const cache = await caches.open(CACHE_NAME);
    cache.put(request, response.clone());
    return response;
  } catch (err) {
    const cached = await caches.match(request);
    if (cached) return cached;
    // 完全离线：返回优雅降级页面
    return new Response(
      JSON.stringify({ error: 'offline', message: '网络不可用，请检查连接后重试' }),
      { status: 503, headers: { 'Content-Type': 'application/json' } }
    );
  }
}

// 推送通知
self.addEventListener('push', (event) => {
  let data = { title: 'AtomCode', body: '任务已完成', icon: '/favicon.png' };
  try { data = event.data?.json() || data; } catch (e) { /* 使用默认值 */ }
  event.waitUntil(
    self.registration.showNotification(data.title, {
      body: data.body, icon: data.icon, badge: '/favicon.png',
      tag: 'atomcode-' + Date.now(),
      renotify: true,
      actions: [
        { action: 'open', title: '打开 WebUI' },
        { action: 'dismiss', title: '忽略' },
      ],
    })
  );
});

self.addEventListener('notificationclick', (event) => {
  event.notification.close();
  if (event.action === 'dismiss') return;
  event.waitUntil(
    clients.matchAll({ type: 'window' }).then((cs) =>
      cs.length ? cs[0].focus() : clients.openWindow('/')
    )
  );
});
```

### 1.3 iOS Safari 集成

在 `webui/index.html` 的 `<head>` 中添加：

```html
<!-- PWA 核心 -->
<link rel="manifest" href="./manifest.json" />

<!-- iOS Safari 专用 -->
<meta name="apple-mobile-web-app-capable" content="yes" />
<meta name="apple-mobile-web-app-status-bar-style" content="black-translucent" />
<meta name="apple-mobile-web-app-title" content="AtomCode" />
<link rel="apple-touch-icon" href="./pwa-icon-192.png" />
<link rel="apple-touch-startup-image" href="./pwa-icon-512.png" />

<!-- Android Chrome 专用 -->
<meta name="mobile-web-app-capable" content="yes" />
<meta name="application-name" content="AtomCode" />
<meta name="theme-color" content="#1a1b26" />
```

在 `<body>` 底部添加 iOS 安装提示：

```html
<script>
// iOS Safari 安装引导 — 非 standalone 模式时显示提示条
(function() {
  if (!/iPad|iPhone|iPod/.test(navigator.userAgent)) return;
  if (window.navigator.standalone) return; // 已安装

  var banner = document.createElement('div');
  banner.id = 'ios-pwa-banner';
  banner.innerHTML = [
    '<div style="display:flex;align-items:center;justify-content:space-between;padding:10px 16px;background:#1a1b26;border-top:2px solid #2ac3de;color:#a9b1d6;font-size:14px;font-family:-apple-system,sans-serif">',
      '<span>📱 添加到主屏幕使用</span>',
      '<span style="display:flex;align-items:center;gap:4px">',
        '<span style="font-size:12px;color:#565f89">分享</span>',
        '<span style="font-size:18px">↗</span>',
        '<span style="font-size:12px;color:#565f89">→</span>',
        '<span style="background:#2ac3de;color:#1a1b26;padding:2px 8px;border-radius:4px;font-weight:600">添加到主屏幕</span>',
      '</span>',
      '<button onclick="this.parentElement.parentElement.remove()" style="background:none;border:none;color:#565f89;cursor:pointer;font-size:18px">✕</button>',
    '</div>'
  ].join('');
  banner.style.cssText = 'position:fixed;bottom:0;left:0;right:0;z-index:9999';

  // 延迟显示，给用户先浏览内容的时间
  setTimeout(function() { document.body.appendChild(banner); }, 5000);
  banner.addEventListener('click', function() { this.remove(); });
})();

// Service Worker 注册
if ('serviceWorker' in navigator) {
  window.addEventListener('load', function() {
    navigator.serviceWorker.register('./sw.js').catch(function(err) {
      console.warn('SW registration failed:', err);
    });
  });
}
</script>
```

### 1.4 PWA 图标生成脚本

```bash
#!/usr/bin/env bash
# scripts/generate-pwa-icons.sh
# 从源图片生成所有 PWA 所需尺寸的图标

set -euo pipefail

SOURCE_ICON="${1:-icon-source.png}"
OUTPUT_DIR="${2:-webui/public}"

if [ ! -f "$SOURCE_ICON" ]; then
  echo "❌ 源图片不存在: $SOURCE_ICON"
  echo "用法: $0 <源图片路径> [输出目录]"
  echo "需要安装 ImageMagick: brew install imagemagick"
  exit 1
fi

if ! command -v convert &> /dev/null; then
  echo "❌ 需要 ImageMagick: brew install imagemagick"
  exit 1
fi

echo "🔧 生成 PWA 图标..."
SIZES=(64 192 512)
for size in "${SIZES[@]}"; do
  convert "$SOURCE_ICON" -resize "${size}x${size}" \
    "$OUTPUT_DIR/pwa-icon-${size}.png"
  echo "   ✅ ${size}x${size} → $OUTPUT_DIR/pwa-icon-${size}.png"
done

# 生成 iOS 启动图（可选）
convert "$SOURCE_ICON" -resize 2048x2048 \
  "$OUTPUT_DIR/splash-iphone-14.png"
echo "   ✅ iOS splash → $OUTPUT_DIR/splash-iphone-14.png"

echo "🎉 全部完成！"
```

### 1.5 手机端使用流程

**iPhone / iPad Safari：**
```
1. 打开 WebUI 地址（如 https://你的域名.com）
2. 点击底部「分享」按钮 ↗
3. 向下滑动，点击「添加到主屏幕」
4. 确认名称「AtomCode」，点击「添加」
5. 桌面出现图标，点击后以全屏模式打开 ✅
```

**Android Chrome：**
```
1. 打开 WebUI 地址
2. 点击右上角三点菜单 ☰
3. 点击「安装应用」或「添加到主屏幕」
4. 点击「安装」
5. 像原生 APP 一样使用 ✅
```

---

## 场景二：WebUI 公网安全映射

### 2.1 方案对比

| 方案 | 难度 | 成本 | 安全等级 | 推荐场景 |
|------|------|------|---------|---------|
| 🌐 Cloudflare Tunnel | ⭐ 低 | 免费 | ⭐⭐⭐⭐⭐ | 生产环境首选 |
| 🔧 frp 自建 | ⭐⭐⭐ 中 | VPS 月费 | ⭐⭐⭐⭐ | 自有服务器 |
| 🚀 Tailscale Funnel | ⭐ 极低 | 免费(≤3用户) | ⭐⭐⭐⭐⭐ | 个人使用 |
| 🌀 Ngrok | ⭐ 低 | 免费(限速) | ⭐⭐⭐ | 临时调试 |

### 2.2 Cloudflare Tunnel（推荐 • 含手机验证码 + QR 认证）

#### 一键安装脚本

```bash
#!/usr/bin/env bash
# security/cloudflare-tunnel.sh — 完整自动化部署
set -euo pipefail

DOMAIN="${1:-}"
TUNNEL_NAME="atomcode-webui"
LOCAL_PORT="${LOCAL_PORT:-8080}"

if [ -z "$DOMAIN" ]; then
  echo "用法: $0 <你的域名>"
  echo "示例: $0 atomcode.example.com"
  exit 1
fi

echo "🔧 Cloudflare Tunnel 一键部署"
echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"

# 步骤 1: 安装 cloudflared
if ! command -v cloudflared &> /dev/null; then
  echo "📦 安装 cloudflared..."
  if [[ "$OSTYPE" == "darwin"* ]]; then
    brew install cloudflare/cloudflare/cloudflared
  elif [[ "$OSTYPE" == "linux-gnu"* ]]; then
    curl -fsSL https://github.com/cloudflare/cloudflared/releases/latest/download/cloudflared-linux-amd64 -o /tmp/cloudflared
    sudo mv /tmp/cloudflared /usr/local/bin/ && sudo chmod +x /usr/local/bin/cloudflared
  else
    echo "❌ 不支持的操作系统: $OSTYPE"
    echo "请手动安装: https://developers.cloudflare.com/cloudflare-one/connections/connect-networks/downloads/"
    exit 1
  fi
fi

# 步骤 2: 登录（打开浏览器）
echo "🔑 正在打开浏览器进行 Cloudflare 登录..."
cloudflared tunnel login
echo "   ✅ 登录成功"

# 步骤 3: 创建隧道
echo "🔄 创建隧道: $TUNNEL_NAME"
cloudflared tunnel create "$TUNNEL_NAME" || echo "   ⚠️ 隧道可能已存在，继续..."

# 步骤 4: 配置 DNS
echo "🌐 配置域名: $DOMAIN"
cloudflared tunnel route dns "$TUNNEL_NAME" "$DOMAIN"

# 步骤 5: 创建配置文件
CRED_FILE=$(ls -t ~/.cloudflared/*.json 2>/dev/null | head -1)
if [ -z "$CRED_FILE" ]; then
  echo "❌ 未找到认证文件，请确认登录成功"
  exit 1
fi

mkdir -p ~/.cloudflared
cat > ~/.cloudflared/config.yml << EOF
tunnel: ${TUNNEL_NAME}
credentials-file: ${CRED_FILE}
ingress:
  - hostname: ${DOMAIN}
    service: http://localhost:${LOCAL_PORT}
  - service: http_status:404
EOF
echo "   ✅ 配置文件已生成: ~/.cloudflared/config.yml"

# 步骤 6: 安装为系统服务
echo "⚙️  安装为系统服务..."
cloudflared service install
echo "   ✅ 服务已安装"

# 步骤 7: 启动
echo "🚀 启动隧道..."
cloudflared tunnel run "$TUNNEL_NAME" &
echo "   ✅ 隧道运行中"

echo ""
echo "🎉 部署完成！"
echo "   访问地址: https://${DOMAIN}"
echo "   本地端口: http://localhost:${LOCAL_PORT}"
echo ""
echo "下一步: 配置 Cloudflare Access 添加安全认证"
echo "   → Cloudflare Dashboard > Zero Trust > Access > Applications"
echo "   → 添加自托管应用: ${DOMAIN}"
echo "   → 策略: 手机验证码 / 邮件 OTP / 社交登录"
