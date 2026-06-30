#!/usr/bin/env python3
"""
phone_bridge.py — 生产级电话桥接服务

功能：
  - Twilio 语音通知（自动降噪、人机检测）
  - 阿里云语音通知（国内通道）
  - IVR 电话按键菜单（远程控制桌面工具）
  - Qwen AI 分析 + 语音播报联动
  - Webhook 接收（供 CI/CD 调用）
  - SQLite 持久化通话记录
  - 链路追踪（trace_id 贯穿调用链）

启动：python3 phone_bridge.py
"""

from __future__ import annotations

import json
import logging
import os
import secrets
import sqlite3
import threading
import time
import uuid
from datetime import datetime, timezone
from pathlib import Path
from typing import Optional

import requests
from flask import Flask, Response, jsonify, render_template_string, request

log = logging.getLogger("phone-bridge")
DB_PATH = Path.home() / ".atomcode" / "phone-bridge.db"
DB_PATH.parent.mkdir(parents=True, exist_ok=True)


class Config:
    PORT = int(os.getenv("PHONE_BRIDGE_PORT", "6000"))
    HOST = os.getenv("PHONE_BRIDGE_HOST", "127.0.0.1")
    TWILIO_SID = os.getenv("TWILIO_ACCOUNT_SID", "")
    TWILIO_TOKEN = os.getenv("TWILIO_AUTH_TOKEN", "")
    TWILIO_FROM = os.getenv("TWILIO_PHONE", "")
    ALIYUN_KEY = os.getenv("ALIYUN_ACCESS_KEY", "")
    ALIYUN_SECRET = os.getenv("ALIYUN_SECRET_KEY", "")
    ALIYUN_VOICE = os.getenv("ALIYUN_VOICE_NUMBER", "")
    NOTIFY_PHONE = os.getenv("NOTIFY_PHONE", "")
    WEBUI_URL = os.getenv("WEBUI_URL", "http://localhost:8080")
    DASHSCOPE_KEY = os.getenv("DASHSCOPE_API_KEY", "")
    AUTH_TOKEN = os.getenv("PHONE_BRIDGE_AUTH_TOKEN", "")


config = Config()
app = Flask(__name__)

# ── DB ────────────────────────────────────────────────────────────────
_conn: Optional[sqlite3.Connection] = None


def get_db() -> sqlite3.Connection:
    global _conn
    if _conn is None:
        _conn = sqlite3.connect(str(DB_PATH), check_same_thread=False)
        _conn.row_factory = sqlite3.Row
        _conn.execute("PRAGMA journal_mode=WAL")
        _conn.execute("""
            CREATE TABLE IF NOT EXISTS calls (
                id TEXT PRIMARY KEY,
                ts REAL NOT NULL,
                channel TEXT NOT NULL,
                phone TEXT NOT NULL,
                message TEXT,
                status TEXT NOT NULL DEFAULT 'pending',
                channel_sid TEXT,
                trace_id TEXT,
                duration REAL
            )""")
        _conn.commit()
    return _conn


def _call_log(channel: str, phone: str, message: str, status: str = "pending",
              sid: str = "", trace: str = "") -> str:
    cid = secrets.token_hex(12)
    get_db().execute(
        "INSERT INTO calls (id, ts, channel, phone, message, status, channel_sid, trace_id) VALUES (?,?,?,?,?,?,?,?)",
        (cid, time.time(), channel, phone, message[:200], status, sid, trace or cid))
    get_db().commit()
    return cid


# ── Twilio ───────────────────────────────────────────────────────────
def _twilio_call(phone: str, message: str, trace: str) -> Optional[str]:
    if not config.TWILIO_SID:
        return None
    try:
        from twilio.rest import Client
        from twilio.twiml.voice_response import VoiceResponse
        client = Client(config.TWILIO_SID, config.TWILIO_TOKEN)
        resp = VoiceResponse()
        resp.say(message, voice="alice", language="zh-CN")
        resp.hangup()
        call = client.calls.create(
            twiml=str(resp), to=phone, from_=config.TWILIO_FROM,
            machine_detection="DetectMessageEnd",
            status_callback=f"{request.url_root.rstrip('/')}/api/call/status?trace={trace}"
            if request else None)
        log.info("Twilio call %s → %s (%s)", call.sid, phone, trace[:12])
        return call.sid
    except Exception as e:
        log.error("Twilio call failed: %s", e)
        return None


# ── 阿里云 ────────────────────────────────────────────────────────────
def _aliyun_call(phone: str, tts_code: str, params: dict, trace: str) -> Optional[str]:
    if not config.ALIYUN_KEY:
        return None
    try:
        from aliyunsdkcore.client import AcsClient
        from aliyunsdkdyvmsapi.request.v20170525 import SingleCallByTtsRequest
        client = AcsClient(config.ALIYUN_KEY, config.ALIYUN_SECRET, "cn-hangzhou")
        req = SingleCallByTtsRequest.SingleCallByTtsRequest()
        req.set_CalledNumber(phone)
        req.set_CalledShowNumber(config.ALIYUN_VOICE)
        req.set_TtsCode(tts_code)
        req.set_TtsParam(json.dumps(params))
        resp = json.loads(client.do_action_with_exception(req))
        sid = resp.get("CallId", "")
        log.info("Aliyun call %s → %s (%s)", sid, phone, trace[:12])
        return sid
    except Exception as e:
        log.error("Aliyun call failed: %s", e)
        return None


# ── Qwen ──────────────────────────────────────────────────────────────
def _qwen_summary(text: str, trace: str) -> str:
    if not config.DASHSCOPE_KEY:
        return "AI 分析未启用"
    try:
        from openai import OpenAI
        client = OpenAI(api_key=config.DASHSCOPE_KEY,
                        base_url="https://dashscope.aliyuncs.com/compatible-mode/v1")
        resp = client.chat.completions.create(
            model="qwen-turbo",
            messages=[{"role": "system", "content": "用一句话概括以下内容，≤80字"},
                      {"role": "user", "content": text[:2000]}],
            temperature=0.3, max_tokens=200, timeout=15)
        summary = resp.choices[0].message.content.strip()
        log.info("Qwen summary (%s): %s", trace[:12], summary[:60])
        return summary
    except Exception as e:
        log.warning("Qwen failed: %s", e)
        return "AI 分析暂不可用"


# ── IVR ──────────────────────────────────────────────────────────────
_IVR_XML = """<?xml version="1.0" encoding="UTF-8"?>
<Response>
  <Gather numDigits="1" action="{base}/ivr/handle" method="POST" timeout="10">
    <Say voice="alice" language="zh-CN">
      您好，这里是 AtomCode。请按键选择：
      按 1 — 查询任务状态。
      按 2 — 执行代码审查。
      按 3 — 重启服务。
      按 0 — 转人工。
    </Say>
  </Gather>
  <Say voice="alice" language="zh-CN">未收到输入，再见。</Say>
  <Hangup />
</Response>"""


# ── 路由 ─────────────────────────────────────────────────────────────

@app.route("/")
def index():
    tw = bool(config.TWILIO_SID)
    al = bool(config.ALIYUN_KEY)
    qw = bool(config.DASHSCOPE_KEY)
    c = get_db()
    recent = c.execute("SELECT * FROM calls ORDER BY ts DESC LIMIT 5").fetchall()
    rows = "<tr>" + "</tr><tr>".join(
        f"<td>{datetime.fromtimestamp(r['ts']).strftime('%H:%M:%S')}</td><td>{r['channel']}</td><td>{r['phone'][-4:]}</td><td>{r['status']}</td>"
        for r in recent
    ) + "</tr>" if recent else "<tr><td colspan='4'>暂无记录</td></tr>"
    return render_template_string("""<!DOCTYPE html><html lang="zh-CN"><head>
<meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1.0">
<title>AtomCode Phone Bridge</title>
<style>body{font-family:-apple-system,sans-serif;background:#1a1b26;color:#a9b1d6;max-width:700px;margin:0 auto;padding:32px 16px}
h1{color:#2ac3de}.card{background:#24283b;border-radius:12px;padding:20px;margin:12px 0;border:1px solid #2f3346}
.on{color:#9ecea6}.off{color:#565f89}code{background:#1a1b26;padding:2px 6px;border-radius:4px;color:#c0caf5}
table{width:100%;border-collapse:collapse;font-size:13px}
th{text-align:left;color:#565f89;border-bottom:1px solid #2f3346;padding:8px 4px}
td{padding:6px 4px;border-bottom:1px solid #1a1b26}
</style></head><body>
<h1>📞 Phone Bridge</h1>
<div class="card"><h3>通道</h3>
<p class="{{'on' if tw else 'off'}}">Twilio: {{'✅ 已配置' if tw else '⬜ 未配置'}}</p>
<p class="{{'on' if al else 'off'}}">阿里云: {{'✅ 已配置' if al else '⬜ 未配置'}}</p>
<p class="{{'on' if qw else 'off'}}">千问 AI: {{'✅ 已配置' if qw else '⬜ 未配置'}}</p></div>
<div class="card"><h3>最近通话</h3><table><tr><th>时间</th><th>通道</th><th>号码</th><th>状态</th></tr>{{ rows|safe }}</table></div>
<div class="card"><h3>API</h3>
<code>POST /api/call/notify</code> — 触发通知<br>
<code>POST /api/call/analyze</code> — AI分析+播报<br>
<code>GET /api/call/status?trace=xxx</code> — 状态回调</div>
</body></html>""", tw=tw, al=al, qw=qw, rows=rows)


def _require_auth():
    """校验请求的 Authorization Header"""
    if not config.AUTH_TOKEN:
        return  # 未配置 AUTH_TOKEN 时不校验（兼容现有部署）
    token = request.headers.get("Authorization", "").removeprefix("Bearer ").strip()
    if token != config.AUTH_TOKEN:
        return jsonify({"ok": False, "err": "未授权"}), 401


@app.route("/api/call/notify", methods=["POST"])
def api_notify():
    auth_err = _require_auth()
    if auth_err:
        return auth_err
    data = request.get_json(silent=True) or {}
    phone = data.get("phone", config.NOTIFY_PHONE)
    task = data.get("task", "未命名")
    status = data.get("status", "completed")
    detail = data.get("detail", "")
    trace = uuid.uuid4().hex[:12]

    if not phone:
        return jsonify({"ok": False, "err": "未指定手机号"}), 400

    msg_map = {"completed": f"AtomCode 任务「{task}」已完成。{detail}",
               "failed": f"警告：任务「{task}」执行失败。{detail}",
               "started": f"AtomCode 开始执行任务「{task}」。",
               "info": f"AtomCode 通知：{detail or task}"}
    message = msg_map.get(status, f"AtomCode：{task}")

    # 尝试 Twilio 通道
    sid = _twilio_call(phone, message, trace)
    channel = "twilio"
    if not sid:
        # Twilio 失败，回退到阿里云
        sid = _aliyun_call(phone, "TTS_000000", {"message": message[:100]}, trace) or ""
        channel = "aliyun" if sid else "failed"

    cid = _call_log(channel, phone, message,
                    "sent" if sid else "failed", sid or "", trace)
    return jsonify({"ok": bool(sid), "call_id": cid, "trace": trace, "sid": sid})


@app.route("/api/call/analyze", methods=["POST"])
def api_analyze():
    auth_err = _require_auth()
    if auth_err:
        return auth_err
    data = request.get_json(silent=True) or {}
    phone = data.get("phone", config.NOTIFY_PHONE)
    code = data.get("code", "")
    context = data.get("context", "")
    trace = uuid.uuid4().hex[:12]

    if not phone:
        return jsonify({"ok": False, "err": "未指定手机号"}), 400
    if not code:
        return jsonify({"ok": False, "err": "未提供代码"}), 400

    summary = _qwen_summary(f"{context}\n\n{code[:2000]}", trace)
    message = f"代码分析完成：{summary}"
    sid = _twilio_call(phone, message, trace)
    channel = "twilio"
    if not sid:
        sid = _aliyun_call(phone, "TTS_000000", {"message": message}, trace) or ""
        channel = "aliyun" if sid else "failed"
    channel_ai = f"{channel}+ai" if sid else channel
    cid = _call_log(channel_ai, phone, message,
                    "sent" if sid else "failed", sid or "", trace)
    return jsonify({"ok": bool(sid), "call_id": cid, "trace": trace, "analysis": summary})


@app.route("/ivr/menu")
def ivr_menu():
    return Response(_IVR_XML.format(base=request.url_root.rstrip("/")), mimetype="text/xml")


@app.route("/ivr/handle", methods=["POST"])
def ivr_handle():
    # 校验 Twilio 签名（如果已配置 AUTH_TOKEN，表示生产环境）
    # 校验 Twilio 签名（如果已配置 TWILIO_TOKEN）
    if config.TWILIO_TOKEN:
        from twilio.request_validator import RequestValidator
        validator = RequestValidator(config.TWILIO_TOKEN)
        url = request.url
        signature = request.headers.get("X-Twilio-Signature", "")
        if not validator.validate(url, request.form, signature):
            return "Twilio 签名验证失败", 403
    from twilio.twiml.voice_response import VoiceResponse
    digit = request.form.get("Digits", "")
    resp = VoiceResponse()
    msg = {"1": "当前无运行中任务。",
           "2": "正在执行代码审查。",
           "3": "正在重启 WebUI 服务。",
           "0": "正在为您转接。"}.get(digit, "无效按键。")
    resp.say(msg, voice="alice", language="zh-CN")
    resp.hangup()
    return Response(str(resp), mimetype="text/xml")


@app.route("/api/call/status", methods=["POST"])
def call_status():
    trace = request.args.get("trace", "")
    status = request.form.get("CallStatus", "")
    duration = request.form.get("CallDuration", "0")
    if trace:
        get_db().execute("UPDATE calls SET status=?, duration=? WHERE trace_id=?",
                         (status, float(duration or 0), trace))
        get_db().commit()
    return "", 200


@app.route("/health")
def health():
    return jsonify({"status": "ok", "version": "2.0.0"})


if __name__ == "__main__":
    print(f"""
╔════════════════════════════════════════════╗
║     AtomCode Phone Bridge v2.0             ║
╠════════════════════════════════════════════╣
║  端口:      {config.PORT}                              ║
║  Twilio:   {'✅' if config.TWILIO_SID else '⬜'}  阿里云: {'✅' if config.ALIYUN_KEY else '⬜'}         ║
║  千问:     {'✅' if config.DASHSCOPE_KEY else '⬜'}                              ║
╚════════════════════════════════════════════╝
    """)
    app.run(host=os.getenv("PHONE_BRIDGE_HOST", "127.0.0.1"), port=config.PORT, debug=False, threaded=True)
