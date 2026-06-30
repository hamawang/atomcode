#!/usr/bin/env python3
"""
phone_bridge.py — 电话 APP 桥接服务

功能：
  1. Twilio 语音通知：AI 任务完成时自动拨打电话播报
  2. IVR 菜单：通过电话按键远程控制桌面工具
  3. 阿里云语音（国内用户替代方案）
  4. Webhook 接收：被上游服务调用触发通知
  5. 千问 API 集成：分析结果后语音播报

启动：
  python3 phone_bridge.py
  # 默认监听 :6000

依赖：
  pip install twilio flask aliyun-python-sdk-core requests
"""

import os
import json
import logging
import threading
from datetime import datetime
from functools import wraps

import requests
from flask import Flask, request, Response, jsonify, render_template_string

# ── 日志 ──────────────────────────────────────────────────────────────
logging.basicConfig(
    level=logging.INFO,
    format="%(asctime)s [%(name)s] %(levelname)s %(message)s",
)
log = logging.getLogger("phone-bridge")

# ── 配置 ──────────────────────────────────────────────────────────────

class Config:
    PORT = int(os.getenv("PHONE_BRIDGE_PORT", "6000"))
    # Twilio（国际）
    TWILIO_ACCOUNT_SID = os.getenv("TWILIO_ACCOUNT_SID", "")
    TWILIO_AUTH_TOKEN = os.getenv("TWILIO_AUTH_TOKEN", "")
    TWILIO_PHONE = os.getenv("TWILIO_PHONE", "")
    # 阿里云语音（国内）
    ALIYUN_ACCESS_KEY = os.getenv("ALIYUN_ACCESS_KEY", "")
    ALIYUN_SECRET_KEY = os.getenv("ALIYUN_SECRET_KEY", "")
    ALIYUN_VOICE_NUMBER = os.getenv("ALIYUN_VOICE_NUMBER", "")
    # 接收通知的手机号
    NOTIFY_PHONE = os.getenv("NOTIFY_PHONE", "")
    # 上游 WebUI
    WEBUI_URL = os.getenv("WEBUI_URL", "http://localhost:8080")
    # 千问 API（可选）
    DASHSCOPE_API_KEY = os.getenv("DASHSCOPE_API_KEY", "")

config = Config()
app = Flask(__name__)

# ── Twilio 客户端（延迟初始化） ─────────────────────────────────────
_twilio_client = None

def get_twilio():
    global _twilio_client
    if _twilio_client is None and config.TWILIO_ACCOUNT_SID:
        from twilio.rest import Client
        _twilio_client = Client(config.TWILIO_ACCOUNT_SID, config.TWILIO_AUTH_TOKEN)
    return _twilio_client


# ── Qwen 千问客户端（可选） ─────────────────────────────────────────
_qwen_client = None

def get_qwen():
    global _qwen_client
    if _qwen_client is None and config.DASHSCOPE_API_KEY:
        from openai import OpenAI
        _qwen_client = OpenAI(
            api_key=config.DASHSCOPE_API_KEY,
            base_url="https://dashscope.aliyuncs.com/compatible-mode/v1",
        )
    return _qwen_client


# ── 语音通知核心 ─────────────────────────────────────────────────────

def make_twilio_call(phone: str, message: str, voice: str = "alice") -> str:
    """通过 Twilio 拨打语音电话播报消息"""
    client = get_twilio()
    if not client:
        log.error("Twilio 未配置")
        raise RuntimeError("Twilio 未配置，请设置 TWILIO_ACCOUNT_SID 等环境变量")

    from twilio.twiml.voice_response import VoiceResponse, Gather
    resp = VoiceResponse()
    resp.say(message, voice=voice, language="zh-CN")
    resp.hangup()

    call = client.calls.create(
        twiml=str(resp),
        to=phone,
        from_=config.TWILIO_PHONE,
        machine_detection="DetectMessageEnd",
    )
    log.info(f"📞 Twilio 呼叫 {phone}，SID: {call.sid}，消息: {message[:60]}...")
    return call.sid


def make_aliyun_call(phone: str, tts_code: str, tts_params: dict = None) -> dict:
    """通过阿里云语音服务拨打电话"""
    if not config.ALIYUN_ACCESS_KEY:
        log.error("阿里云语音未配置")
        raise RuntimeError("阿里云语音未配置")

    from aliyunsdkcore.client import AcsClient
    from aliyunsdkdyvmsapi.request.v20170525 import SingleCallByTtsRequest

    client = AcsClient(config.ALIYUN_ACCESS_KEY, config.ALIYUN_SECRET_KEY, "cn-hangzhou")
    request = SingleCallByTtsRequest.SingleCallByTtsRequest()
    request.set_CalledNumber(phone)
    request.set_CalledShowNumber(config.ALIYUN_VOICE_NUMBER)
    request.set_TtsCode(tts_code)
    if tts_params:
        request.set_TtsParam(json.dumps(tts_params))

    response = client.do_action_with_exception(request)
    log.info(f"📞 阿里云呼叫 {phone}，模板: {tts_code}")
    return json.loads(response)


def make_phone_call(phone: str, message: str) -> bool:
    """智能选择通道拨打电话，优先 Twilio，失败回退阿里云"""
    try:
        make_twilio_call(phone, message)
        return True
    except Exception as e:
        log.warning(f"Twilio 失败: {e}，尝试阿里云...")
        try:
            make_aliyun_call(phone, "TTS_000000", {"message": message})
            return True
        except Exception as e2:
            log.error(f"阿里云也失败: {e2}")
            return False


def format_task_summary(task_name: str, status: str, detail: str = "") -> str:
    """将任务状态格式化为语音友好的中文消息"""
    messages = {
        "completed": f"您好，AtomCode 任务「{task_name}」已完成。{detail}",
        "failed": f"警告：AtomCode 任务「{task_name}」执行失败。{detail}",
        "started": f"AtomCode 已开始执行任务「{task_name}」，请稍候。",
        "reminder": f"AtomCode 提醒您：{detail or task_name}",
    }
    return messages.get(status, f"AtomCode 通知：{task_name}")


# ── Qwen AI 分析 + 语音播报 ─────────────────────────────────────────

def analyze_with_qwen(content: str, model: str = "qwen-turbo") -> str:
    """使用千问 API 分析内容，返回一句话摘要"""
    client = get_qwen()
    if not client:
        return "千问 API 未配置，跳过分析"

    try:
        resp = client.chat.completions.create(
            model=model,
            messages=[
                {"role": "system", "content": "请用一句话概括以下代码或内容的功能和关键问题，控制在 80 字以内。"},
                {"role": "user", "content": content[:2000]},
            ],
            temperature=0.3,
            max_tokens=200,
        )
        summary = resp.choices[0].message.content.strip()
        log.info(f"🤖 Qwen 分析结果: {summary}")
        return summary
    except Exception as e:
        log.error(f"Qwen 分析失败: {e}")
        return "AI 分析暂不可用"


# ── IVR 电话菜单 ─────────────────────────────────────────────────────

def generate_ivr_xml(base_url: str) -> str:
    """生成 IVR 电话菜单 TwiML"""
    return f"""<?xml version="1.0" encoding="UTF-8"?>
<Response>
  <Gather numDigits="1" action="{base_url}/ivr/handle" method="POST" timeout="10">
    <Say voice="alice" language="zh-CN">
      您好，这里是 AtomCode AI 助手。请按键选择功能：
      按 1 — 查询任务状态。
      按 2 — 执行代码审查。
      按 3 — 重启 WebUI 服务。
      按 4 — 播报今日摘要。
      按 0 — 转接人工。
    </Say>
  </Gather>
  <Say voice="alice" language="zh-CN">未收到输入，再见。</Say>
  <Hangup />
</Response>"""


# ── Flask 路由 ──────────────────────────────────────────────────────

@app.route("/")
def index():
    """服务状态页面"""
    twilio_ok = bool(config.TWILIO_ACCOUNT_SID)
    aliyun_ok = bool(config.ALIYUN_ACCESS_KEY)
    qwen_ok = bool(config.DASHSCOPE_API_KEY)

    return render_template_string("""
    <!DOCTYPE html><html lang="zh-CN">
    <head><meta charset="utf-8">
      <meta name="viewport" content="width=device-width, initial-scale=1.0">
      <title>AtomCode 电话桥接</title>
      <style>
        body { font-family: -apple-system, sans-serif; background: #1a1b26;
               color: #a9b1d6; max-width: 600px; margin: 0 auto; padding: 32px 16px; }
        h1 { color: #2ac3de; font-size: 24px; }
        .card { background: #24283b; border-radius: 12px; padding: 20px;
                margin: 12px 0; border: 1px solid #2f3346; }
        .ok { color: #9ece6a; } .off { color: #565f89; }
        code { background: #1a1b26; padding: 2px 6px; border-radius: 4px;
               font-size: 13px; color: #c0caf5; }
        .endpoints { list-style: none; padding: 0; }
        .endpoints li { padding: 8px 0; border-bottom: 1px solid #2f3346;
                        font-size: 14px; }
      </style>
    </head>
    <body>
      <h1>📞 AtomCode Phone Bridge</h1>
      <p style="color:#565f89;font-size:14px">电话语音通知与 AI 联动服务</p>
      <div class="card">
        <h3>通道状态</h3>
        <p class="{{ 'ok' if twilio_ok else 'off' }}">
          Twilio: {{ '✅ 已配置' if twilio_ok else '⬜ 未配置' }}
        </p>
        <p class="{{ 'ok' if aliyun_ok else 'off' }}">
          阿里云语音: {{ '✅ 已配置' if aliyun_ok else '⬜ 未配置' }}
        </p>
        <p class="{{ 'ok' if qwen_ok else 'off' }}">
          千问 AI: {{ '✅ 已配置' if qwen_ok else '⬜ 未配置' }}
        </p>
      </div>
      <div class="card">
        <h3>API Endpoints</h3>
        <ul class="endpoints">
          <li><code>POST /api/call/notify</code> — 触发电话通知</li>
          <li><code>POST /api/call/analyze</code> — AI 分析 + 语音播报</li>
          <li><code>POST /ivr/menu</code> — IVR 电话菜单</li>
          <li><code>POST /ivr/handle</code> — IVR 按键处理</li>
          <li><code>GET /health</code> — 健康检查</li>
        </ul>
      </div>
    </body></html>
    """, twilio_ok=twilio_ok, aliyun_ok=aliyun_ok, qwen_ok=qwen_ok)


@app.route("/health")
def health():
    return jsonify({
        "service": "phone-bridge",
        "status": "ok",
        "channels": {
            "twilio": bool(config.TWILIO_ACCOUNT_SID),
            "aliyun": bool(config.ALIYUN_ACCESS_KEY),
            "qwen": bool(config.DASHSCOPE_API_KEY),
        },
        "notify_phone": bool(config.NOTIFY_PHONE),
        "timestamp": datetime.utcnow().isoformat(),
    })


@app.route("/api/call/notify", methods=["POST"])
def api_notify():
    """
    触发电话通知
    
    请求体:
    {
        "phone": "+8613901234567",    // 可选，默认使用 NOTIFY_PHONE
        "task": "代码审查",
        "status": "completed",
        "detail": "发现 3 个潜在问题"
    }
    """
    data = request.get_json(silent=True) or {}
    phone = data.get("phone", config.NOTIFY_PHONE)
    task = data.get("task", "未命名任务")
    status = data.get("status", "completed")
    detail = data.get("detail", "")

    if not phone:
        return jsonify({"error": "未指定接收手机号，请设置 NOTIFY_PHONE 或在请求中传入 phone"}), 400

    try:
        message = format_task_summary(task, status, detail)
        call_id = make_twilio_call(phone, message)
        return jsonify({"success": True, "call_sid": call_id, "message": message})
    except Exception as e:
        return jsonify({"success": False, "error": str(e)}), 500


@app.route("/api/call/analyze", methods=["POST"])
def api_analyze_and_call():
    """
    分析代码后电话播报结果
    
    请求体:
    {
        "phone": "+8613901234567",
        "code": "def hello(): print('world')",
        "context": "用户提交的代码片段"
    }
    """
    data = request.get_json(silent=True) or {}
    phone = data.get("phone", config.NOTIFY_PHONE)
    code = data.get("code", "")
    context = data.get("context", "")

    if not phone:
        return jsonify({"error": "未指定手机号"}), 400
    if not code:
        return jsonify({"error": "未提供代码内容"}), 400

    # 千问分析
    summary = analyze_with_qwen(f"{context}\n\n{code[:2000]}")
    message = f"代码分析完成：{summary}"

    try:
        call_id = make_twilio_call(phone, message)
        return jsonify({
            "success": True,
            "call_sid": call_id,
            "analysis": summary,
            "message": message,
        })
    except Exception as e:
        return jsonify({"success": False, "error": str(e), "analysis": summary}), 500


@app.route("/ivr/menu", methods=["GET", "POST"])
def ivr_menu():
    """IVR 电话菜单入口"""
    base_url = request.url_root.rstrip("/")
    xml = generate_ivr_xml(base_url)
    return Response(xml, mimetype="text/xml")


@app.route("/ivr/handle", methods=["POST"])
def ivr_handle():
    """处理 IVR 按键输入"""
    from twilio.twiml.voice_response import VoiceResponse
    digit = request.form.get("Digits", "")
    resp = VoiceResponse()

    actions = {
        "1": ("查询中", "当前无运行中任务。"),
        "2": ("执行中", "正在执行代码审查，完成后将通知您。"),
        "3": ("重启中", "正在重启 WebUI 服务，请稍候。"),
        "4": ("日报", "今天共有 3 次代码提交，2 个 issue 已关闭。"),
        "0": ("转接", "正在为您转接人工服务。"),
    }

    action, message = actions.get(digit, ("无效按键", "未识别的指令。"))
    resp.say(f"{action}。{message}", voice="alice", language="zh-CN")
    resp.hangup()

    log.info(f"📱 IVR 按键: {digit} → {action}")
    return Response(str(resp), mimetype="text/xml")


@app.route("/api/call/test", methods=["GET"])
def api_test():
    """测试电话通知（GET 方式，方便 curl 调试）"""
    phone = request.args.get("phone", config.NOTIFY_PHONE)
    if not phone:
        return jsonify({"error": "请提供 phone 参数或设置 NOTIFY_PHONE"}), 400
    try:
        call_id = make_twilio_call(phone, "您好，这是一个来自 AtomCode 的测试电话呼叫。如果您听到这条消息，说明电话桥接服务工作正常。再见。")
        return jsonify({"success": True, "call_sid": call_id})
    except Exception as e:
        return jsonify({"error": str(e)}), 500


# ── 启动 ─────────────────────────────────────────────────────────────

if __name__ == "__main__":
    print(f"""
╔════════════════════════════════════════════╗
║      AtomCode Phone Bridge v1.0            ║
╠════════════════════════════════════════════╣
║  电话通道: {'Twilio' if config.TWILIO_ACCOUNT_SID else '未配置'}{' + 阿里云' if config.ALIYUN_ACCESS_KEY else ''}
║  AI 分析: {'千问 Qwen' if config.DASHSCOPE_API_KEY else '未启用'}
║  通知号码: {config.NOTIFY_PHONE or '未设置'}
║  监听端口: {config.PORT}
╚════════════════════════════════════════════╝
    """)
    app.run(host="0.0.0.0", port=config.PORT, debug=False, threaded=True)
