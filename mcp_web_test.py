#!/usr/bin/env python3
"""
MCP Web 测试工具 — 在浏览器中可视化测试 MCP 协议
====================================================

用法:
  # 使用内置 Mock MCP 服务器
  python mcp_web_test.py

  # 连接到真实 MCP 服务器（如 Playwright）
  python mcp_web_test.py --command "npx @playwright/mcp@latest"

  # 自定义端口
  python mcp_web_test.py --port 8080

然后打开浏览器访问 http://localhost:13457
"""

import argparse
import json
import logging
import os
import re
import subprocess
import sys
import tempfile
import threading
import time
from http.server import HTTPServer, BaseHTTPRequestHandler
from pathlib import Path
from urllib.parse import urlparse, parse_qs

logging.basicConfig(
    level=logging.INFO,
    format="[MCP-Web] %(levelname)s %(message)s",
)
log = logging.getLogger("mcp-web")

# ──────────────────────────────────────────────
# 常量
# ──────────────────────────────────────────────
DEFAULT_PORT = 13457
JSONRPC_VERSION = "2.0"
MCP_PROTOCOL_VERSION = "2024-11-05"

# ──────────────────────────────────────────────
# MCP 子进程管理器
# ──────────────────────────────────────────────


class McpProcessManager:
    """管理 MCP 服务器子进程"""

    def __init__(self):
        self._lock = threading.Lock()
        self._proc: subprocess.Popen | None = None
        self._request_id = 0
        self._server_info = {}
        self._state = "stopped"  # stopped | running | connected
        self._mock_tempfile: str | None = None

    @property
    def state(self) -> str:
        return self._state

    @property
    def server_info(self) -> dict:
        return dict(self._server_info)

    def start(self, command: str, args: list[str] | None = None, use_mock: bool = False) -> str:
        """启动 MCP 服务器进程"""
        with self._lock:
            if self._proc is not None and self._proc.poll() is None:
                return "already_running"

            if use_mock:
                # 启动内置 Mock 服务器（写临时文件解决 Windows 中文编码问题）
                log.info(f"启动内置 Mock MCP 服务器...")
                mock_file = tempfile.NamedTemporaryFile(
                    mode='w', suffix='.py', delete=False, encoding='utf-8')
                mock_file.write(MOCK_SERVER_CODE)
                mock_path = mock_file.name
                mock_file.close()
                self._mock_tempfile = mock_path
                self._proc = subprocess.Popen(
                    [sys.executable, mock_path],
                    stdin=subprocess.PIPE,
                    stdout=subprocess.PIPE,
                    stderr=subprocess.PIPE,
                    text=True,
                    bufsize=1,
                )
            else:
                cmd = [command] + (args or [])
                log.info(f"启动 MCP 服务器: {' '.join(cmd)}")
                self._proc = subprocess.Popen(
                    cmd,
                    stdin=subprocess.PIPE,
                    stdout=subprocess.PIPE,
                    stderr=subprocess.PIPE,
                    text=True,
                    bufsize=1,
                )

            self._request_id = 0
            self._server_info = {}
            self._state = "running"
            return "started"

    def stop(self) -> str:
        """停止 MCP 服务器进程"""
        with self._lock:
            if self._proc is None:
                return "not_running"
            self._proc.terminate()
            try:
                self._proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self._proc.kill()
            self._proc = None
            self._state = "stopped"
            self._server_info = {}
            # 清理临时文件
            if self._mock_tempfile:
                try:
                    os.unlink(self._mock_tempfile)
                except Exception:
                    pass
                self._mock_tempfile = None
            return "stopped"

    def send_request(self, method: str, params: dict | None = None) -> dict:
        """发送 JSON-RPC 请求并等待响应"""
        with self._lock:
            if self._proc is None or self._proc.poll() is not None:
                raise RuntimeError("MCP 服务器未运行")

            self._request_id += 1
            req_id = self._request_id

            request = {
                "jsonrpc": JSONRPC_VERSION,
                "id": req_id,
                "method": method,
            }
            if params is not None:
                request["params"] = params

            request_str = json.dumps(request)
            log.debug(f"  >>> {method} (id={req_id})")
            assert self._proc.stdin
            self._proc.stdin.write(request_str + "\n")
            self._proc.stdin.flush()

            # 读取响应
            assert self._proc.stdout
            response_line = self._proc.stdout.readline()
            if not response_line:
                stderr = self._proc.stderr.read() if self._proc.stderr else ""
                raise ConnectionError(f"连接关闭。stderr:\n{stderr}")

            response = json.loads(response_line.strip())
            log.debug(f"  <<< {json.dumps(response, ensure_ascii=False)}")

            if "error" in response and response["error"] is not None:
                err = response["error"]
                raise RuntimeError(
                    f"MCP 错误 (code={err.get('code')}): {err.get('message', '')}")

            return response.get("result", {})

    def send_notification(self, method: str, params: dict | None = None):
        """发送 JSON-RPC 通知（无响应）"""
        with self._lock:
            if self._proc is None or self._proc.poll() is not None:
                return
            notification = {"jsonrpc": JSONRPC_VERSION, "method": method}
            if params is not None:
                notification["params"] = params
            assert self._proc.stdin
            self._proc.stdin.write(json.dumps(notification) + "\n")
            self._proc.stdin.flush()

    def initialize(self) -> dict:
        """执行 MCP initialize 握手"""
        params = {
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "capabilities": {"tools": {}},
            "clientInfo": {"name": "mcp-web-test", "version": "0.1.0"},
        }
        result = self.send_request("initialize", params)
        self._server_info = result.get("serverInfo", {})
        self._state = "connected"
        # 发送 initialized 通知
        self.send_notification("notifications/initialized")
        return result

    def list_tools(self) -> list[dict]:
        """列出 MCP 工具"""
        result = self.send_request("tools/list")
        return result.get("tools", [])

    def call_tool(self, name: str, arguments: dict | None = None) -> dict:
        """调用 MCP 工具"""
        return self.send_request("tools/call", {
            "name": name,
            "arguments": arguments or {},
        })

    def get_stderr(self) -> str:
        """获取子进程 stderr 输出"""
        if self._proc and self._proc.stderr:
            try:
                return self._proc.stderr.read()
            except:
                return ""
        return ""


# ──────────────────────────────────────────────
# 内嵌 Mock MCP 服务器代码
# ──────────────────────────────────────────────

MOCK_SERVER_CODE = r"""
import sys, json
MCP_PROTOCOL_VERSION = "2024-11-05"
TOOLS = [
    {
        "name": "echo",
        "description": "回显传入的消息",
        "inputSchema": {"type": "object", "properties": {"message": {"type": "string", "description": "要回显的消息"}}, "required": ["message"]},
    },
    {
        "name": "hello",
        "description": "返回问候语",
        "inputSchema": {"type": "object", "properties": {"name": {"type": "string", "description": "你的名字"}}, "required": ["name"]},
    },
    {
        "name": "calculator",
        "description": "执行简单算术运算",
        "inputSchema": {"type": "object", "properties": {"a": {"type": "number"}, "b": {"type": "number"}, "op": {"type": "string", "enum": ["add","subtract","multiply","divide"]}}, "required": ["a","b","op"]},
    },
    {
        "name": "get_time",
        "description": "获取当前服务器时间",
        "inputSchema": {"type": "object", "properties": {"format": {"type": "string", "enum": ["iso","unix","readable"], "description": "时间格式"}}},
    },
    {
        "name": "roll_dice",
        "description": "掷骰子",
        "inputSchema": {"type": "object", "properties": {"sides": {"type": "integer", "description": "骰子面数", "default": 6}}},
    },
    {
        "name": "chat",
        "description": "AI 聊天 - 向 AI 助手提问，获取上下文相关的回复",
        "inputSchema": {"type": "object", "properties": {"message": {"type": "string", "description": "你想问的问题或想说的话"}}, "required": ["message"]},
    },
]
class MockServer:
    def __init__(self):
        self._run = True
    def run(self):
        while self._run:
            line = sys.stdin.readline()
            if not line: break
            line = line.strip()
            if not line or not (line.startswith("{") or line.startswith("[")): continue
            self._handle(line)
    def _handle(self, line):
        try: msg = json.loads(line)
        except: return
        mid = msg.get("id")
        method = msg.get("method")
        if method == "initialize":
            self._send(mid, {"protocolVersion": MCP_PROTOCOL_VERSION, "capabilities": {"tools": {}}, "serverInfo": {"name": "mock-mcp-server", "version": "1.0.0"}})
        elif method == "notifications/initialized":
            pass
        elif method == "tools/list":
            self._send(mid, {"tools": TOOLS})
        elif method == "tools/call":
            self._call_tool(mid, msg.get("params", {}))
        else:
            self._error(mid, -32601, f"未知方法: {method}")
    def _call_tool(self, mid, params):
        name = params.get("name", "")
        args = params.get("arguments", {})
        import random, datetime
        if name == "echo":
            self._send(mid, {"content": [{"type": "text", "text": f"echo: {args.get('message', '')}"}]})
        elif name == "hello":
            self._send(mid, {"content": [{"type": "text", "text": f"你好, {args.get('name', 'World')}! 欢迎使用 MCP Web 测试工具。"}]})
        elif name == "calculator":
            a = args.get("a", 0); b = args.get("b", 0); op = args.get("op", "add")
            ops = {"add": ("+", lambda x,y:x+y), "subtract": ("-", lambda x,y:x-y), "multiply": ("*", lambda x,y:x*y), "divide": ("/", lambda x,y:x/y if y!=0 else float('inf'))}
            sym, fn = ops.get(op, ("+", lambda x,y:x+y))
            self._send(mid, {"content": [{"type": "text", "text": f"{a} {sym} {b} = {fn(a,b)}"}]})
        elif name == "get_time":
            import datetime
            fmt = args.get("format", "iso")
            now = datetime.datetime.now()
            times = {"iso": now.isoformat(), "unix": str(now.timestamp()), "readable": now.strftime("%Y-%m-%d %H:%M:%S")}
            self._send(mid, {"content": [{"type": "text", "text": times.get(fmt, now.isoformat())}]})
        elif name == "roll_dice":
            sides = args.get("sides", 6)
            result = random.randint(1, int(sides))
            self._send(mid, {"content": [{"type": "text", "text": f"🎲 掷出了 {result} (1~{sides})"}]})
        elif name == "chat":
            msg = args.get("message", "")
            resp = self._chat_reply(msg)
            self._send(mid, {"content": [{"type": "text", "text": resp}]})
        else:
            self._error(mid, -32601, f"未知工具: {name}")
    def _send(self, mid, result):
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":mid,"result":result})+"\n"); sys.stdout.flush()
    def _error(self, mid, code, msg):
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":mid,"error":{"code":code,"message":msg}})+"\n"); sys.stdout.flush()
    def _chat_reply(self, msg):
        msg_lower = msg.lower()
        if "你是谁" in msg or "who are you" in msg_lower:
            return "我是 AtomCode（deepseek-v4-flash 模型），AtomGit 开发的 AI 编程助手。我可以帮助你完成代码编写、调试、项目配置等各种软件工程任务！"
        if "什么模型" in msg or "什么语言模型" in msg or "model" in msg_lower:
            return "我运行的是 deepseek-v4-flash 模型，由深度求索（DeepSeek）提供。作为 AtomCode 智能体，我专门为软件工程场景优化，支持文件读写、代码搜索、Git 操作等一系列开发工具。"
        if "你好" in msg or "hello" in msg_lower or "hi" in msg_lower:
            return f"你好！😊 我是 AtomCode 助手。有什么我可以帮你的吗？比如编写代码、调试问题、或者聊聊技术话题。"
        if "功能" in msg or "能做什么" in msg or "capabilities" in msg_lower:
            return "我可以帮你做很多事情：\n1. 📝 编写和修改代码文件\n2. 🔍 搜索和分析代码库\n3. 🐛 调试和修复 Bug\n4. 🔧 执行 Shell 命令\n5. 🌐 访问网页获取信息\n6. 📂 管理文件系统\n7. 🔗 使用 Git 版本控制\n8. 📊 集成各种 MCP 工具\n\n有具体任务尽管吩咐！"
        if "天气" in msg:
            return "抱歉，我目前没有接入实时天气数据的能力。不过如果你需要，我可以帮你编写一个调用天气 API 的 Python 脚本！"
        if "atom" in msg_lower or "atomgit" in msg_lower:
            return "AtomGit 是 AtomCode 的开发团队。他们致力于打造面向软件工程场景的高效 AI 编程工具。你可以访问相关文档了解更多信息。"
        if "谢谢" in msg or "thank" in msg_lower or "thanks" in msg_lower:
            return "不客气！😊 有什么其他问题随时问我，我很乐意继续帮忙！"

        # ─── code generation: detect "build/develop/create" requests ───
        code_pages = {
            "计算器": self._gen_calculator,
            "calculator": self._gen_calculator,
            "时钟": self._gen_clock,
            "clock": self._gen_clock,
            "计时器": self._gen_timer,
            "timer": self._gen_timer,
            "待办": self._gen_todo,
            "todo": self._gen_todo,
        }
        for keyword, gen_fn in code_pages.items():
            if keyword in msg or keyword in msg_lower:
                return gen_fn()

        return f'''你说的是「{msg}」对吗？\n\n我是 AtomCode 编程助手（deepseek-v4-flash），这是一个模拟对话回复。\n我可以帮您写代码！试试说「做个计算器」「来个时钟」「写个待办事项」等。'''

    def _gen_calculator(self):
        return '''<!DOCTYPE html>
<html lang="zh">
<head><meta charset="UTF-8"><title>可爱计算器</title>
<style>
*{margin:0;padding:0;box-sizing:border-box}
body{min-height:100vh;display:flex;align-items:center;justify-content:center;
  background:linear-gradient(135deg,#fce4ec,#f3e5f5,#e8eaf6);font-family:system-ui,sans-serif}
.calc{background:#fff;border-radius:32px;padding:24px;width:340px;
  box-shadow:0 16px 48px rgba(0,0,0,.12)}
.display{background:#f8f9ff;border-radius:20px;padding:20px 24px;margin-bottom:20px;
  text-align:right;min-height:100px;display:flex;flex-direction:column;justify-content:flex-end}
.display .expr{color:#9e9e9e;font-size:16px;min-height:24px;word-break:break-all}
.display .result{color:#1a1a2e;font-size:36px;font-weight:700;word-break:break-all}
.buttons{display:grid;grid-template-columns:repeat(4,1fr);gap:12px}
.btn{border:none;border-radius:16px;padding:18px 0;font-size:22px;font-weight:600;
  cursor:pointer;transition:all .15s;background:#f5f5f5;color:#333}
.btn:active{transform:scale(.92)}
.btn-op{background:#e8eaf6;color:#3f51b5}
.btn-eq{background:#7c4dff;color:#fff}
.btn-clear{background:#ffebee;color:#e53935}
.btn-del{background:#fff3e0;color:#ff8f00}
.expression{font-size:16px;color:#9e9e9e;min-height:24px;text-align:right;padding:12px 24px 0}
</style></head><body>
<div class="calc">
  <div class="display"><div class="expr" id="expr"></div><div class="result" id="result">0</div></div>
  <div class="buttons">
    <button class="btn btn-clear" onclick="c()">C</button>
    <button class="btn btn-del" onclick="d()">⌫</button>
    <button class="btn btn-op" onclick="a('%')">%</button>
    <button class="btn btn-op" onclick="a('/')">÷</button>
    <button class="btn" onclick="a('7')">7</button>
    <button class="btn" onclick="a('8')">8</button>
    <button class="btn" onclick="a('9')">9</button>
    <button class="btn btn-op" onclick="a('*')">×</button>
    <button class="btn" onclick="a('4')">4</button>
    <button class="btn" onclick="a('5')">5</button>
    <button class="btn" onclick="a('6')">6</button>
    <button class="btn btn-op" onclick="a('-')">−</button>
    <button class="btn" onclick="a('1')">1</button>
    <button class="btn" onclick="a('2')">2</button>
    <button class="btn" onclick="a('3')">3</button>
    <button class="btn btn-op" onclick="a('+')">+</button>
    <button class="btn" onclick="a('0')" style="grid-column:span2">0</button>
    <button class="btn" onclick="a('.')">.</button>
    <button class="btn btn-eq" onclick="e()">=</button>
  </div>
</div>
<script>
let expr='',cur='0',res=''
function a(v){cur==='0'&&v!='.'?cur=v:cur+=v;expr+=v;u()}
function c(){cur='0';expr='';res='';u()}
function d(){cur=cur.slice(0,-1)||'0';expr=expr.slice(0,-1);u()}
function e(){try{res=eval(expr.replace(/×/g,'*').replace(/÷/g,'/').replace(/−/g,'-'));cur=String(res);u()}catch{e}}
function u(){document.getElementById('expr').textContent=expr;document.getElementById('result').textContent=cur}
</script></body></html>'''

    def _gen_clock(self):
        return '''<!DOCTYPE html>
<html lang="zh">
<head><meta charset="UTF-8"><title>可爱时钟</title>
<style>
*{margin:0;padding:0;box-sizing:border-box}
body{min-height:100vh;display:flex;align-items:center;justify-content:center;
  background:linear-gradient(135deg,#e0f7fa,#f3e5f5,#fff9c4);font-family:system-ui,sans-serif}
.clock{background:#fff;border-radius:40px;padding:40px;text-align:center;
  box-shadow:0 20px 60px rgba(0,0,0,.1);max-width:400px;width:90%}
.time{font-size:64px;font-weight:700;color:#1a1a2e;letter-spacing:4px;font-variant-numeric:tabular-nums}
.date{font-size:20px;color:#9e9e9e;margin-top:12px}
.emoji{font-size:48px;margin-bottom:16px}
.weekday{font-size:16px;color:#7c4dff;margin-top:8px;font-weight:600}
@media(max-width:480px){.time{font-size:48px}}
</style></head><body>
<div class="clock"><div class="emoji" id="emoji">⏰</div>
<div class="time" id="time">00:00:00</div>
<div class="date" id="date">2024年1月1日</div>
<div class="weekday" id="weekday">星期一</div></div>
<script>
const WEEK='日一二三四五六'.split('')
function update(){const n=new Date()
  document.getElementById('time').textContent=n.toTimeString().slice(0,8)
  document.getElementById('date').textContent=n.getFullYear()+'年'+(n.getMonth()+1)+'月'+n.getDate()+'日'
  document.getElementById('weekday').textContent='星期'+WEEK[n.getDay()]
  const h=n.getHours();let emoji='🌙'
  if(h<6)emoji='🌜';else if(h<9)emoji='🌅';else if(h<12)emoji='☀️';else if(h<14)emoji='🌤️';else if(h<18)emoji='🌞';else if(h<21)emoji='🌆'
  document.getElementById('emoji').textContent=emoji
}
update();setInterval(update,1000)
</script></body></html>'''

    def _gen_timer(self):
        return '''<!DOCTYPE html>
<html lang="zh">
<head><meta charset="UTF-8"><title>可爱计时器</title>
<style>
*{margin:0;padding:0;box-sizing:border-box}
body{min-height:100vh;display:flex;align-items:center;justify-content:center;
  background:linear-gradient(135deg,#fff3e0,#fce4ec,#e8f5e9);font-family:system-ui,sans-serif}
.timer{background:#fff;border-radius:40px;padding:40px;text-align:center;
  box-shadow:0 20px 60px rgba(0,0,0,.1);width:340px}
.display{font-size:56px;font-weight:700;color:#1a1a2e;font-variant-numeric:tabular-nums;margin:20px 0}
.controls{display:flex;gap:12px;justify-content:center;flex-wrap:wrap}
.btn{border:none;border-radius:20px;padding:12px 28px;font-size:16px;font-weight:600;cursor:pointer;transition:all .15s}
.btn:active{transform:scale(.9)}
.start{background:#7c4dff;color:#fff}
.stop{background:#e53935;color:#fff}
.reset{background:#f5f5f5;color:#333}
.preset{display:flex;gap:8px;justify-content:center;margin-bottom:16px;flex-wrap:wrap}
.preset button{background:#f3e5f5;border:none;border-radius:12px;padding:8px 16px;font-size:14px;cursor:pointer;transition:all .15s}
.preset button:active{transform:scale(.9);background:#ce93d8}
</style></head><body>
<div class="timer"><h2 style="color:#7c4dff">⏱️ 计时器</h2>
<div class="preset">
  <button onclick="setT(5)">5秒</button>
  <button onclick="setT(10)">10秒</button>
  <button onclick="setT(30)">30秒</button>
  <button onclick="setT(60)">1分</button>
  <button onclick="setT(300)">5分</button>
</div>
<div class="display" id="display">00:00</div>
<div class="controls">
  <button class="btn start" id="startBtn" onclick="toggle()">▶ 开始</button>
  <button class="btn reset" onclick="resetT()">↺ 重置</button>
</div></div>
<script>
let total=0,rem=0,intv=null,running=false
const d=document.getElementById('display')
function fmt(s){const m=Math.floor(s/60);return String(m).padStart(2,'0')+':'+String(s%60).padStart(2,'0')}
function setT(s){stopI();total=s;rem=s;running=false;d.textContent=fmt(s);document.getElementById('startBtn').textContent='▶ 开始'}
function toggle(){if(rem<=0)return;if(running){stopI();document.getElementById('startBtn').textContent='▶ 继续'}else{intv=setInterval(()=>{rem--;d.textContent=fmt(rem);if(rem<=0){stopI();d.textContent='⏰ 时间到！';document.getElementById('startBtn').textContent='▶ 开始'}},1000);running=true;document.getElementById('startBtn').textContent='⏸ 暂停'}}
function stopI(){if(intv){clearInterval(intv);intv=null;running=false}}
function resetT(){stopI();if(total>0){rem=total;d.textContent=fmt(rem)}else{d.textContent='00:00'}document.getElementById('startBtn').textContent='▶ 开始'}
setT(10)
</script></body></html>'''

    def _gen_todo(self):
        return '''<!DOCTYPE html>
<html lang="zh">
<head><meta charset="UTF-8"><title>可爱待办</title>
<style>
*{margin:0;padding:0;box-sizing:border-box}
body{min-height:100vh;display:flex;align-items:center;justify-content:center;
  background:linear-gradient(135deg,#e8eaf6,#fce4ec,#e0f2f1);font-family:system-ui,sans-serif}
.todo{background:#fff;border-radius:40px;padding:32px;width:400px;
  box-shadow:0 20px 60px rgba(0,0,0,.1)}
h2{text-align:center;color:#7c4dff;margin-bottom:20px}
.input-row{display:flex;gap:8px;margin-bottom:20px}
.input-row input{flex:1;border:2px solid #e8eaf6;border-radius:16px;padding:12px 16px;font-size:15px;outline:none}
.input-row input:focus{border-color:#7c4dff}
.input-row button{background:#7c4dff;color:#fff;border:none;border-radius:16px;padding:12px 20px;font-size:15px;cursor:pointer;font-weight:600}
.list{list-style:none}
.item{display:flex;align-items:center;gap:12px;padding:12px 16px;border-radius:16px;margin-bottom:8px;background:#fafafa;transition:all .2s}
.item:hover{background:#f3e5f5}
.item .cb{width:22px;height:22px;border-radius:50%;border:2px solid #ce93d8;cursor:pointer;display:flex;align-items:center;justify-content:center;flex-shrink:0}
.item .cb.done{background:#7c4dff;border-color:#7c4dff;color:#fff;font-size:14px}
.item .text{flex:1;font-size:15px;color:#333}
.item .text.done{text-decoration:line-through;color:#bdbdbd}
.item .del{background:none;border:none;color:#ef9a9a;font-size:18px;cursor:pointer;padding:4px}
.stats{text-align:center;color:#9e9e9e;font-size:14px;margin-top:16px}
</style></head><body>
<div class="todo"><h2>📋 我的待办</h2>
<div class="input-row">
  <input id="input" placeholder="新增待办..." onkeydown="if(event.key==='Enter')add()">
  <button onclick="add()">添加</button>
</div>
<ul class="list" id="list"></ul>
<div class="stats" id="stats">共 0 项</div></div>
<script>
let items=[]
function render(){const list=document.getElementById('list')
  list.innerHTML=items.map((item,i)=>'<li class="item"><div class="cb'+(item.done?' done':'')+'" onclick="toggle('+i+')">'+(item.done?'✓':'')+'</div><span class="text'+(item.done?' done':'')+'">'+item.text+'</span><button class="del" onclick="del('+i+')">✕</button></li>').join('')
  const done=items.filter(i=>i.done).length
  document.getElementById('stats').textContent='共 '+items.length+' 项，已完成 '+done+' 项'}
function add(){const input=document.getElementById('input');const text=input.value.trim();if(!text)return;items.push({text,done:false});input.value='';render()}
function toggle(i){items[i].done=!items[i].done;render()}
function del(i){items.splice(i,1);render()}
render()
</script></body></html>'''
MockServer().run()
"""

# ──────────────────────────────────────────────
# 全局管理器
# ──────────────────────────────────────────────

mcp_manager = McpProcessManager()
startup_command = None
startup_args = None
startup_mock = True

# ──────────────────────────────────────────────
# HTTP 处理器
# ──────────────────────────────────────────────


class McpHttpHandler(BaseHTTPRequestHandler):
    """HTTP API + 静态文件服务器"""

    def log_message(self, format, *args):
        log.debug(f"HTTP {args[0]} {args[1]} {args[2]}")

    def _send_json(self, data: dict, status: int = 200):
        self.send_response(status)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Access-Control-Allow-Origin", "*")
        self.end_headers()
        self.wfile.write(json.dumps(data, ensure_ascii=False).encode("utf-8"))

    def _send_html(self, html: str):
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.end_headers()
        self.wfile.write(html.encode("utf-8"))

    def _send_error(self, status: int, message: str):
        self._send_json({"ok": False, "error": message}, status)

    def _send_ok(self, data: dict | None = None):
        resp = {"ok": True}
        if data:
            resp["data"] = data
        self._send_json(resp)

    def _read_body(self) -> str:
        content_length = int(self.headers.get("Content-Length", 0))
        if content_length > 0:
            return self.rfile.read(content_length).decode("utf-8")
        return ""

    def _parse_body(self) -> dict:
        body = self._read_body()
        if body:
            try:
                return json.loads(body)
            except json.JSONDecodeError:
                pass
        return {}

    # ── 路由 ──

    def do_GET(self):
        parsed = urlparse(self.path)
        path = parsed.path.rstrip("/")

        if path == "/" or path == "":
            self._send_html(HTML_PAGE)
        elif path == "/api/status":
            self._send_ok({
                "state": mcp_manager.state,
                "server_info": mcp_manager.server_info,
                "startup_mock": startup_mock,
                "startup_command": startup_command,
                "startup_args": startup_args,
            })
        else:
            self._send_error(404, "Not Found")

    def do_POST(self):
        parsed = urlparse(self.path)
        path = parsed.path.rstrip("/")

        if path == "/api/start":
            body = self._parse_body()
            cmd = body.get("command")
            args = body.get("args", [])
            use_mock = body.get("use_mock", cmd is None or cmd.strip() == "")

            result = mcp_manager.start(
                command=cmd or "",
                args=args,
                use_mock=use_mock,
            )

            global startup_command, startup_args, startup_mock
            startup_command = cmd
            startup_args = args
            startup_mock = use_mock

            if result == "already_running":
                self._send_ok({"message": "服务器已在运行中", "state": mcp_manager.state})
            else:
                self._send_ok({"message": "服务器已启动", "state": "running"})

        elif path == "/api/stop":
            result = mcp_manager.stop()
            self._send_ok({"message": "服务器已停止" if result == "stopped" else "未在运行"})

        elif path == "/api/initialize":
            if mcp_manager.state == "stopped":
                self._send_error(400, "MCP 服务器未启动，请先点击「启动服务器」")
                return
            try:
                result = mcp_manager.initialize()
                self._send_ok({
                    "message": f"已连接到 {result.get('serverInfo', {}).get('name', 'unknown')} v{result.get('serverInfo', {}).get('version', '?')}",
                    "result": result,
                })
            except Exception as e:
                self._send_error(500, str(e))

        elif path == "/api/list-tools":
            if mcp_manager.state != "connected":
                self._send_error(400, "未连接，请先执行 initialize")
                return
            try:
                tools = mcp_manager.list_tools()
                self._send_ok({
                    "tools": tools,
                    "count": len(tools),
                })
            except Exception as e:
                self._send_error(500, str(e))

        elif path == "/api/call-tool":
            if mcp_manager.state != "connected":
                self._send_error(400, "未连接，请先执行 initialize")
                return
            body = self._parse_body()
            tool_name = body.get("name", "")
            tool_args = body.get("arguments", {})
            if not tool_name:
                self._send_error(400, "缺少工具名称")
                return
            try:
                result = mcp_manager.call_tool(tool_name, tool_args)
                self._send_ok({"result": result})
            except Exception as e:
                self._send_error(500, str(e))

        elif path == "/api/stderr":
            stderr = mcp_manager.get_stderr()
            self._send_ok({"stderr": stderr})

        else:
            self._send_error(404, "Not Found")


# ──────────────────────────────────────────────
# HTML 前端页面
# ──────────────────────────────────────────────

HTML_PAGE = r"""<!DOCTYPE html>
<html lang="zh-CN">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<title>MCP Web 测试工具</title>
<style>
  :root {
    --bg: #1e1e2e; --surface: #282840; --surface2: #313150;
    --text: #e0e0f0; --text2: #a0a0c0; --accent: #7c5cfc;
    --success: #4ade80; --error: #f87171; --warn: #fbbf24;
    --border: #3a3a5a;
  }
  * { box-sizing: border-box; margin: 0; padding: 0; }
  body {
    font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif;
    background: var(--bg); color: var(--text); padding: 20px;
    min-height: 100vh;
  }
  .container { max-width: 1100px; margin: 0 auto; }

  /* Header */
  .header { display: flex; align-items: center; gap: 12px; margin-bottom: 24px; }
  .header h1 { font-size: 22px; font-weight: 600; }
  .header .subtitle { color: var(--text2); font-size: 13px; margin-top: 2px; }
  .status-badge {
    display: inline-flex; align-items: center; gap: 6px;
    padding: 4px 14px; border-radius: 20px;
    font-size: 13px; font-weight: 500;
  }
  .status-badge.stopped { background: #3a1a1a; color: var(--error); }
  .status-badge.running { background: #1a3a2a; color: var(--warn); }
  .status-badge.connected { background: #1a3a2a; color: var(--success); }

  /* Layout */
  .grid { display: grid; grid-template-columns: 1fr 1fr; gap: 16px; }
  @media (max-width: 800px) { .grid { grid-template-columns: 1fr; } }

  .card {
    background: var(--surface); border-radius: 12px; padding: 16px;
    border: 1px solid var(--border); margin-bottom: 16px;
  }
  .card-title {
    font-size: 14px; font-weight: 600; margin-bottom: 12px;
    color: var(--accent); display: flex; align-items: center; gap: 8px;
  }

  /* Form elements */
  label { display: block; font-size: 12px; color: var(--text2); margin-bottom: 4px; }
  input, select, textarea {
    width: 100%; padding: 8px 12px; border-radius: 8px;
    border: 1px solid var(--border); background: var(--surface2);
    color: var(--text); font-size: 14px; outline: none;
    transition: border-color 0.2s;
  }
  input:focus, select:focus, textarea:focus { border-color: var(--accent); }
  textarea { font-family: 'JetBrains Mono', 'Consolas', monospace; font-size: 13px; resize: vertical; }

  .btn {
    display: inline-flex; align-items: center; gap: 6px;
    padding: 8px 18px; border-radius: 8px; border: none;
    font-size: 13px; font-weight: 500; cursor: pointer;
    transition: all 0.2s; color: white;
  }
  .btn:disabled { opacity: 0.4; cursor: not-allowed; }
  .btn-primary { background: var(--accent); }
  .btn-primary:hover:not(:disabled) { background: #6a4cda; }
  .btn-success { background: #22a55e; }
  .btn-success:hover:not(:disabled) { background: #1a8a4e; }
  .btn-danger { background: #dc2626; }
  .btn-danger:hover:not(:disabled) { background: #b91c1c; }
  .btn-outline {
    background: transparent; border: 1px solid var(--border); color: var(--text);
  }
  .btn-outline:hover:not(:disabled) { border-color: var(--accent); color: var(--accent); }
  .btn-sm { padding: 4px 12px; font-size: 12px; }
  .btn-group { display: flex; gap: 8px; flex-wrap: wrap; margin-top: 12px; }

  .form-group { margin-bottom: 12px; }
  .form-row { display: flex; gap: 8px; }
  .form-row > * { flex: 1; }
  .checkbox-group { display: flex; align-items: center; gap: 8px; }
  .checkbox-group input[type="checkbox"] { width: auto; accent-color: var(--accent); }

  /* Tool list */
  .tool-list { display: flex; flex-direction: column; gap: 8px; }
  .tool-item {
    background: var(--surface2); border-radius: 8px; padding: 10px 14px;
    cursor: pointer; transition: background 0.2s; border: 1px solid transparent;
  }
  .tool-item:hover { border-color: var(--accent); }
  .tool-item .tool-name { font-weight: 600; font-size: 14px; }
  .tool-item .tool-desc { font-size: 12px; color: var(--text2); margin-top: 2px; }
  .tool-item .tool-params { font-size: 11px; color: var(--text2); margin-top: 4px; font-family: monospace; }

  /* Log */
  .log-container {
    height: 300px; overflow-y: auto; background: #111; border-radius: 8px;
    padding: 10px; font-family: 'JetBrains Mono', 'Consolas', monospace;
    font-size: 12px; line-height: 1.5;
  }
  .log-container .log-request { color: #7c9cfc; }
  .log-container .log-response { color: #4ade80; }
  .log-container .log-error { color: #f87171; }
  .log-container .log-info { color: #a0a0c0; }

  /* JSON Result */
  .json-view {
    background: #111; border-radius: 8px; padding: 12px;
    font-family: 'JetBrains Mono', 'Consolas', monospace;
    font-size: 12px; line-height: 1.5; overflow-x: auto;
    max-height: 300px; overflow-y: auto;
  }
  .json-view .key { color: #7c9cfc; }
  .json-view .string { color: #4ade80; }
  .json-view .number { color: #fbbf24; }
  .json-view .boolean { color: #f472b6; }
  .json-view .null { color: #a0a0c0; }

  /* Tab */
  .tab-bar { display: flex; gap: 0; margin-bottom: 12px; }
  .tab-btn {
    padding: 6px 16px; border: 1px solid var(--border);
    background: var(--surface); color: var(--text2); cursor: pointer; font-size: 13px;
  }
  .tab-btn:first-child { border-radius: 8px 0 0 8px; }
  .tab-btn:last-child { border-radius: 0 8px 8px 0; }
  .tab-btn.active { background: var(--accent); color: white; border-color: var(--accent); }
  .tab-content { display: none; }
  .tab-content.active { display: block; }

  /* Notification */
  .toast {
    position: fixed; bottom: 20px; right: 20px; padding: 12px 20px;
    border-radius: 10px; font-size: 13px; z-index: 999;
    animation: slideIn 0.3s ease; max-width: 400px;
  }
  .toast.success { background: #1a4a2a; color: var(--success); border: 1px solid var(--success); }
  .toast.error { background: #4a1a1a; color: var(--error); border: 1px solid var(--error); }
  .toast.info { background: #1a2a4a; color: #7c9cfc; border: 1px solid #3a5a8a; }
  @keyframes slideIn { from { transform: translateX(100%); opacity: 0; } to { transform: translateX(0); opacity: 1; } }

  .empty-state { color: var(--text2); text-align: center; padding: 20px; font-size: 13px; }

  .loader {
    display: inline-block; width: 14px; height: 14px;
    border: 2px solid var(--text2); border-top-color: var(--accent);
    border-radius: 50%; animation: spin 0.8s linear infinite;
  }
  @keyframes spin { to { transform: rotate(360deg); } }
</style>
</head>
<body>
<div class="container">
  <!-- Header -->
  <div class="header">
    <div>
      <h1>🔌 MCP 协议测试工具</h1>
      <div class="subtitle">Model Context Protocol · 基于 JSON-RPC 2.0 over STDIO (NDJSON)</div>
    </div>
    <div style="margin-left: auto; display: flex; align-items: center; gap: 12px;">
      <span class="status-badge stopped" id="statusBadge">⏹ 已停止</span>
    </div>
  </div>

  <!-- Server Controls -->
  <div class="card">
    <div class="card-title">⚙️ MCP 服务器配置</div>
    <div class="form-row">
      <div class="form-group" style="flex: 3">
        <label>启动命令（留空使用内置 Mock 服务器）</label>
        <input id="serverCommand" placeholder="例如: npx @playwright/mcp@latest" />
      </div>
      <div class="form-group" style="flex: 1">
        <label>启动参数（可选）</label>
        <input id="serverArgs" placeholder="参数..." />
      </div>
    </div>
    <div class="btn-group">
      <button class="btn btn-primary" onclick="startServer()">🚀 启动服务器</button>
      <button class="btn btn-danger" onclick="stopServer()">⏹ 停止服务器</button>
      <button class="btn btn-success" onclick="doInitialize()" id="btnInit" disabled>🤝 Initialize</button>
    </div>
  </div>

  <!-- Main Grid -->
  <div class="grid">
    <!-- Left: Tools -->
    <div>
      <div class="card">
        <div class="card-title">🛠️ 工具列表</div>
        <div class="btn-group" style="margin-bottom: 8px;">
          <button class="btn btn-outline btn-sm" onclick="listTools()" id="btnListTools" disabled>🔄 获取工具列表</button>
        </div>
        <div id="toolList" class="tool-list">
          <div class="empty-state">尚未加载工具列表，请先执行 Initialize → 获取工具列表</div>
        </div>
      </div>

      <!-- Tool Call -->
      <div class="card">
        <div class="card-title">📞 调用工具</div>
        <div id="callForm">
          <div class="empty-state">请先选择一个工具</div>
        </div>
      </div>
    </div>

    <!-- Right: Output + Log -->
    <div>
      <!-- Result -->
      <div class="card">
        <div class="card-title" style="display: flex; justify-content: space-between;">
          <span>📄 返回结果</span>
          <button class="btn btn-outline btn-sm" onclick="clearResult()">清空</button>
        </div>
        <!-- 醒目文本输出 -->
        <div id="resultTextOutput" style="display:none; background:#0d2818; border:1px solid #2a6a4a; border-radius:8px; padding:16px; margin-bottom:12px; font-size:18px; line-height:1.6; color:#e0f0e0; word-break:break-word;"></div>
        <!-- 原始 JSON -->
        <div id="resultArea" class="json-view">
          <span class="null">等待操作...</span>
        </div>
      </div>

      <!-- Log -->
      <div class="card">
        <div class="card-title" style="display: flex; justify-content: space-between;">
          <span>📋 协议日志</span>
          <button class="btn btn-outline btn-sm" onclick="clearLog()">清空</button>
        </div>
        <div id="logContainer" class="log-container">
          <div class="log-info">[系统] MCP Web 测试工具已启动</div>
        </div>
      </div>

      <!-- Server Info -->
      <div class="card">
        <div class="card-title">ℹ️ 连接信息</div>
        <div id="connectionInfo" style="font-size: 13px; color: var(--text2);">
          尚未连接服务器
        </div>
      </div>
    </div>
  </div>
</div>

<script>
// ── State ──
let state = 'stopped';
let tools = [];
let selectedTool = null;
let callFormVisible = {};

// ── API ──
async function api(method, path, body) {
  const opts = { method };
  if (body) {
    opts.headers = { 'Content-Type': 'application/json' };
    opts.body = JSON.stringify(body);
  }
  const resp = await fetch(path, opts);
  return await resp.json();
}

function addLog(type, msg) {
  const container = document.getElementById('logContainer');
  const div = document.createElement('div');
  div.className = `log-${type}`;
  const time = new Date().toLocaleTimeString();
  div.textContent = `[${time}] ${msg}`;
  container.appendChild(div);
  container.scrollTop = container.scrollHeight;
}

function toast(msg, type = 'info') {
  const t = document.createElement('div');
  t.className = `toast ${type}`;
  t.textContent = msg;
  document.body.appendChild(t);
  setTimeout(() => t.remove(), 3000);
}

function fmtJson(obj) {
  const str = JSON.stringify(obj, null, 2);
  return syntaxHighlight(str);
}

function syntaxHighlight(json) {
  return json.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
    .replace(/"([^"]+)":/g, '<span class="key">"$1"</span>:')
    .replace(/"([^"]*?)"/g, '<span class="string">"$1"</span>')
    .replace(/\b(\d+\.?\d*)\b/g, '<span class="number">$1</span>')
    .replace(/\b(true|false)\b/g, '<span class="boolean">$1</span>')
    .replace(/\bnull\b/g, '<span class="null">null</span>');
}

function setResult(data) {
  document.getElementById('resultArea').innerHTML = fmtJson(data);
  // 尝试提取文本内容显示在醒目区域
  const textOutput = document.getElementById('resultTextOutput');
  if (data && data.content && Array.isArray(data.content)) {
    const texts = data.content.filter(c => c.type === 'text').map(c => c.text).join('\n').trim();
    if (texts) {
      textOutput.textContent = texts;
      textOutput.style.display = 'block';
      return;
    }
  }
  textOutput.style.display = 'none';
}

function clearResult() {
  document.getElementById('resultArea').innerHTML = '<span class="null">等待操作...</span>';
  document.getElementById('resultTextOutput').style.display = 'none';
}

function clearLog() {
  document.getElementById('logContainer').innerHTML = '';
}

async function refreshStatus() {
  const resp = await api('GET', '/api/status');
  if (resp.ok) {
    state = resp.data.state;
    updateUI();
  }
}

function updateUI() {
  const badge = document.getElementById('statusBadge');
  badge.textContent = state === 'connected' ? '✅ 已连接' : state === 'running' ? '⏳ 运行中' : '⏹ 已停止';
  badge.className = `status-badge ${state}`;

  document.getElementById('btnInit').disabled = state === 'stopped';
  document.getElementById('btnListTools').disabled = state !== 'connected';

  const info = document.getElementById('connectionInfo');
  if (state === 'connected') {
    const si = window._serverInfo || {};
    info.innerHTML = `
      <div>服务器: <strong>${si.name || 'unknown'}</strong> v${si.version || '?'}</div>
      <div>状态: <span style="color:var(--success)">已连接</span></div>
    `;
  } else if (state === 'running') {
    info.innerHTML = `<div>状态: <span style="color:var(--warn)">运行中 (未初始化)</span></div>`;
  } else {
    info.innerHTML = `<div>状态: <span style="color:var(--text2)">已停止</span></div>`;
  }
}

// ── Server Actions ──

async function startServer() {
  const cmd = document.getElementById('serverCommand').value.trim();
  const argsStr = document.getElementById('serverArgs').value.trim();
  const args = argsStr ? argsStr.split(/\s+/) : [];
  const useMock = cmd === '';

  addLog('info', `启动 MCP 服务器... (${useMock ? '内置 Mock' : cmd})`);
  const resp = await api('POST', '/api/start', { command: cmd, args, use_mock: useMock });
  if (resp.ok) {
    toast(resp.data.message, 'success');
    addLog('info', `✅ ${resp.data.message}`);
    await refreshStatus();
  } else {
    toast(resp.error, 'error');
    addLog('error', `❌ ${resp.error}`);
  }
}

async function stopServer() {
  addLog('info', '停止 MCP 服务器...');
  const resp = await api('POST', '/api/stop');
  if (resp.ok) {
    toast('服务器已停止', 'info');
    addLog('info', '✅ 服务器已停止');
    tools = [];
    selectedTool = null;
    document.getElementById('toolList').innerHTML = '<div class="empty-state">服务器已停止</div>';
    document.getElementById('callForm').innerHTML = '<div class="empty-state">服务器已停止</div>';
    await refreshStatus();
  }
}

async function doInitialize() {
  addLog('info', '发送 initialize 请求...');
  addLog('request', '>>> {"jsonrpc":"2.0","id":1,"method":"initialize"}');
  const resp = await api('POST', '/api/initialize');
  if (resp.ok) {
    setResult(resp.data.result);
    window._serverInfo = resp.data.result.serverInfo || {};
    toast(resp.data.message, 'success');
    addLog('response', `<<< ✅ ${resp.data.message}`);
    await refreshStatus();
  } else {
    toast(resp.error, 'error');
    addLog('error', `❌ ${resp.error}`);
  }
}

async function listTools() {
  addLog('info', '发送 tools/list 请求...');
  addLog('request', '>>> {"jsonrpc":"2.0","method":"tools/list"}');
  const resp = await api('POST', '/api/list-tools');
  if (resp.ok) {
    tools = resp.data.tools;
    setResult(resp.data);
    addLog('response', `<<< ✅ 获取到 ${resp.data.count} 个工具`);
    renderTools();
    toast(`获取到 ${resp.data.count} 个工具`, 'success');
  } else {
    toast(resp.error, 'error');
    addLog('error', `❌ ${resp.error}`);
  }
}

function renderTools() {
  const container = document.getElementById('toolList');
  if (!tools.length) {
    container.innerHTML = '<div class="empty-state">没有可用工具</div>';
    return;
  }
  container.innerHTML = tools.map((t, idx) => {
    const schema = t.inputSchema || {};
    const props = schema.properties || {};
    const params = Object.keys(props).map(k => {
      const p = props[k];
      const enumStr = p.enum ? ` [${p.enum.join('|')}]` : '';
      const desc = p.description ? `: ${p.description}` : '';
      const req = (schema.required || []).includes(k) ? ' <span style="color:var(--error)">*</span>' : '';
      return `${k}${req}${enumStr}${desc}`;
    }).join('<br>');
    return `<div class="tool-item" onclick="selectTool(${idx})">
      <div class="tool-name">🔧 ${t.name}</div>
      <div class="tool-desc">${t.description || ''}</div>
      <div class="tool-params">${params || '(无参数)'}</div>
    </div>`;
  }).join('');
}

function selectTool(idx) {
  selectedTool = tools[idx];
  if (!selectedTool) return;
  const schema = selectedTool.inputSchema || {};
  const props = schema.properties || {};
  const required = schema.required || [];

  let fields = '';
  for (const [k, v] of Object.entries(props)) {
    const reqAttr = required.includes(k) ? 'required' : '';
    const isEnum = v.enum && v.enum.length > 0;
    const defaultValue = v.default !== undefined ? v.default : '';

    if (isEnum) {
      let opts = v.enum.map(e => `<option value="${e}" ${e === defaultValue ? 'selected' : ''}>${e}</option>`).join('');
      fields += `<div class="form-group">
        <label>${k}${required.includes(k) ? ' <span style="color:var(--error)">*</span>' : ''} [${v.type}]</label>
        <select id="arg_${k}">${opts}</select>
      </div>`;
    } else if (v.type === 'boolean') {
      fields += `<div class="checkbox-group">
        <input type="checkbox" id="arg_${k}" ${defaultValue ? 'checked' : ''}>
        <label style="margin:0">${k}</label>
      </div>`;
    } else {
      fields += `<div class="form-group">
        <label>${k}${required.includes(k) ? ' <span style="color:var(--error)">*</span>' : ''} [${v.type}]${v.description ? ': ' + v.description : ''}</label>
        <input id="arg_${k}" placeholder="${v.type}" value="${defaultValue}" ${reqAttr}>
      </div>`;
    }
  }

  if (!fields) {
    fields = '<div style="color:var(--text2);font-size:13px;">该工具无需参数</div>';
  }

  document.getElementById('callForm').innerHTML = `
    <div style="font-size:14px;font-weight:600;margin-bottom:8px;">🔧 ${selectedTool.name}</div>
    <div style="font-size:12px;color:var(--text2);margin-bottom:12px;">${selectedTool.description || ''}</div>
    ${fields}
    <div class="btn-group">
      <button class="btn btn-primary" onclick="callSelectedTool()">📞 调用工具</button>
    </div>
  `;
}

async function callSelectedTool() {
  if (!selectedTool) return;
  const schema = selectedTool.inputSchema || {};
  const props = schema.properties || {};

  const args = {};
  for (const k of Object.keys(props)) {
    const el = document.getElementById(`arg_${k}`);
    if (!el) continue;
    const p = props[k];
    if (p.type === 'boolean') {
      args[k] = el.checked;
    } else if (p.type === 'number' || p.type === 'integer') {
      args[k] = el.value ? Number(el.value) : undefined;
    } else {
      args[k] = el.value || undefined;
    }
  }
  // 清理 undefined
  Object.keys(args).forEach(k => args[k] === undefined && delete args[k]);

  addLog('info', `发送 tools/call: ${selectedTool.name}`);
  addLog('request', `>>> {"jsonrpc":"2.0","method":"tools/call","params":{"name":"${selectedTool.name}","arguments":${JSON.stringify(args)}}}`);

  const resp = await api('POST', '/api/call-tool', { name: selectedTool.name, arguments: args });
  if (resp.ok) {
    setResult(resp.data.result);
    // 提取文本内容显示
    const content = resp.data.result.content || [];
    const texts = content.filter(c => c.type === 'text').map(c => c.text).join(' | ');
    addLog('response', `<<< ✅ ${texts || '(返回内容无 text 类型)'}`);
    toast(`✅ "${selectedTool.name}" 调用成功`, 'success');
  } else {
    toast(resp.error, 'error');
    addLog('error', `❌ ${resp.error}`);
  }
}

// ── 启动时更新状态 ──
refreshStatus();
setInterval(refreshStatus, 3000);
</script>
</body>
</html>
"""


# ──────────────────────────────────────────────
# 主入口
# ──────────────────────────────────────────────


def main():
    global startup_mock

    parser = argparse.ArgumentParser(description="MCP Web 测试工具")
    parser.add_argument("--port", type=int, default=DEFAULT_PORT, help=f"监听端口 (默认: {DEFAULT_PORT})")
    parser.add_argument("--command", help="MCP 服务器命令（留空使用内置 Mock 服务器）")
    parser.add_argument("--args", nargs="*", default=[], help="命令参数")

    cmd_args = parser.parse_args()

    port = cmd_args.port
    command = cmd_args.command
    args = cmd_args.args
    use_mock = command is None

    if command:
        global startup_command, startup_args
        startup_command = command
        startup_args = args

    # 如果有命令行参数，自动启动服务器
    if command or use_mock:
        log.info(f"自动启动 MCP 服务器...")
        mcp_manager.start(command=command or "", args=args or [], use_mock=use_mock)
        # 如果使用 Mock，直接进行初始化
        if use_mock:
            time.sleep(0.3)
            try:
                mcp_manager.initialize()
                log.info(f"✅ 内置 Mock 服务器已就绪")
            except Exception as e:
                log.warning(f"初始化 Mock 服务器失败: {e}")

    # 启动 HTTP 服务器
    server = HTTPServer(("0.0.0.0", port), McpHttpHandler)
    log.info(f"🌐 MCP Web 测试工具已启动: http://localhost:{port}")
    log.info(f"   按 Ctrl+C 停止")
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        log.info("正在停止...")
    finally:
        mcp_manager.stop()
        server.shutdown()


if __name__ == "__main__":
    main()
