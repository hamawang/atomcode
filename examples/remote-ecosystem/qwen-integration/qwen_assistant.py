#!/usr/bin/env python3
"""
qwen_assistant.py — 千问大模型 CLI 助手

功能：
  - 交互式对话（流式输出）
  - 代码文件分析
  - 与电话桥接联动（分析后自动语音播报）
  - 对话历史保存/加载
  - 多模型切换（qwen-max/plus/turbo/coder）

使用：
  python3 qwen_assistant.py                    # 交互模式
  python3 qwen_assistant.py "你的问题"          # 单次问答
  python3 qwen_assistant.py --file src/main.rs  # 分析文件
"""

import os
import sys
import json
import argparse
import logging
from datetime import datetime

logging.basicConfig(
    level=logging.INFO,
    format="%(asctime)s [%(levelname)s] %(message)s",
)
log = logging.getLogger("qwen-assistant")

# ── 配置 ──────────────────────────────────────────────────────────────

DASHSCOPE_API_KEY = os.getenv("DASHSCOPE_API_KEY", "")
DEFAULT_MODEL = os.getenv("QWEN_MODEL", "qwen-plus")

# ── API 客户端 ─────────────────────────────────────────────────────────

def get_client():
    """初始化千问 API 客户端"""
    if not DASHSCOPE_API_KEY:
        print("❌ 未设置 DASHSCOPE_API_KEY 环境变量")
        print("   获取: https://bailian.console.aliyun.com/")
        print("   设置: export DASHSCOPE_API_KEY='sk-xxx'")
        sys.exit(1)
    from openai import OpenAI
    return OpenAI(
        api_key=DASHSCOPE_API_KEY,
        base_url="https://dashscope.aliyuncs.com/compatible-mode/v1",
    )


# ── 核心类 ────────────────────────────────────────────────────────────

class QwenAssistant:
    """千问 AI 助手"""

    MODELS = {
        "max": "qwen-max",
        "plus": "qwen-plus",
        "turbo": "qwen-turbo",
        "coder": "qwen-coder-plus",
        "vl": "qwen-vl-plus",
    }

    SYSTEM_PROMPT = "你是一个专业的编程助手。回答简洁、准确，优先给出可直接运行的代码。使用中文回答。"

    def __init__(self, model: str = DEFAULT_MODEL):
        self.client = get_client()
        self.model = self.MODELS.get(model, model)
        self.history: list[dict] = []
        self.session_id = datetime.now().strftime("%Y%m%d_%H%M%S")

    def chat(self, message: str, stream: bool = True) -> str:
        """对话"""
        self.history.append({"role": "user", "content": message})

        messages = [{"role": "system", "content": self.SYSTEM_PROMPT}]
        # 取最近 20 条消息作为上下文，避免超长
        for msg in self.history[-20:]:
            messages.append(msg)

        kwargs = {
            "model": self.model,
            "messages": messages,
            "temperature": 0.7,
            "max_tokens": 4096,
        }

        if stream:
            kwargs["stream"] = True
            response = self.client.chat.completions.create(**kwargs)
            full_content = ""
            print(end="", flush=True)
            for chunk in response:
                delta = chunk.choices[0].delta if chunk.choices else None
                if delta and delta.content:
                    full_content += delta.content
                    print(delta.content, end="", flush=True)
            print()
            self.history.append({"role": "assistant", "content": full_content})
            return full_content
        else:
            kwargs["stream"] = False
            response = self.client.chat.completions.create(**kwargs)
            content = response.choices[0].message.content
            print(content)
            self.history.append({"role": "assistant", "content": content})
            return content

    def analyze_file(self, filepath: str) -> str:
        """分析代码文件"""
        if not os.path.isfile(filepath):
            return f"❌ 文件不存在: {filepath}"
        try:
            with open(filepath, "r", encoding="utf-8") as f:
                content = f.read()
        except Exception as e:
            return f"❌ 读取文件失败: {e}"

        ext = os.path.splitext(filepath)[1]
        lang_map = {
            ".rs": "Rust", ".py": "Python", ".js": "JavaScript",
            ".ts": "TypeScript", ".go": "Go", ".java": "Java",
            ".c": "C", ".cpp": "C++", ".toml": "TOML",
            ".yaml": "YAML", ".yml": "YAML", ".json": "JSON",
            ".md": "Markdown", ".html": "HTML", ".css": "CSS",
        }
        lang = lang_map.get(ext, "代码")

        prompt = (
            f"请分析以下 {lang} 文件（{filepath}）：\n\n"
            f"```{ext[1:] if ext else ''}\n{content[:3000]}\n```\n\n"
            "请从以下维度分析：\n"
            "1. 主要功能\n"
            "2. 代码质量（可读性、性能、安全）\n"
            "3. 潜在问题或改进建议\n"
            "4. 复杂度评估\n"
            "保持简洁，每条建议一行。"
        )
        return self.chat(prompt, stream=True)

    def save_history(self, filepath: str = None) -> str:
        """保存对话历史"""
        if filepath is None:
            filepath = f"qwen-history-{self.session_id}.json"
        with open(filepath, "w", encoding="utf-8") as f:
            json.dump({
                "session_id": self.session_id,
                "model": self.model,
                "created_at": datetime.now().isoformat(),
                "message_count": len(self.history),
                "messages": self.history,
            }, f, ensure_ascii=False, indent=2)
        print(f"💾 对话已保存: {filepath}")
        return filepath

    def load_history(self, filepath: str):
        """加载对话历史"""
        with open(filepath, "r", encoding="utf-8") as f:
            data = json.load(f)
        self.history = data.get("messages", [])
        self.model = data.get("model", self.model)
        self.session_id = data.get("session_id", self.session_id)
        print(f"📂 已加载 {len(self.history)} 条消息来自: {filepath}")
        print(f"   模型: {self.model} | 会话: {self.session_id}")

    def call_phone_bridge(self, phone: str = None, message: str = None):
        """调用电话桥接服务播报结果"""
        if not message:
            return
        phone = phone or os.getenv("NOTIFY_PHONE", "")
        if not phone:
            print("⚠️ 未设置 NOTIFY_PHONE，跳过电话通知")
            return
        try:
            import requests
            resp = requests.post(
                f"http://localhost:{os.getenv('PHONE_BRIDGE_PORT', '6000')}/api/call/notify",
                json={"phone": phone, "task": "千问分析", "status": "completed", "detail": message[:100]},
                timeout=10,
            )
            if resp.ok:
                print(f"📞 电话通知已发送")
            else:
                print(f"⚠️ 电话通知失败: {resp.text}")
        except Exception as e:
            print(f"⚠️ 电话桥接不可用: {e}")

    def switch_model(self, model_key: str):
        """切换模型"""
        if model_key in self.MODELS:
            self.model = self.MODELS[model_key]
        else:
            self.model = model_key
        print(f"🔄 已切换至模型: {self.model}")


# ── 交互模式 ──────────────────────────────────────────────────────────

def interactive_mode(assistant: QwenAssistant):
    """交互式对话"""
    print(f"\n🤖 千问助手已启动（{assistant.model}）")
    print("   输入 /help 查看命令 | /exit 退出\n")

    commands = {
        "/help": "显示帮助信息",
        "/exit": "退出程序",
        "/quit": "退出程序",
        "/save": "保存对话历史",
        "/load <文件>": "加载对话历史",
        "/file <路径>": "分析代码文件",
        "/model <名称>": "切换模型 (max/plus/turbo/coder)",
        "/clear": "清空历史",
        "/history": "显示历史消息数",
        "/call <消息>": "通过电话播报指定消息",
        "/analyze-call <路径>": "分析文件并电话播报",
    }

    while True:
        try:
            user_input = input(">>> ").strip()
        except (KeyboardInterrupt, EOFError):
            print("\n👋 再见！")
            break
        if not user_input:
            continue

        if user_input in ("/exit", "/quit"):
            print("👋 再见！")
            break
        elif user_input == "/help":
            print("\n📋 命令列表：")
            for cmd, desc in commands.items():
                print(f"  {cmd:<20} {desc}")
            print()
        elif user_input == "/save":
            assistant.save_history()
        elif user_input.startswith("/load "):
            path = user_input[6:].strip()
            assistant.load_history(path)
        elif user_input.startswith("/file "):
            path = user_input[6:].strip()
            print(f"\n📄 分析文件: {path}")
            assistant.analyze_file(path)
        elif user_input.startswith("/model "):
            model = user_input[7:].strip()
            assistant.switch_model(model)
        elif user_input == "/clear":
            assistant.history.clear()
            print("🗑️ 历史已清空")
        elif user_input == "/history":
            print(f"📊 当前消息数: {len(assistant.history)}")
            print(f"   当前模型: {assistant.model}")
        elif user_input.startswith("/call "):
            msg = user_input[6:].strip()
            assistant.call_phone_bridge(message=msg)
        elif user_input.startswith("/analyze-call "):
            path = user_input[14:].strip()
            result = assistant.analyze_file(path)
            assistant.call_phone_bridge(message=result[:100])
        else:
            assistant.chat(user_input)


# ── 主入口 ────────────────────────────────────────────────────────────

def main():
    parser = argparse.ArgumentParser(description="千问 AI 助手 CLI")
    parser.add_argument("prompt", nargs="*", help="直接传入问题（非交互模式）")
    parser.add_argument("--model", "-m", default=DEFAULT_MODEL, help=f"模型 (默认: {DEFAULT_MODEL})")
    parser.add_argument("--file", "-f", help="分析指定代码文件")
    parser.add_argument("--no-stream", action="store_true", help="禁用流式输出")
    parser.add_argument("--call", action="store_true", help="分析后通过电话播报")
    parser.add_argument("--save", action="store_true", help="自动保存对话")
    parser.add_argument("--load", help="加载历史对话文件")
    parser.add_argument("--phone", help="通知手机号（覆盖环境变量 NOTIFY_PHONE）")
    parser.add_argument("--list-models", action="store_true", help="列出可用模型")

    args = parser.parse_args()

    if args.list_models:
        print("📋 可用模型：")
        for key, name in QwenAssistant.MODELS.items():
            print(f"  {key:<8} → {name}")
        return

    assistant = QwenAssistant(model=args.model)

    if args.load:
        assistant.load_history(args.load)

    if args.file:
        result = assistant.analyze_file(args.file)
        if args.save:
            assistant.save_history()
        if args.call:
            assistant.call_phone_bridge(phone=args.phone, message=result[:100])
        return

    if args.prompt:
        result = assistant.chat(" ".join(args.prompt), stream=not args.no_stream)
        if args.save:
            assistant.save_history()
        return

    interactive_mode(assistant)


if __name__ == "__main__":
    main()
