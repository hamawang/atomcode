#!/usr/bin/env python3
"""
auth-server.py — 二维码登录 + 短信验证码认证服务器

功能：
  1. QR 码登录：生成一次性二维码，手机扫码确认后自动登录
  2. 短信验证码：通过 Twilio/阿里云发送手机验证码
  3. 会话管理：JWT Token 签发与验证
  4. 中间件：作为反向代理前置认证，保护 WebUI

依赖：
  pip install flask pyqrcode pypng pyjwt requests redis

启动：
  python3 auth-server.py
  # 默认监听 :5000，作为 WebUI 前置认证代理
"""

import os
import io
import json
import uuid
import hashlib
import base64
import time
import logging
from datetime import datetime, timedelta
from functools import wraps

import pyqrcode
import requests
from flask import (
    Flask, request, jsonify, redirect, send_file,
    render_template_string, make_response, session,
)
from jwt import encode as jwt_encode, decode as jwt_decode, ExpiredSignatureError

# ── 日志配置 ──────────────────────────────────────────────────────────
logging.basicConfig(
    level=logging.INFO,
    format="%(asctime)s [%(levelname)s] %(message)s",
    datefmt="%Y-%m-%d %H:%M:%S",
)
log = logging.getLogger("auth-server")

# ── 配置 ──────────────────────────────────────────────────────────────

class Config:
    """服务器配置 — 从环境变量加载，提供合理默认值"""
    # 服务端口
    AUTH_PORT = int(os.getenv("AUTH_PORT", "5000"))
    # 被保护的上游服务（WebUI）
    UPSTREAM_URL = os.getenv("UPSTREAM_URL", "http://localhost:8080")
    # JWT 密钥（生产环境请使用复杂密钥）
    JWT_SECRET = os.getenv("JWT_SECRET", "change-me-to-a-random-secret-" + str(uuid.uuid4()))
    JWT_ALGORITHM = "HS256"
    JWT_EXPIRY_HOURS = int(os.getenv("JWT_EXPIRY_HOURS", "24"))
    # Redis 可选（用于多实例部署和速率限制）
    REDIS_URL = os.getenv("REDIS_URL", "")

    # Twilio 短信（可选）
    TWILIO_ACCOUNT_SID = os.getenv("TWILIO_ACCOUNT_SID", "")
    TWILIO_AUTH_TOKEN = os.getenv("TWILIO_AUTH_TOKEN", "")
    TWILIO_PHONE_NUMBER = os.getenv("TWILIO_PHONE_NUMBER", "")

    # 阿里云短信（可选，国内用户替代 Twilio）
    ALIYUN_ACCESS_KEY = os.getenv("ALIYUN_ACCESS_KEY", "")
    ALIYUN_SECRET_KEY = os.getenv("ALIYUN_SECRET_KEY", "")
    ALIYUN_SMS_SIGN = os.getenv("ALIYUN_SMS_SIGN", "AtomCode")
    ALIYUN_SMS_TEMPLATE = os.getenv("ALIYUN_SMS_TEMPLATE", "SMS_000000")

    # 速率限制
    QR_CODE_EXPIRE_SECONDS = 300   # 二维码 5 分钟过期
    SMS_CODE_EXPIRE_SECONDS = 300   # 验证码 5 分钟过期
    SMS_RESEND_INTERVAL = 60        # 短信重发间隔 60 秒
    MAX_REQUESTS_PER_MINUTE = 30    # 每分钟最大请求数


config = Config()
app = Flask(__name__)
app.secret_key = config.JWT_SECRET
app.config["SESSION_TYPE"] = "filesystem"

# ── 内存存储（生产环境请替换为 Redis） ──────────────────────────────
# 二维码令牌存储: { token: { created_at, confirmed, user_info, ... } }
qr_codes = {}
# 短信验证码存储: { phone: { code, created_at, verified } }
sms_codes = {}
# 速率限制: { ip: [timestamps] }
rate_limits = {}

# ── 工具函数 ──────────────────────────────────────────────────────────

def generate_token(length=32):
    """生成安全随机令牌"""
    return hashlib.sha256(f"{uuid.uuid4()}{time.time()}{os.urandom(16)}".encode()).hexdigest()[:length]


def create_jwt(user_info: dict) -> str:
    """签发 JWT Token"""
    payload = {
        "sub": user_info.get("id", str(uuid.uuid4())),
        "name": user_info.get("name", "anonymous"),
        "iat": int(time.time()),
        "exp": int(time.time()) + config.JWT_EXPIRY_HOURS * 3600,
        "jti": str(uuid.uuid4()),
    }
    return jwt_encode(payload, config.JWT_SECRET, algorithm=config.JWT_ALGORITHM)


def verify_jwt(token: str) -> dict:
    """验证 JWT Token，返回 payload 或抛出异常"""
    return jwt_decode(token, config.JWT_SECRET, algorithms=[config.JWT_ALGORITHM])


def rate_limit_check(ip: str) -> bool:
    """检查速率限制，返回 True 表示允许通过"""
    now = time.time()
    if ip not in rate_limits:
        rate_limits[ip] = []
    # 清理一分钟前的记录
    rate_limits[ip] = [t for t in rate_limits[ip] if now - t < 60]
    if len(rate_limits[ip]) >= config.MAX_REQUESTS_PER_MINUTE:
        return False
    rate_limits[ip].append(now)
    return True


def send_sms_twilio(phone: str, code: str) -> bool:
    """通过 Twilio 发送短信验证码"""
    if not config.TWILIO_ACCOUNT_SID:
        log.warning("Twilio 未配置，短信发送跳过")
        return False
    try:
        from twilio.rest import Client
        client = Client(config.TWILIO_ACCOUNT_SID, config.TWILIO_AUTH_TOKEN)
        message = client.messages.create(
            body=f"您的 AtomCode 验证码是：{code}，5分钟内有效。",
            from_=config.TWILIO_PHONE_NUMBER,
            to=phone,
        )
        log.info(f"SMS sent to {phone}: {message.sid}")
        return True
    except Exception as e:
        log.error(f"Twilio SMS failed: {e}")
        return False


def send_sms_aliyun(phone: str, code: str) -> bool:
    """通过阿里云短信发送验证码"""
    if not config.ALIYUN_ACCESS_KEY:
        log.warning("阿里云短信未配置")
        return False
    try:
        from aliyunsdkcore.client import AcsClient
        from aliyunsdkcore.request import CommonRequest
        client = AcsClient(config.ALIYUN_ACCESS_KEY, config.ALIYUN_SECRET_KEY, "cn-hangzhou")
        request = CommonRequest()
        request.set_accept_format("json")
        request.set_domain("dysmsapi.aliyuncs.com")
        request.set_method("POST")
        request.set_version("2017-05-25")
        request.set_action_name("SendSms")
        request.add_query_param("PhoneNumbers", phone)
        request.add_query_param("SignName", config.ALIYUN_SMS_SIGN)
        request.add_query_param("TemplateCode", config.ALIYUN_SMS_TEMPLATE)
        request.add_query_param("TemplateParam", json.dumps({"code": code}))
        response = client.do_action_with_exception(request)
        log.info(f"Aliyun SMS sent to {phone}: {response}")
        return True
    except Exception as e:
        log.error(f"Aliyun SMS failed: {e}")
        return False


def send_verification_code(phone: str) -> dict:
    """发送验证码到指定手机号"""
    # 检查重发间隔
    if phone in sms_codes:
        elapsed = time.time() - sms_codes[phone]["created_at"]
        if elapsed < config.SMS_RESEND_INTERVAL:
            wait = int(config.SMS_RESEND_INTERVAL - elapsed)
            return {"success": False, "error": f"请 {wait} 秒后重发", "wait": wait}

    code = str(os.urandom(3).hex())[:6].upper()  # 6 位字母数字验证码

    # 优先 Twilio，失败则尝试阿里云
    sent = send_sms_twilio(phone, code)
    if not sent:
        sent = send_sms_aliyun(phone, code)

    if not sent:
        # 开发模式：直接打印验证码
        log.warning(f"⚠️  开发模式 — 验证码 {code} 未实际发送（配置短信服务后生效）")
        log.warning(f"   手机号: {phone}")

    sms_codes[phone] = {
        "code": code,
        "created_at": time.time(),
        "verified": False,
        "phone": phone,
    }
    return {"success": True, "message": "验证码已发送", "dev_code": code if not sent else None}


def verify_sms_code(phone: str, code: str) -> bool:
    """验证短信验证码"""
    if phone not in sms_codes:
        return False
    record = sms_codes[phone]
    if time.time() - record["created_at"] > config.SMS_CODE_EXPIRE_SECONDS:
        del sms_codes[phone]
        return False
    if record["code"] != code.upper():
        return False
    record["verified"] = True
    return True


# ── 认证中间件 ─────────────────────────────────────────────────────────

def require_auth(f):
    """装饰器：需要有效 JWT Token 才能访问"""
    @wraps(f)
    def decorated(*args, **kwargs):
        token = None
        # 从 Cookie 获取
        token = request.cookies.get("auth_token")
        # 从 Authorization Header 获取
        if not token:
            auth_header = request.headers.get("Authorization", "")
            if auth_header.startswith("Bearer "):
                token = auth_header[7:]
        # 从 URL 参数获取（用于 QR 码扫码回调）
        if not token:
            token = request.args.get("token")

        if not token:
            return jsonify({"error": "未认证", "code": "AUTH_REQUIRED"}), 401

        try:
            payload = verify_jwt(token)
            request.user = payload
        except ExpiredSignatureError:
            return jsonify({"error": "Token 已过期", "code": "TOKEN_EXPIRED"}), 401
        except Exception as e:
            return jsonify({"error": f"Token 无效: {str(e)}", "code": "INVALID_TOKEN"}), 401

        return f(*args, **kwargs)
    return decorated


# ── API 路由 ──────────────────────────────────────────────────────────

@app.route("/")
def index():
    """认证门户首页"""
    return render_template_string("""
    <!DOCTYPE html>
    <html lang="zh-CN">
    <head>
      <meta charset="utf-8">
      <meta name="viewport" content="width=device-width, initial-scale=1.0">
      <title>AtomCode 安全入口</title>
      <style>
        * { margin: 0; padding: 0; box-sizing: border-box; }
        body { font-family: -apple-system, BlinkMacSystemFont, sans-serif;
               background: #1a1b26; color: #a9b1d6; min-height: 100vh;
               display: flex; flex-direction: column; align-items: center;
               justify-content: center; padding: 20px; }
        .container { max-width: 420px; width: 100%; text-align: center; }
        h1 { color: #2ac3de; font-size: 28px; margin-bottom: 8px; }
        .subtitle { color: #565f89; margin-bottom: 32px; font-size: 14px; }
        .card { background: #24283b; border-radius: 12px; padding: 24px;
                margin-bottom: 16px; border: 1px solid #2f3346; }
        .card h2 { color: #c0caf5; font-size: 18px; margin-bottom: 16px; }
        .btn { display: block; width: 100%; padding: 14px; border: none;
               border-radius: 8px; font-size: 16px; cursor: pointer;
               margin-bottom: 12px; transition: opacity 0.2s; }
        .btn:hover { opacity: 0.9; }
        .btn-primary { background: #2ac3de; color: #1a1b26; font-weight: 600; }
        .btn-secondary { background: #2f3346; color: #c0caf5; }
        .input { width: 100%; padding: 12px 16px; border: 1px solid #2f3346;
                 border-radius: 8px; background: #1a1b26; color: #c0caf5;
                 font-size: 16px; margin-bottom: 12px; }
        .input:focus { outline: none; border-color: #2ac3de; }
        .qr-container { display: flex; flex-direction: column;
                        align-items: center; gap: 12px; }
        .footer { color: #565f89; font-size: 12px; margin-top: 24px; }
        .tab-bar { display: flex; margin-bottom: 24px; gap: 4px; }
        .tab { flex: 1; padding: 10px; border: 1px solid #2f3346;
               background: transparent; color: #565f89; cursor: pointer;
               border-radius: 8px; font-size: 14px; }
        .tab.active { background: #2ac3de; color: #1a1b26;
                      border-color: #2ac3de; font-weight: 600; }
        .hidden { display: none; }
        #qr-img { width: 200px; height: 200px; margin: 16px auto; }
        .status { padding: 12px; border-radius: 8px; margin-top: 12px;
                  font-size: 14px; }
        .status.info { background: #1a3a4a; color: #7dcfff; }
        .status.error { background: #3a1a1a; color: #f7768e; }
        .status.success { background: #1a3a2a; color: #9ece6a; }
      </style>
    </head>
    <body>
      <div class="container">
        <h1>🔐 AtomCode</h1>
        <p class="subtitle">安全访问控制</p>

        <div class="tab-bar">
          <button class="tab active" onclick="switchTab('qr')">二维码登录</button>
          <button class="tab" onclick="switchTab('sms')">短信验证码</button>
        </div>

        <div id="tab-qr" class="card">
          <h2>📱 扫码登录</h2>
          <p style="color:#565f89;font-size:13px;margin-bottom:16px">
            使用手机扫描二维码，确认后自动登录
          </p>
          <div class="qr-container">
            <div id="qr-img">加载中...</div>
            <button class="btn btn-primary" onclick="refreshQR()">刷新二维码</button>
          </div>
          <div id="qr-status"></div>
        </div>

        <div id="tab-sms" class="card hidden">
          <h2>📞 短信验证</h2>
          <input class="input" id="phone-input" type="tel"
                 placeholder="手机号 (如 +8613901234567)" />
          <div style="display:flex;gap:8px">
            <input class="input" id="code-input" type="text"
                   placeholder="验证码" style="flex:1" />
            <button class="btn btn-secondary" id="send-code-btn"
                    onclick="sendCode()" style="width:auto;white-space:nowrap">
              获取验证码
            </button>
          </div>
          <button class="btn btn-primary" onclick="verifyCode()">验证并登录</button>
          <div id="sms-status"></div>
        </div>

        <p class="footer">AtomCode Remote Access · 安全传输 · 一次性认证</p>
      </div>

      <script>
        var qrToken = '';
        var qrTimer = null;

        function switchTab(tab) {
          document.querySelectorAll('.tab').forEach(t => t.classList.remove('active'));
          document.getElementById('tab-qr').classList.add('hidden');
          document.getElementById('tab-sms').classList.add('hidden');
          if (tab === 'qr') {
            document.querySelector('.tab:first-child').classList.add('active');
            document.getElementById('tab-qr').classList.remove('hidden');
            refreshQR();
          } else {
            document.querySelector('.tab:last-child').classList.add('active');
            document.getElementById('tab-sms').classList.remove('hidden');
          }
        }

        function refreshQR() {
          document.getElementById('qr-img').innerHTML = '生成中...';
          document.getElementById('qr-status').innerHTML = '';
          fetch('/api/auth/qr/generate').then(r => r.json()).then(data => {
            if (data.success) {
              qrToken = data.token;
              document.getElementById('qr-img').innerHTML =
                '<img src="' + data.qr_data_uri + '" alt="QR Code" style="width:200px;height:200px;border-radius:8px">';
              showStatus('qr-status', '请使用手机扫码确认', 'info');
              startPolling(data.token);
            }
          }).catch(e => {
            document.getElementById('qr-img').innerHTML = '生成失败';
          });
        }

        function startPolling(token) {
          if (qrTimer) clearInterval(qrTimer);
          qrTimer = setInterval(function() {
            fetch('/api/auth/qr/check?token=' + token).then(r => r.json()).then(data => {
              if (data.confirmed) {
                clearInterval(qrTimer);
                showStatus('qr-status', '✅ 扫码成功，正在登录...', 'success');
                window.location.href = '/auth/callback?token=' + data.jwt;
              }
            });
          }, 2000);
          // 超时停止轮询
          setTimeout(function() {
            if (qrTimer) { clearInterval(qrTimer); qrTimer = null; }
          }, 300000);
        }

        function sendCode() {
          var phone = document.getElementById('phone-input').value.trim();
          if (!phone) { showStatus('sms-status', '请输入手机号', 'error'); return; }
          var btn = document.getElementById('send-code-btn');
          btn.disabled = true;
          btn.textContent = '发送中...';
          fetch('/api/auth/sms/send', {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ phone: phone })
          }).then(r => r.json()).then(data => {
            if (data.success) {
              showStatus('sms-status', '验证码已发送', 'info');
              var countdown = 60;
              var timer = setInterval(function() {
                countdown--;
                btn.textContent = countdown + 's';
                if (countdown <= 0) {
                  clearInterval(timer);
                  btn.textContent = '重新发送';
                  btn.disabled = false;
                }
              }, 1000);
            } else {
              showStatus('sms-status', data.error || '发送失败', 'error');
              btn.disabled = false;
              btn.textContent = '获取验证码';
            }
          }).catch(function(e) {
            showStatus('sms-status', '网络错误', 'error');
            btn.disabled = false;
            btn.textContent = '获取验证码';
          });
        }

        function verifyCode() {
          var phone = document.getElementById('phone-input').value.trim();
          var code = document.getElementById('code-input').value.trim();
          if (!phone || !code) { showStatus('sms-status', '请填写完整', 'error'); return; }
          fetch('/api/auth/sms/verify', {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ phone: phone, code: code })
          }).then(r => r.json()).then(data => {
            if (data.success) {
              showStatus('sms-status', '✅ 验证成功，正在登录...', 'success');
              window.location.href = '/auth/callback?token=' + data.jwt;
            } else {
              showStatus('sms-status', data.error || '验证码错误', 'error');
            }
          }).catch(function(e) {
            showStatus('sms-status', '网络错误', 'error');
          });
        }

        function showStatus(id, msg, type) {
          var el = document.getElementById(id);
          el.innerHTML = '<div class="status ' + type + '">' + msg + '</div>';
        }

        // 自动加载二维码
        refreshQR();
      </script>
    </body>
    </html>
    """)


@app.route("/api/auth/qr/generate")
def api_generate_qr():
    """生成二维码登录令牌"""
    ip = request.remote_addr or "unknown"
    if not rate_limit_check(ip):
        return jsonify({"error": "请求过于频繁"}), 429

    token = generate_token(48)
    qr_codes[token] = {
        "created_at": time.time(),
        "confirmed": False,
        "user_info": None,
    }

    # 生成 QR 码内容（包含认证 URL）
    base_url = request.url_root.rstrip("/")
    auth_url = f"{base_url}/api/auth/qr/confirm?token={token}"
    qr = pyqrcode.create(auth_url)
    buffer = io.BytesIO()
    qr.png(buffer, scale=6, module_color=[0x2a, 0xc3, 0xde],
           background=[0x1a, 0x1b, 0x26])
    qr_data_uri = "data:image/png;base64," + base64.b64encode(buffer.getvalue()).decode()

    return jsonify({
        "success": True,
        "token": token,
        "auth_url": auth_url,
        "qr_data_uri": qr_data_uri,
        "expires_in": config.QR_CODE_EXPIRE_SECONDS,
    })


@app.route("/api/auth/qr/confirm")
def api_confirm_qr():
    """手机扫码确认二维码（用户扫描后调用）"""
    token = request.args.get("token", "")
    if token not in qr_codes:
        return jsonify({"error": "二维码无效或已过期"}), 404

    record = qr_codes[token]
    if time.time() - record["created_at"] > config.QR_CODE_EXPIRE_SECONDS:
        del qr_codes[token]
        return jsonify({"error": "二维码已过期，请刷新重试"}), 410

    # 确认登录（实际场景中此处可要求用户输入密码或生物认证）
    record["confirmed"] = True
    record["user_info"] = {
        "id": str(uuid.uuid4()),
        "name": "QR User",
        "method": "qr_code",
        "confirmed_at": datetime.utcnow().isoformat(),
    }

    return render_template_string("""
    <!DOCTYPE html><html lang="zh-CN">
    <head><meta charset="utf-8">
      <meta name="viewport" content="width=device-width,initial-scale=1.0">
      <title>登录确认</title>
      <style>
        body { font-family: -apple-system, sans-serif; background: #1a1b26;
               color: #c0caf5; display: flex; align-items: center;
               justify-content: center; min-height: 100vh; margin: 0; }
        .card { background: #24283b; border-radius: 16px; padding: 32px;
                text-align: center; border: 1px solid #2f3346; }
        .icon { font-size: 48px; margin-bottom: 16px; }
        h2 { color: #9ece6a; margin-bottom: 8px; }
        p { color: #565f89; font-size: 14px; }
      </style>
    </head>
    <body>
      <div class="card">
        <div class="icon">✅</div>
        <h2>登录成功</h2>
        <p>AtomCode WebUI 已授权，请返回浏览器继续</p>
      </div>
    </body></html>
    """)


@app.route("/api/auth/qr/check")
def api_check_qr():
    """轮询检查二维码是否已被扫码确认"""
    token = request.args.get("token", "")
    if token not in qr_codes:
        return jsonify({"confirmed": False, "error": "token无效"})

    record = qr_codes[token]
    if record["confirmed"]:
        jwt_token = create_jwt(record["user_info"])
        return jsonify({"confirmed": True, "jwt": jwt_token})

    if time.time() - record["created_at"] > config.QR_CODE_EXPIRE_SECONDS:
        del qr_codes[token]
        return jsonify({"confirmed": False, "expired": True})

    return jsonify({"confirmed": False})


@app.route("/api/auth/sms/send", methods=["POST"])
def api_send_sms():
    """发送短信验证码"""
    ip = request.remote_addr or "unknown"
    if not rate_limit_check(ip):
        return jsonify({"error": "请求过于频繁"}), 429

    data = request.get_json(silent=True) or {}
    phone = data.get("phone", "").strip()

    if not phone:
        return jsonify({"error": "请输入手机号"}), 400

    result = send_verification_code(phone)
    if result["success"]:
        return jsonify(result)
    return jsonify(result), 429 if "wait" in result else 500


@app.route("/api/auth/sms/verify", methods=["POST"])
def api_verify_sms():
    """验证短信验证码"""
    data = request.get_json(silent=True) or {}
    phone = data.get("phone", "").strip()
    code = data.get("code", "").strip()

    if not phone or not code:
        return jsonify({"error": "请填写完整"}), 400

    if verify_sms_code(phone, code):
        user_info = {
            "id": hashlib.md5(phone.encode()).hexdigest(),
            "name": f"User-{phone[-4:]}",
            "method": "sms",
            "phone": phone,
        }
        jwt_token = create_jwt(user_info)
        return jsonify({"success": True, "jwt": jwt_token, "expires_in": config.JWT_EXPIRY_HOURS * 3600})

    return jsonify({"error": "验证码错误或已过期"}), 401


@app.route("/auth/callback")
def auth_callback():
    """认证回调 — 设置 Cookie 并重定向到 WebUI"""
    token = request.args.get("token", "")
    if not token:
        return jsonify({"error": "缺少 Token"}), 400

    try:
        verify_jwt(token)  # 验证有效性
    except Exception as e:
        return jsonify({"error": f"Token 无效: {e}"}), 401

    response = make_response(redirect(config.UPSTREAM_URL))
    response.set_cookie(
        "auth_token", token,
        httponly=True,
        secure=True,
        samesite="Lax",
        max_age=config.JWT_EXPIRY_HOURS * 3600,
    )
    return response


@app.route("/api/auth/verify")
def api_verify():
    """验证当前请求的身份（供上游 Nginx/反向代理使用）"""
    token = request.args.get("token") or request.cookies.get("auth_token") or \
            request.headers.get("Authorization", "").replace("Bearer ", "")
    if not token:
        return jsonify({"authenticated": False}), 401

    try:
        payload = verify_jwt(token)
        return jsonify({
            "authenticated": True,
            "user": payload.get("name"),
            "method": payload.get("method", "unknown"),
            "expires_at": payload.get("exp"),
        })
    except ExpiredSignatureError:
        return jsonify({"authenticated": False, "reason": "expired"}), 401
    except Exception:
        return jsonify({"authenticated": False, "reason": "invalid"}), 401


@app.route("/health")
def health():
    """健康检查"""
    return jsonify({
        "status": "ok",
        "timestamp": datetime.utcnow().isoformat(),
        "version": "1.0.0",
        "qr_codes_active": len([t for t in qr_codes.values() if not t["confirmed"]]),
        "sms_codes_active": len(sms_codes),
    })


# ── 反向代理模式 ─────────────────────────────────────────────────────

@app.route("/proxy/<path:subpath>", methods=["GET", "POST", "PUT", "DELETE", "PATCH"])
@require_auth
def proxy_to_webui(subpath):
    """将认证后的请求代理到上游 WebUI"""
    upstream_url = f"{config.UPSTREAM_URL}/{subpath}"
    params = request.query_string.decode("utf-8") if request.query_string else ""

    try:
        if request.method == "GET":
            resp = requests.get(upstream_url, params=params, timeout=30)
        else:
            resp = requests.request(
                method=request.method,
                url=upstream_url,
                params=params,
                json=request.get_json(silent=True),
                data=request.get_data(),
                headers={"Content-Type": request.content_type} if request.content_type else {},
                timeout=30,
            )
        return (resp.content, resp.status_code, resp.headers.items())
    except requests.ConnectionError:
        return jsonify({"error": "WebUI 未启动", "code": "UPSTREAM_DOWN"}), 502


# ── 启动 ──────────────────────────────────────────────────────────────

if __name__ == "__main__":
    print(f"""
╔══════════════════════════════════════════════════╗
║        AtomCode Auth Server v1.0                 ║
╠══════════════════════════════════════════════════╣
║  认证方式: QR 码 / 短信验证码                     ║
║  监听端口: {config.AUTH_PORT:<5}                              ║
║  上游服务: {config.UPSTREAM_URL:<38}║
║  JWT 有效期: {config.JWT_EXPIRY_HOURS}h                               ║
╚══════════════════════════════════════════════════╝
    """)
    app.run(host="0.0.0.0", port=config.AUTH_PORT, debug=False, threaded=True)
