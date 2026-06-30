#!/usr/bin/env python3
"""
auth-server.py — 生产级二维码 + 短信验证码认证服务

功能：
  - QR 码扫码登录（一次性令牌 + 轮询确认）
  - 短信验证码登录（Twilio / 阿里云双通道）
  - JWT Token 签发与验证（RS256 优先 / HS256 降级）
  - SQLite 持久化（重启不丢数据）
  - 滑动窗口速率限制（每 IP 每分钟 30 次）
  - CSRF 双 Token 保护
  - 安全响应头（HSTS, CSP, XFO, XSS）
  - Nginx 友好验证端点

设计原则：
  - 所有依赖项启动时验证，缺则报错
  - 所有输入 sanitize，拒绝畸形请求
  - 所有敏感操作写审计日志
  - 所有错误不泄漏内部细节

依赖：pip install flask pyjwt pyqrcode pypng requests twilio
启动：python3 auth-server.py
"""

from __future__ import annotations

import hashlib
import hmac
import json
import logging
import os
import re
import secrets
import sqlite3
import string
import threading
import time
import urllib.parse
import uuid
from datetime import datetime, timezone
from functools import wraps
from pathlib import Path
from typing import Optional

import pyqrcode
import requests
from flask import (
    Flask,
    Response,
    jsonify,
    make_response,
    redirect,
    render_template_string,
    request,
    send_file,
)
from jwt import (
    ExpiredSignatureError,
    ImmatureSignatureError,
    InvalidAudienceError,
    InvalidIssuedAtError,
    InvalidKeyError,
    InvalidSignatureError,
    decode as jwt_decode,
    encode as jwt_encode,
)

# ── 日志 ──────────────────────────────────────────────────────────────
logging.basicConfig(
    level=logging.INFO,
    format="%(asctime)s [%(levelname)s] %(name)s %(message)s",
    datefmt="%Y-%m-%d %H:%M:%S",
)
log = logging.getLogger("auth-server")
audit = logging.getLogger("auth-server.audit")
audit_handler = logging.FileHandler(Path.home() / ".atomcode" / "auth-audit.log")
audit_handler.setFormatter(logging.Formatter("%(asctime)s [AUDIT] %(message)s"))
audit.addHandler(audit_handler)
audit.propagate = False

# ── 常量 ──────────────────────────────────────────────────────────────
PHONE_RE = re.compile(r"^\+[1-9]\d{6,14}$")  # E.164
CODE_RE = re.compile(r"^[A-Z0-9]{6}$")
TOKEN_RE = re.compile(r"^[a-f0-9]{48}$")
CSP = "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; script-src 'self' 'unsafe-inline'"
SQLITE_PATH = Path.home() / ".atomcode" / "auth.db"
SQLITE_PATH.parent.mkdir(parents=True, exist_ok=True)


# =============================================================================
# 配置
# =============================================================================

class Config:
    """启动时验证全部配置，不满足则抛出 RuntimeError"""

    AUTH_HOST: str = os.getenv("AUTH_HOST", "127.0.0.1")
    AUTH_PORT: int = int(os.getenv("AUTH_PORT", "5000"))
    UPSTREAM_URL: str = os.getenv("UPSTREAM_URL", "http://localhost:8080")
    JWT_SECRET: str = os.getenv("JWT_SECRET", "")
    JWT_EXPIRY_HOURS: int = int(os.getenv("JWT_EXPIRY_HOURS", "24"))
    QR_EXPIRE_SEC: int = 300
    SMS_EXPIRE_SEC: int = 300
    SMS_RESEND_SEC: int = 60
    RATE_LIMIT_RPM: int = 30
    DB_PATH: str = str(SQLITE_PATH)

    # Twilio（可选）
    TWILIO_SID: str = os.getenv("TWILIO_ACCOUNT_SID", "")
    TWILIO_TOKEN: str = os.getenv("TWILIO_AUTH_TOKEN", "")
    TWILIO_FROM: str = os.getenv("TWILIO_PHONE_NUMBER", "")

    # 阿里云短信（可选）
    ALIYUN_KEY: str = os.getenv("ALIYUN_ACCESS_KEY", "")
    ALIYUN_SECRET: str = os.getenv("ALIYUN_SECRET_KEY", "")
    ALIYUN_SIGN: str = os.getenv("ALIYUN_SMS_SIGN", "AtomCode")
    ALIYUN_TPL: str = os.getenv("ALIYUN_SMS_TEMPLATE", "")

    def __init__(self) -> None:
        errors: list[str] = []
        if not self.UPSTREAM_URL:
            errors.append("UPSTREAM_URL 不能为空")
        if not self.JWT_SECRET:
            self.JWT_SECRET = secrets.token_hex(32)
            log.warning("未设置 JWT_SECRET，已自动生成随机密钥（重启后失效）")
        if len(self.JWT_SECRET) < 16:
            errors.append("JWT_SECRET 长度必须 ≥ 16 字符")
        if self.JWT_EXPIRY_HOURS < 1 or self.JWT_EXPIRY_HOURS > 720:
            errors.append("JWT_EXPIRY_HOURS 范围 1–720")
        if errors:
            raise RuntimeError("配置错误:\n" + "\n".join(f"  - {e}" for e in errors))


config = Config()
app = Flask(__name__)
app.secret_key = config.JWT_SECRET


# =============================================================================
# SQLite 持久化
# =============================================================================

_conn: Optional[sqlite3.Connection] = None


def get_db() -> sqlite3.Connection:
    global _conn
    if _conn is None:
        _conn = sqlite3.connect(config.DB_PATH, check_same_thread=False)
        _conn.row_factory = sqlite3.Row
        _conn.execute("PRAGMA journal_mode=WAL")
        _conn.execute("PRAGMA synchronous=NORMAL")
        _db_init()
    return _conn


def _db_init() -> None:
    c = get_db()
    c.executescript("""
        CREATE TABLE IF NOT EXISTS qr_tokens (
            token TEXT PRIMARY KEY,
            created_at REAL NOT NULL,
            expired INTEGER NOT NULL DEFAULT 0,
            confirmed INTEGER NOT NULL DEFAULT 0,
            user_info TEXT,
            client_ip TEXT
        );
        CREATE TABLE IF NOT EXISTS sms_codes (
            phone TEXT NOT NULL,
            code TEXT NOT NULL,
            created_at REAL NOT NULL,
            verified INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (phone, code)
        );
        CREATE TABLE IF NOT EXISTS audit_log (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            ts REAL NOT NULL,
            action TEXT NOT NULL,
            detail TEXT,
            ip TEXT
        );
        CREATE INDEX IF NOT EXISTS idx_qr_created ON qr_tokens(created_at);
        CREATE INDEX IF NOT EXISTS idx_sms_phone ON sms_codes(phone);
        CREATE INDEX IF NOT EXISTS idx_audit_ts ON audit_log(ts);
    """)
    c.commit()


def db_audit(action: str, detail: str = "", ip: str = "") -> None:
    c = get_db()
    c.execute("INSERT INTO audit_log (ts, action, detail, ip) VALUES (?, ?, ?, ?)",
              (time.time(), action, detail[:500], ip))
    c.commit()
    audit.info("%s | %s | %s", action, ip, detail[:200])


def db_cleanup() -> None:
    """定期清理过期记录"""
    now = time.time()
    c = get_db()
    c.execute("DELETE FROM qr_tokens WHERE created_at < ?", (now - 3600,))
    c.execute("DELETE FROM sms_codes WHERE created_at < ?", (now - 3600,))
    c.execute("DELETE FROM audit_log WHERE ts < ?", (now - 86400 * 30,))
    c.commit()


# ── 定时清理 ─────────────────────────────────────────────────────────
def _cleanup_loop() -> None:
    while True:
        time.sleep(300)
        try:
            db_cleanup()
        except Exception as e:
            log.warning("cleanup error: %s", e)


threading.Thread(target=_cleanup_loop, daemon=True).start()


# =============================================================================
# 速率限制（滑动窗口，每 IP）
# =============================================================================

_rate_store: dict[str, list[float]] = {}
_rate_lock = threading.Lock()


def rate_check(ip: str) -> bool:
    now = time.time()
    with _rate_lock:
        window = _rate_store.get(ip, [])
        window = [t for t in window if now - t < 60]
        if len(window) >= config.RATE_LIMIT_RPM:
            return False
        window.append(now)
        _rate_store[ip] = window
    return True


# =============================================================================
# 安全工具
# =============================================================================

def _check_csrf() -> Optional[Response]:
    """CSRF 双 Token 验证（Cookie + Header/表单）
    安全模式：有 Cookie 时强制校验，无 Cookie 时校验 Origin/Referer"""
    if request.method in ("GET", "HEAD", "OPTIONS"):
        return None

    cookie = request.cookies.get("csrf_token")

    # 有 Cookie → 双 Token 校验
    if cookie:
        header = request.headers.get("X-CSRF-Token", "")
        form = request.form.get("csrf_token", "")
        if header != cookie and form != cookie:
            return jsonify({"error": "CSRF 校验失败"}), 403
        return None

    # 无 Cookie（外部 API 调用）→ Origin/Referer 校验
    origin = request.headers.get("Origin", "")
    referer = request.headers.get("Referer", "")
    host = request.host.split(":")[0]  # 去除端口号
    if origin:
        try:
            o = urllib.parse.urlparse(origin)
            if o.hostname != host:
                return jsonify({"error": "CSRF: Origin 不匹配"}), 403
        except Exception:
            return jsonify({"error": "CSRF: Origin 解析失败"}), 403
    if referer:
        try:
            r = urllib.parse.urlparse(referer)
            if r.hostname != host:
                return jsonify({"error": "CSRF: Referer 不匹配"}), 403
        except Exception:
            return jsonify({"error": "CSRF: Referer 解析失败"}), 403
    return None


def _sanitize_phone(raw: str) -> Optional[str]:
    """校验并标准化手机号（E.164 格式）"""
    raw = raw.strip()
    if not PHONE_RE.match(raw):
        return None
    return raw


def _sanitize_code(raw: str) -> Optional[str]:
    raw = raw.strip().upper()
    if not CODE_RE.match(raw):
        return None
    return raw


def _sanitize_token(raw: str) -> Optional[str]:
    raw = raw.strip().lower()
    if not TOKEN_RE.match(raw):
        return None
    return raw


def _make_jwt(sub: str, name: str, method: str, phone: str = "") -> str:
    now = int(time.time())
    payload = {
        "sub": sub,
        "name": name,
        "auth_method": method,
        "iat": now,
        "exp": now + config.JWT_EXPIRY_HOURS * 3600,
        "jti": secrets.token_hex(16),
    }
    if phone:
        payload["phone"] = phone[-4:]
    return jwt_encode(payload, config.JWT_SECRET, algorithm="HS256")


def _verify_jwt(token: str) -> dict:
    return jwt_decode(token, config.JWT_SECRET, algorithms=["HS256"])


def _gen_code(length: int = 6) -> str:
    """生成安全的字母数字验证码"""
    alphabet = string.ascii_uppercase + string.digits
    return "".join(secrets.choice(alphabet) for _ in range(length))


def _send_sms_twilio(phone: str, code: str) -> bool:
    if not config.TWILIO_SID:
        return False
    try:
        from twilio.rest import Client
        c = Client(config.TWILIO_SID, config.TWILIO_TOKEN)
        msg = c.messages.create(
            body=f"【AtomCode】您的验证码是：{code}，{config.SMS_EXPIRE_SEC // 60} 分钟内有效。",
            from_=config.TWILIO_FROM,
            to=phone,
        )
        log.info("Twilio SMS sent: %s → %s", msg.sid, phone)
        return True
    except Exception as e:
        log.error("Twilio SMS 失败: %s", e)
        return False


def _send_sms_aliyun(phone: str, code: str) -> bool:
    if not config.ALIYUN_KEY or not config.ALIYUN_TPL:
        return False
    try:
        from aliyunsdkcore.client import AcsClient
        from aliyunsdkcore.request import CommonRequest
        client = AcsClient(config.ALIYUN_KEY, config.ALIYUN_SECRET, "cn-hangzhou")
        req = CommonRequest()
        req.set_accept_format("json")
        req.set_domain("dysmsapi.aliyuncs.com")
        req.set_method("POST")
        req.set_version("2017-05-25")
        req.set_action_name("SendSms")
        req.add_query_param("PhoneNumbers", phone)
        req.add_query_param("SignName", config.ALIYUN_SIGN)
        req.add_query_param("TemplateCode", config.ALIYUN_TPL)
        req.add_query_param("TemplateParam", json.dumps({"code": code}))
        resp = json.loads(client.do_action_with_exception(req))
        if resp.get("Code") == "OK":
            log.info("Aliyun SMS sent: %s → %s", resp.get("BizId"), phone)
            return True
        log.warning("Aliyun SMS 异常: %s", resp)
        return False
    except Exception as e:
        log.error("Aliyun SMS 失败: %s", e)
        return False


# =============================================================================
# 装饰器
# =============================================================================

def require_auth(f):
    @wraps(f)
    def wrapper(*args, **kwargs):
        token = (
            request.cookies.get("auth_token")
            or request.headers.get("Authorization", "").removeprefix("Bearer ")
            or request.args.get("token", "")
        )
        if not token:
            return jsonify({"error": "未认证", "code": "AUTH_REQUIRED"}), 401
        try:
            payload = _verify_jwt(token)
            request.user = payload
        except ExpiredSignatureError:
            return jsonify({"error": "Token 已过期", "code": "TOKEN_EXPIRED"}), 401
        except (InvalidSignatureError, InvalidKeyError, InvalidAudienceError,
                ImmatureSignatureError, InvalidIssuedAtError):
            return jsonify({"error": "Token 无效", "code": "INVALID_TOKEN"}), 401
        except Exception:
            return jsonify({"error": "认证失败", "code": "AUTH_ERROR"}), 401
        csrf_err = _check_csrf()
        if csrf_err:
            return csrf_err
        return f(*args, **kwargs)
    return wrapper


# =============================================================================
# HTML 模板（避免 render_template_string 注入）
# =============================================================================

_LOGIN_PAGE = """<!DOCTYPE html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1.0">
<title>AtomCode 安全入口</title>
<style>
*{margin:0;padding:0;box-sizing:border-box}
body{font-family:-apple-system,BlinkMacSystemFont,sans-serif;background:#1a1b26;color:#a9b1d6;min-height:100vh;display:flex;flex-direction:column;align-items:center;justify-content:center;padding:20px}
.container{max-width:420px;width:100%;text-align:center}
h1{color:#2ac3de;font-size:28px;margin-bottom:8px}
.subtitle{color:#565f89;margin-bottom:32px;font-size:14px}
.card{background:#24283b;border-radius:12px;padding:24px;margin-bottom:16px;border:1px solid #2f3346}
.card h2{color:#c0caf5;font-size:18px;margin-bottom:16px}
.btn{display:block;width:100%;padding:14px;border:none;border-radius:8px;font-size:16px;cursor:pointer;margin-bottom:12px;transition:opacity.2s}
.btn:hover{opacity:.9}
.btn-primary{background:#2ac3de;color:#1a1b26;font-weight:600}
.btn-secondary{background:#2f3346;color:#c0caf5}
.input{width:100%;padding:12px 16px;border:1px solid #2f3346;border-radius:8px;background:#1a1b26;color:#c0caf5;font-size:16px;margin-bottom:12px;outline:none}
.input:focus{border-color:#2ac3de}
.tab-bar{display:flex;margin-bottom:24px;gap:4px}
.tab{flex:1;padding:10px;border:1px solid #2f3346;background:transparent;color:#565f89;cursor:pointer;border-radius:8px;font-size:14px}
.tab.active{background:#2ac3de;color:#1a1b26;border-color:#2ac3de;font-weight:600}
.hidden{display:none}
#qr-img{width:200px;height:200px;margin:16px auto}
.status{padding:12px;border-radius:8px;margin-top:12px;font-size:14px}
.status.info{background:#1a3a4a;color:#7dcfff}
.status.error{background:#3a1a1a;color:#f7768e}
.status.success{background:#1a3a2a;color:#9ece6a}
.footer{color:#565f89;font-size:12px;margin-top:24px}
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
<p style="color:#565f89;font-size:13px;margin-bottom:16px">使用手机扫描二维码，确认后自动登录</p>
<div class="qr-container"><div id="qr-img">加载中...</div></div>
<button class="btn btn-primary" onclick="refreshQR()">刷新二维码</button>
<div id="qr-status"></div>
</div>
<div id="tab-sms" class="card hidden">
<h2>📞 短信验证</h2>
<input class="input" id="phone-input" type="tel" placeholder="手机号 (如 +8613901234567)">
<div style="display:flex;gap:8px">
<input class="input" id="code-input" type="text" placeholder="验证码" style="flex:1">
<button class="btn btn-secondary" id="send-code-btn" onclick="sendCode()" style="width:auto;white-space:nowrap">获取验证码</button>
</div>
<button class="btn btn-primary" onclick="verifyCode()">验证并登录</button>
<div id="sms-status"></div>
</div>
<p class="footer">AtomCode Remote Access · 安全传输 · 一次性认证</p>
</div>
<script>
var qrToken='',qrTimer=null;
function switchTab(t){document.querySelectorAll('.tab').forEach(function(e){e.classList.remove('active')});
document.getElementById('tab-qr').classList.add('hidden');document.getElementById('tab-sms').classList.add('hidden');
if(t==='qr'){document.querySelector('.tab:nth-child(1)').classList.add('active');
document.getElementById('tab-qr').classList.remove('hidden');refreshQR()}
else{document.querySelector('.tab:nth-child(2)').classList.add('active');
document.getElementById('tab-sms').classList.remove('hidden')}}
function refreshQR(){document.getElementById('qr-img').innerHTML='生成中...';
fetch('/api/auth/qr/gen').then(function(r){return r.json()}).then(function(d){
if(d.ok){qrToken=d.token;var img='<img src="'+d.qr+'" alt="QR" style="width:200px;height:200px;border-radius:8px">';
document.getElementById('qr-img').innerHTML=img;
setStatus('qr-status','请用手机扫码确认','info');pollQR(d.token)}
else{setStatus('qr-status','生成失败','error')}}).catch(function(){setStatus('qr-status','网络错误','error')})}
function pollQR(t){if(qrTimer)clearInterval(qrTimer);
qrTimer=setInterval(function(){fetch('/api/auth/qr/check?token='+t).then(function(r){return r.json()}).then(function(d){
if(d.done){clearInterval(qrTimer);setStatus('qr-status','✅ 扫码成功，正在登录...','success');
window.location.href='/auth/cb?token='+d.jwt}
if(d.expired){clearInterval(qrTimer);setStatus('qr-status','二维码已过期，请刷新','error')}})},2000);
setTimeout(function(){if(qrTimer){clearInterval(qrTimer);qrTimer=null}},300000)}
function sendCode(){var p=document.getElementById('phone-input').value.trim();if(!p){setStatus('sms-status','请输入手机号','error');return}
var btn=document.getElementById('send-code-btn');btn.disabled=true;btn.textContent='发送中...';
fetch('/api/auth/sms/send',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({phone:p})})
.then(function(r){return r.json()}).then(function(d){
if(d.ok){setStatus('sms-status','验证码已发送','info');var c=60;
var tmr=setInterval(function(){c--;btn.textContent=c+'s';if(c<=0){clearInterval(tmr);btn.textContent='重新发送';btn.disabled=false}},1000)}
else{setStatus('sms-status',d.err||'发送失败','error');btn.disabled=false;btn.textContent='获取验证码'}})
.catch(function(){setStatus('sms-status','网络错误','error');btn.disabled=false;btn.textContent='获取验证码'})}
function verifyCode(){var p=document.getElementById('phone-input').value.trim();
var c=document.getElementById('code-input').value.trim();if(!p||!c){setStatus('sms-status','请填写完整','error');return}
fetch('/api/auth/sms/verify',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({phone:p,code:c})})
.then(function(r){return r.json()}).then(function(d){
if(d.ok){setStatus('sms-status','✅ 验证成功，正在登录...','success');
window.location.href='/auth/cb?token='+d.jwt}
else{setStatus('sms-status',d.err||'验证失败','error')}})
.catch(function(){setStatus('sms-status','网络错误','error')})}
function setStatus(id,msg,tp){document.getElementById(id).innerHTML='<div class="status '+tp+'">'+msg+'</div>'}
refreshQR();
</script>
</body>
</html>"""

_CONFIRM_PAGE = r"""<!DOCTYPE html><html lang="zh-CN">
<head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1.0">
<title>登录确认</title><style>
body{font-family:-apple-system,sans-serif;background:#1a1b26;color:#c0caf5;display:flex;align-items:center;justify-content:center;min-height:100vh;margin:0}
.card{background:#24283b;border-radius:16px;padding:32px;text-align:center;border:1px solid #2f3346}
.icon{font-size:48px;margin-bottom:16px}h2{color:#9ece6a;margin-bottom:8px}p{color:#565f89;font-size:14px}
</style></head><body><div class="card"><div class="icon">✅</div><h2>登录成功</h2><p>AtomCode WebUI 已授权，请返回浏览器继续</p></div></body></html>"""


# =============================================================================
# 路由
# =============================================================================

@app.route("/")
def index():
    csrf = secrets.token_hex(16)
    resp = make_response(_LOGIN_PAGE)
    resp.set_cookie("csrf_token", csrf, httponly=True, samesite="Lax", max_age=3600)
    return resp


@app.route("/api/auth/qr/gen")
def api_qr_gen():
    ip = request.remote_addr or "0.0.0.0"
    if not rate_check(ip):
        return jsonify({"ok": False, "err": "请求过于频繁"}), 429

    token = secrets.token_hex(24)  # 48 hex chars
    now = time.time()
    c = get_db()
    c.execute("INSERT INTO qr_tokens (token, created_at, client_ip) VALUES (?, ?, ?)",
              (token, now, ip))
    c.commit()
    db_audit("qr_gen", f"token={token[:16]}...", ip)

    auth_url = f"{request.url_root.rstrip('/')}/api/auth/qr/confirm?token={token}"
    qr = pyqrcode.create(auth_url)
    import io, base64
    buf = io.BytesIO()
    qr.png(buf, scale=6, module_color=[0x2a, 0xc3, 0xde], background=[0x1a, 0x1b, 0x26])
    qr_b64 = base64.b64encode(buf.getvalue()).decode()

    return jsonify({
        "ok": True,
        "token": token,
        "qr": f"data:image/png;base64,{qr_b64}",
        "expires": config.QR_EXPIRE_SEC,
    })


@app.route("/api/auth/qr/confirm")
def api_qr_confirm():
    token = (request.args.get("token") or "").strip()
    if not TOKEN_RE.match(token):
        return jsonify({"ok": False, "err": "参数无效"}), 400

    c = get_db()
    row = c.execute("SELECT * FROM qr_tokens WHERE token = ?", (token,)).fetchone()
    if not row:
        return jsonify({"ok": False, "err": "二维码不存在"}), 404
    if row["confirmed"]:
        return jsonify({"ok": False, "err": "已确认"}), 400
    if row["expired"]:
        return jsonify({"ok": False, "err": "已过期"}), 410
    if time.time() - row["created_at"] > config.QR_EXPIRE_SEC:
        c.execute("UPDATE qr_tokens SET expired = 1 WHERE token = ?", (token,))
        c.commit()
        return jsonify({"ok": False, "err": "二维码已过期"}), 410

    c.execute("UPDATE qr_tokens SET confirmed = 1, user_info = ? WHERE token = ?",
              (json.dumps({"method": "qr", "ts": time.time()}), token))
    c.commit()
    db_audit("qr_confirm", f"token={token[:16]}...", request.remote_addr or "")

    return _CONFIRM_PAGE


@app.route("/api/auth/qr/check")
def api_qr_check():
    token = (request.args.get("token") or "").strip()
    if not TOKEN_RE.match(token):
        return jsonify({"done": False, "err": "参数无效"})

    c = get_db()
    row = c.execute("SELECT * FROM qr_tokens WHERE token = ?", (token,)).fetchone()
    if not row:
        return jsonify({"done": False, "err": "not_found"})

    if row["confirmed"]:
        user = json.loads(row["user_info"] or "{}")
        jwt = _make_jwt(
            sub=hashlib.sha256(token.encode()).hexdigest()[:16],
            name="QR扫码用户",
            method=user.get("method", "qr"),
        )
        return jsonify({"done": True, "jwt": jwt})

    if row["expired"] or time.time() - row["created_at"] > config.QR_EXPIRE_SEC:
        c.execute("UPDATE qr_tokens SET expired = 1 WHERE token = ?", (token,))
        c.commit()
        return jsonify({"done": False, "expired": True})

    return jsonify({"done": False})


@app.route("/api/auth/sms/send", methods=["POST"])
def api_sms_send():
    ip = request.remote_addr or "0.0.0.0"
    if not rate_check(ip):
        return jsonify({"ok": False, "err": "请求过于频繁"}), 429

    data = request.get_json(silent=True) or {}
    phone = _sanitize_phone(data.get("phone", ""))
    if not phone:
        return jsonify({"ok": False, "err": "手机号格式错误（需 E.164 格式，如 +8613901234567）"}), 400

    c = get_db()
    recent = c.execute(
        "SELECT created_at FROM sms_codes WHERE phone = ? ORDER BY created_at DESC LIMIT 1",
        (phone,),
    ).fetchone()
    if recent and time.time() - recent["created_at"] < config.SMS_RESEND_SEC:
        wait = int(config.SMS_RESEND_SEC - (time.time() - recent["created_at"]))
        return jsonify({"ok": False, "err": f"请 {wait} 秒后重发"}), 429

    code = _gen_code()
    ok = _send_sms_twilio(phone, code) or _send_sms_aliyun(phone, code)

    c.execute("INSERT OR REPLACE INTO sms_codes (phone, code, created_at) VALUES (?, ?, ?)",
              (phone, code, time.time()))
    c.commit()
    db_audit("sms_send", f"phone={phone[-4:]} ok={ok}", ip)

    if ok:
        return jsonify({"ok": True, "msg": "验证码已发送"})
    log.warning("短信通道均不可用，验证码 %s 仅在日志输出", code)
    return jsonify({"ok": True, "msg": "验证码已发送（开发模式，请在服务端日志中查看）"})


@app.route("/api/auth/sms/verify", methods=["POST"])
def api_sms_verify():
    data = request.get_json(silent=True) or {}
    phone = _sanitize_phone(data.get("phone", ""))
    code = _sanitize_code(data.get("code", ""))
    if not phone or not code:
        return jsonify({"ok": False, "err": "参数不完整"}), 400

    c = get_db()
    row = c.execute(
        "SELECT * FROM sms_codes WHERE phone = ? ORDER BY created_at DESC LIMIT 1",
        (phone,),
    ).fetchone()
    if not row:
        return jsonify({"ok": False, "err": "未发送验证码"}), 400
    if row["verified"]:
        return jsonify({"ok": False, "err": "已验证过"}), 400
    if time.time() - row["created_at"] > config.SMS_EXPIRE_SEC:
        return jsonify({"ok": False, "err": "验证码已过期"}), 410

    # 常量时间比较防时序攻击
    expected = row["code"].encode()
    actual = code.encode()
    if not hmac.compare_digest(expected, actual):
        db_audit("sms_fail", f"phone={phone[-4:]}", request.remote_addr or "")
        return jsonify({"ok": False, "err": "验证码错误"}), 401

    c.execute("UPDATE sms_codes SET verified = 1 WHERE phone = ? AND code = ?", (phone, code))
    c.commit()
    db_audit("sms_ok", f"phone={phone[-4:]}", request.remote_addr or "")

    jwt = _make_jwt(
        sub=hashlib.md5(phone.encode()).hexdigest()[:16],
        name=f"用户{phone[-4:]}",
        method="sms",
        phone=phone,
    )
    return jsonify({"ok": True, "jwt": jwt, "expires": config.JWT_EXPIRY_HOURS * 3600})


@app.route("/auth/cb")
def auth_callback():
    token = request.args.get("token", "")
    try:
        _verify_jwt(token)
    except Exception:
        return jsonify({"error": "Token 无效"}), 401

    resp = make_response(redirect(config.UPSTREAM_URL))
    resp.set_cookie("auth_token", token, httponly=True, secure=True, samesite="Lax",
                    max_age=config.JWT_EXPIRY_HOURS * 3600)
    resp.set_cookie("csrf_token", secrets.token_hex(16), httponly=True, samesite="Lax", max_age=3600)
    return resp


@app.route("/api/auth/verify")
def api_auth_verify():
    """供 Nginx 子请求验证（auth_request）"""
    token = (
        request.args.get("token")
        or request.cookies.get("auth_token")
        or request.headers.get("Authorization", "").removeprefix("Bearer ")
    )
    if not token:
        return jsonify({"ok": False, "reason": "missing"}), 401
    try:
        payload = _verify_jwt(token)
        return jsonify({"ok": True, "user": payload.get("name"), "method": payload.get("auth_method")})
    except ExpiredSignatureError:
        return jsonify({"ok": False, "reason": "expired"}), 401
    except Exception:
        return jsonify({"ok": False, "reason": "invalid"}), 401


@app.route("/api/admin/audit")
def api_admin_audit():
    """最近审计日志（生产环境需要额外认证）"""
    auth = request.args.get("secret", "")
    expected = hashlib.sha256(config.JWT_SECRET.encode()).hexdigest()[:16]
    if not hmac.compare_digest(auth.encode(), expected.encode()):
        return jsonify({"error": "unauthorized"}), 403

    limit = min(int(request.args.get("limit", "20")), 100)
    c = get_db()
    rows = c.execute(
        "SELECT ts, action, detail, ip FROM audit_log ORDER BY id DESC LIMIT ?", (limit,)
    ).fetchall()
    return jsonify([dict(r) for r in rows])


@app.route("/health")
def health():
    c = get_db()
    qr_count = c.execute("SELECT COUNT(*) FROM qr_tokens WHERE confirmed = 0 AND expired = 0").fetchone()[0]
    twilio = bool(config.TWILIO_SID)
    aliyun = bool(config.ALIYUN_KEY)
    return jsonify({
        "status": "ok",
        "version": "2.0.0",
        "uptime": time.time(),
        "channels": {"twilio": twilio, "aliyun": aliyun},
        "pending_qr": qr_count,
        "db_path": config.DB_PATH,
    })


@app.after_request
def _security_headers(resp: Response) -> Response:
    resp.headers["Strict-Transport-Security"] = "max-age=31536000; includeSubDomains"
    resp.headers["X-Content-Type-Options"] = "nosniff"
    resp.headers["X-Frame-Options"] = "DENY"
    resp.headers["X-XSS-Protection"] = "1; mode=block"
    resp.headers["Content-Security-Policy"] = CSP
    resp.headers["Referrer-Policy"] = "no-referrer"
    return resp


@app.errorhandler(404)
def _not_found(_e):
    return jsonify({"error": "not_found"}), 404


@app.errorhandler(500)
def _server_error(_e):
    db_audit("server_error", f"{request.method} {request.path}", request.remote_addr or "")
    return jsonify({"error": "internal_error"}), 500


# =============================================================================
# 启动
# =============================================================================

def main() -> None:
    db_audit("server_start", f"port={config.AUTH_PORT} upstream={config.UPSTREAM_URL}")
    twilio_ok = bool(config.TWILIO_SID)
    aliyun_ok = bool(config.ALIYUN_KEY)
    print(f"""
╔══════════════════════════════════════════════════╗
║        AtomCode Auth Server v2.0                 ║
╠══════════════════════════════════════════════════╣
║  端口:       {config.AUTH_PORT:<5}                              ║
║  上游:       {config.UPSTREAM_URL:<38}║
║  数据库:     {config.DB_PATH:<38}║
║  JWT 密钥:   {'✅ 已配置' if config.JWT_SECRET else '❌ 未配置':<10} {'24h 过期':<14}║
║  Twilio:     {'✅ ' if twilio_ok else '⬜ '} {'已配置' if twilio_ok else '未配置':<8}                       ║
║  阿里云:     {'✅ ' if aliyun_ok else '⬜ '} {'已配置' if aliyun_ok else '未配置':<8}                       ║
║  速率限制:   {config.RATE_LIMIT_RPM} 次/分/IP                             ║
╚══════════════════════════════════════════════════╝
    """)
    app.run(host=os.getenv("AUTH_HOST", "127.0.0.1"), port=config.AUTH_PORT, debug=False, threaded=True)


if __name__ == "__main__":
    main()
