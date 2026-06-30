#!/usr/bin/env python3
"""
qwen_assistant.py — 生产级千问 CLI 助手

功能：
  - 交互式对话（流式输出，上下文窗口管理）
  - 代码文件分析（多维度审查）
  - 对话历史持久化（SQLite）
  - 与电话桥接联动
  - 多模型切换（max/plus/turbo/coder/vl）
  - 会话管理（列出、删除、恢复历史会话）

启动：
  python3 qwen_assistant.py              # 交互模式
  python3 qwen_assistant.py "你的问题"     # 单次问答
  python3 qwen_assistant.py --file main.rs  # 分析文件
"""

from __future__ import annotations

import os
import sqlite3
import sys
import time
import uuid
import requests
from argparse import ArgumentParser
from datetime import datetime
from pathlib import Path


DB_PATH = Path.home() / ".atomcode" / "qwen-assistant.db"
DB_PATH.parent.mkdir(parents=True, exist_ok=True)

MODELS = {
    "max": "qwen-max", "plus": "qwen-plus", "turbo": "qwen-turbo",
    "coder": "qwen-coder-plus", "vl": "qwen-vl-plus",
}
SYSTEM_PROMPT = "你是一个专业的编程助手。回答简洁准确，优先给出可直接运行的代码。使用中文。"
MAX_CONTEXT = 20


def _require_api_key() -> str:
    key = os.getenv("DASHSCOPE_API_KEY", "")
    if not key:
        print("❌ 请设置 DASHSCOPE_API_KEY")
        print("   获取: https://bailian.console.aliyun.com/")
        print("   设置: export DASHSCOPE_API_KEY='sk-xxx'")
        sys.exit(1)
    return key


def _get_db() -> sqlite3.Connection:
    conn = sqlite3.connect(str(DB_PATH))
    conn.row_factory = sqlite3.Row
    conn.execute("PRAGMA journal_mode=WAL")
    conn.execute("""CREATE TABLE IF NOT EXISTS sessions (
        id TEXT PRIMARY KEY, model TEXT, created_at REAL,
        title TEXT, msg_count INTEGER DEFAULT 0
    )""")
    conn.execute("""CREATE TABLE IF NOT EXISTS messages (
        id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT,
        role TEXT, content TEXT, ts REAL,
        FOREIGN KEY(session_id) REFERENCES sessions(id)
    )""")
    conn.commit()
    return conn


class QwenAssistant:
    def __init__(self, model: str = "plus") -> None:
        from openai import OpenAI
        self.client = OpenAI(api_key=_require_api_key(),
                             base_url="https://dashscope.aliyuncs.com/compatible-mode/v1")
        resolved = MODELS.get(model)
        if resolved is None:
            print(f"⚠️ 未知模型名 '{model}'，可用: {', '.join(f'{k}({v})' for k,v in MODELS.items())}")
            print(f"   回退至默认模型 'plus' → qwen-plus")
            resolved = "qwen-plus"
        self.model = resolved
        self.db = _get_db()
        self.sid = uuid.uuid4().hex[:12]
        self.db.execute("INSERT INTO sessions (id, model, created_at, title) VALUES (?,?,?,?)",
                        (self.sid, self.model, time.time(), "新会话"))
        self.db.commit()

    def chat(self, text: str, stream: bool = True) -> str:
        self.db.execute("INSERT INTO messages (session_id, role, content, ts) VALUES (?,?,?,?)",
                        (self.sid, "user", text, time.time()))
        msgs = self.db.execute(
            "SELECT role, content FROM messages WHERE session_id = ? ORDER BY id DESC LIMIT ?",
            (self.sid, MAX_CONTEXT * 2)).fetchall()
        msgs.reverse()
        messages = [{"role": "system", "content": SYSTEM_PROMPT}]
        for m in msgs:
            messages.append({"role": m["role"], "content": m["content"]})
        kwargs = {"model": self.model, "messages": messages, "temperature": 0.7, "max_tokens": 4096}
        try:
            if stream:
                kwargs["stream"] = True
                resp = self.client.chat.completions.create(**kwargs)
                full = ""
                for chunk in resp:
                    d = chunk.choices[0].delta if chunk.choices else None
                    if d and d.content:
                        full += d.content
                        print(d.content, end="", flush=True)
                print()
            else:
                kwargs["stream"] = False
                resp = self.client.chat.completions.create(**kwargs)
                full = resp.choices[0].message.content
                print(full)
        except Exception as e:
            print(f"\n❌ API 请求失败: {e}")
            print("   请检查 DASHSCOPE_API_KEY 是否正确、模型名是否有效、网络是否可达")
            return f"ERROR: {e}"
        self.db.execute("INSERT INTO messages (session_id, role, content, ts) VALUES (?,?,?,?)",
                        (self.sid, "assistant", full, time.time()))
        title = text[:40] + ("…" if len(text) > 40 else "")
        self.db.execute("UPDATE sessions SET title=?, msg_count=msg_count+1 WHERE id=?",
                        (title, self.sid))
        self.db.commit()
        return full

    def analyze(self, path: str) -> str:
        if not os.path.isfile(path):
            return f"❌ 文件不存在: {path}"
        try:
            with open(path, "r", encoding="utf-8") as f:
                content = f.read()
        except Exception as e:
            return f"❌ 读取失败: {e}"
        ext = os.path.splitext(path)[1]
        lang = {"rs": "Rust", "py": "Python", "js": "JavaScript", "ts": "TypeScript",
                "go": "Go", "java": "Java", "toml": "TOML", "md": "Markdown"}.get(ext.lstrip("."), "代码")
        prompt = (
            f"分析以下 {lang} 文件 ({path})：\n\n"
            f"```{ext.lstrip('.') if ext else ''}\n{content[:4000]}\n```\n\n"
            "请从以下维度分析：\n1. 主要功能\n2. 代码质量\n3. 潜在问题\n4. 改进建议\n保持简洁。")
        return self.chat(prompt)

    def list_sessions(self) -> list[dict]:
        rows = self.db.execute(
            "SELECT id, model, title, msg_count, created_at FROM sessions ORDER BY created_at DESC LIMIT 20"
        ).fetchall()
        return [dict(r) for r in rows]

    def load_session(self, sid: str) -> bool:
        row = self.db.execute("SELECT * FROM sessions WHERE id=?", (sid,)).fetchone()
        if not row:
            return False
        self.sid = sid
        self.model = row["model"]
        return True

    def delete_session(self, sid: str) -> bool:
        row = self.db.execute("SELECT id FROM sessions WHERE id=?", (sid,)).fetchone()
        if not row:
            return False
        self.db.execute("DELETE FROM messages WHERE session_id=?", (sid,))
        self.db.execute("DELETE FROM sessions WHERE id=?", (sid,))
        self.db.commit()
        return True

    def phone_notify(self, message: str, phone: str = "") -> None:
        phone = phone or os.getenv("NOTIFY_PHONE", "")
        if not phone:
            print("⚠️ 未设置 NOTIFY_PHONE")
            return
        try:
            port = os.getenv("PHONE_BRIDGE_PORT", "6000")
            r = requests.post(f"http://localhost:{port}/api/call/notify",
                              json={"phone": phone, "task": "千问分析", "status": "completed",
                                    "detail": message[:100]}, timeout=10,
                              headers={"Authorization": f"Bearer {os.getenv('PHONE_BRIDGE_AUTH_TOKEN', '')}"})
        except Exception as e:
    def phone_notify(self, message: str, phone: str = "") -> None:
        phone = phone or os.getenv("NOTIFY_PHONE", "")
        if not phone:
            print("⚠️ 未设置 NOTIFY_PHONE")
            return
        try:
            port = os.getenv("PHONE_BRIDGE_PORT", "6000")
            r = requests.post(f"http://localhost:{port}/api/call/notify",
                              json={"phone": phone, "task": "千问分析", "status": "completed",
                                    "detail": message[:100]}, timeout=10,
                              headers={"Authorization": f"Bearer {os.getenv('PHONE_BRIDGE_AUTH_TOKEN', '')}"})
            r.raise_for_status()
            body = r.json()
            if not body.get("ok"):
                print(f"⚠️ 电话通知失败: {body.get('err', '未知错误')}")
            else:
                print(f"📞 电话通知已发送 (trace: {body.get('trace', '?')})")
        except requests.exceptions.RequestException as e:
            print(f"⚠️ 电话桥接不可用: {e}")
        except Exception as e:
            print(f"⚠️ 电话通知异常: {e}")


def _interactive(a: QwenAssistant) -> None:
    cmds = {
        "/help": "显示帮助", "/exit": "退出",
        "/list": "列出历史会话", "/load <id>": "加载历史会话",
        "/file <路径>": "分析文件", "/model <名>": "切换模型",
        "/clear": "清空上下文", "/call <消息>": "电话通知",
        "/del <id>": "删除会话",
    }
    print(f"\n🤖 千问助手 ({a.model}) | 输入 /help 查看命令\n")
    while True:
        try:
            inp = input(">>> ").strip()
        except (EOFError, KeyboardInterrupt):
            print("\n👋 再见")
            break
        if not inp:
            continue
        if inp in ("/exit", "/quit"):
            break
        elif inp == "/help":
            for k, v in cmds.items():
                print(f"  {k:<20} {v}")
        elif inp == "/list":
            for s in a.list_sessions():
                t = datetime.fromtimestamp(s["created_at"]).strftime("%m-%d %H:%M")
                print(f"  {s['id'][:8]}  {s['model']:<12} {(s['title'] or '')[:30]:<30} {s['msg_count']}条  {t}")
        elif inp.startswith("/load "):
            sid = inp[6:].strip()
            print("✅ 已加载" if a.load_session(sid) else "❌ 未找到")
        elif inp.startswith("/del "):
            sid = inp[5:].strip()
            print("✅ 已删除" if a.delete_session(sid) else "❌ 未找到")
        elif inp.startswith("/file "):
            result = a.analyze(inp[6:].strip())
            if result.startswith("❌"):
                print(result)
        elif inp.startswith("/model "):
            m = inp[7:].strip()
            resolved = MODELS.get(m)
            if resolved is None:
                print(f"⚠️ 未知模型名 '{m}'，可用: {', '.join(f'{k}({v})' for k,v in MODELS.items())}")
            else:
                a.model = resolved
                print(f"🔄 切换至 {a.model}")
            result = a.analyze(inp[6:].strip())
            if result.startswith("❌"):
                print(result)
            m = inp[7:].strip()
            resolved = MODELS.get(m)
            if resolved is None:
                print(f"⚠️ 未知模型名 '{m}'，可用: {', '.join(f'{k}({v})' for k,v in MODELS.items())}")
            else:
                a.model = resolved
                print(f"🔄 切换至 {a.model}")
            a.sid = uuid.uuid4().hex[:12]
            a.db.execute("INSERT INTO sessions (id, model, title, created_at) VALUES (?,?,?,?)",
                         (a.sid, a.model, "新会话", time.time()))
            a.db.commit()
            print("🗑️ 新会话已创建")
        elif inp.startswith("/call "):
            a.phone_notify(inp[6:].strip())
        else:
            a.chat(inp)


def main() -> None:
    p = ArgumentParser(description="千问 CLI 助手")
    p.add_argument("prompt", nargs="*")
    p.add_argument("--model", "-m", default="plus")
    p.add_argument("--file", "-f")
    p.add_argument("--no-stream", action="store_true")
    p.add_argument("--call", action="store_true")
    p.add_argument("--list-models", action="store_true")
    args = p.parse_args()

    if args.list_models:
        for k, v in MODELS.items():
            print(f"  {k:<8} → {v}")
        return

    a = QwenAssistant(model=args.model)
    if args.file:
        result = a.analyze(args.file)
        if result.startswith("❌"):
            print(result)
        elif args.call:
            a.phone_notify("文件分析完成")
    elif args.prompt:
        result = a.chat(" ".join(args.prompt), stream=not args.no_stream)
        if not result.startswith("ERROR:") and args.call:
            a.phone_notify("分析完成")
    else:
        _interactive(a)


if __name__ == "__main__":
    main()
