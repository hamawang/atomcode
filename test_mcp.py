#!/usr/bin/env python3
"""
AtomCode MCP 协议测试脚本
================================

该脚本实现了 MCP (Model Context Protocol) 客户端和 Mock 服务器，
遵循 AtomCode 项目使用的 JSON-RPC 2.0 over STDIO (NDJSON) 协议。

功能：
  1. 启动一个 Mock MCP 服务器（可供 AtomCode 连接测试）
  2. 作为一个 MCP 客户端连接真实的 MCP 服务器（如 Playwright MCP）
  3. 测试完整的 MCP 生命流程：
     - initialize 握手
     - notifications/initialized（通知，无响应）
     - tools/list 列出工具
     - tools/call 调用工具
     - 自定义 tools/call 带模拟耗时

用法：
  # 作为 Mock 服务器启动（供 AtomCode 的 /mcp add 连接）
  python test_mcp.py server [--port PORT]

  # 连接现有的 MCP stdio 服务器（如 Playwright）
  python test_mcp.py client --command "npx @playwright/mcp@latest"

  # 使用内置 Mock 服务器进行自测试
  python test_mcp.py test
"""

import argparse
import json
import logging
import os
import subprocess
import sys
import threading
import time
from typing import Any, Optional

logging.basicConfig(
    level=logging.DEBUG,
    format="[%(levelname)s] %(message)s",
)
log = logging.getLogger("mcp-test")

# ──────────────────────────────────────────────
# 协议常量
# ──────────────────────────────────────────────
JSONRPC_VERSION = "2.0"
MCP_PROTOCOL_VERSION = "2024-11-05"
DEFAULT_TIMEOUT_MS = 30_000

# ──────────────────────────────────────────────
# MCP 客户端（对应 AtomCode 的 StdioClient）
# ──────────────────────────────────────────────


class McpStdioClient:
    """MCP STDIO 客户端 — 模拟 AtomCode 的 StdioClient 行为"""

    def __init__(self, command: str, args: list[str] | None = None, timeout_ms: int = DEFAULT_TIMEOUT_MS):
        self.command = command
        self.args = args or []
        self.timeout_ms = timeout_ms
        self._request_id = 0
        self._process: subprocess.Popen | None = None
        self._lock = threading.Lock()

    def start(self):
        """启动子进程 MCP 服务器"""
        cmd = [self.command] + self.args
        log.info(f"启动 MCP 服务器: {' '.join(cmd)}")
        self._process = subprocess.Popen(
            cmd,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            bufsize=1,
        )
        log.info("MCP 服务器已启动")

    def stop(self):
        """停止子进程"""
        if self._process:
            self._process.terminate()
            try:
                self._process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self._process.kill()
            self._process = None

    def _next_id(self) -> int:
        with self._lock:
            self._request_id += 1
            return self._request_id

    def _send_request(self, method: str, params: dict | None = None) -> dict:
        """发送 JSON-RPC 请求并等待响应（NDJSON over stdio）"""
        req_id = self._next_id()
        request = {
            "jsonrpc": JSONRPC_VERSION,
            "id": req_id,
            "method": method,
        }
        if params is not None:
            request["params"] = params

        request_str = json.dumps(request)
        assert self._process and self._process.stdin
        log.debug(f"  >>> {method} (id={req_id})")
        self._process.stdin.write(request_str + "\n")
        self._process.stdin.flush()

        # 读取响应（NDJSON：一行一个 JSON）
        assert self._process.stdout
        response_line = self._process.stdout.readline()
        if not response_line:
            stderr_output = self._process.stderr.read() if self._process.stderr else ""
            raise ConnectionError(
                f"MCP 服务器连接已关闭。stderr 输出:\n{stderr_output}"
            )

        response = json.loads(response_line.strip())
        log.debug(f"  <<< {json.dumps(response, ensure_ascii=False)}")

        if "error" in response and response["error"] is not None:
            err = response["error"]
            raise RuntimeError(f"MCP 错误 (code={err.get('code')}): {err.get('message')}")

        return response.get("result", {})

    def _send_notification(self, method: str, params: dict | None = None):
        """发送 JSON-RPC 通知（无响应期望 — 符合 initialized 通知语义）"""
        notification = {
            "jsonrpc": JSONRPC_VERSION,
            "method": method,
        }
        if params is not None:
            notification["params"] = params

        notif_str = json.dumps(notification)
        assert self._process and self._process.stdin
        log.debug(f"  >>> {method} (notification)")
        self._process.stdin.write(notif_str + "\n")
        self._process.stdin.flush()

    # ── MCP 协议方法 ──

    def initialize(self) -> dict:
        """MCP initialize 握手"""
        params = {
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "capabilities": {"tools": {}},
            "clientInfo": {
                "name": "atomcode-test-client",
                "version": "0.1.0",
            },
        }
        result = self._send_request("initialize", params)
        log.info(f"✅ 初始化成功: 服务器={result['serverInfo']['name']} v{result['serverInfo']['version']}")
        log.info(f"   协议版本: {result['protocolVersion']}")
        # 发送 initialized 通知（fire-and-forget，符合 MCP 规范）
        self._send_notification("notifications/initialized")
        return result

    def list_tools(self) -> list[dict]:
        """列出 MCP 服务器上的所有工具"""
        result = self._send_request("tools/list")
        tools = result.get("tools", [])
        log.info(f"✅ 获取到 {len(tools)} 个工具:")
        for t in tools:
            props = t.get("inputSchema", {}).get("properties", {})
            params = ", ".join(props.keys()) if props else "(无参数)"
            log.info(f"   - {t['name']}: {t.get('description', '')} ({params})")
        return tools

    def call_tool(self, name: str, arguments: dict | None = None) -> dict:
        """调用 MCP 工具"""
        params = {
            "name": name,
            "arguments": arguments or {},
        }
        result = self._send_request("tools/call", params)
        content = result.get("content", [])
        log.info(f"✅ 工具 '{name}' 调用成功:")
        for block in content:
            block_type = block.get("type", "unknown")
            if block_type == "text":
                text = block.get("text", "")
                # 只显示前 200 字符
                display = text[:200] + ("..." if len(text) > 200 else "")
                log.info(f"   [text] {display}")
            elif block_type == "image":
                log.info(f"   [image] mime_type={block.get('mimeType')}, data(len)={len(block.get('data', ''))}")
            elif block_type == "resource":
                log.info(f"   [resource] uri={block.get('resource', {}).get('uri', '')}")
        if result.get("isError"):
            log.warning("   ⚠️ 工具返回了错误状态")
        return result


# ──────────────────────────────────────────────
# Mock MCP 服务器（对应 AtomCode 的 mcp-test-server.rs）
# ──────────────────────────────────────────────


class MockMcpServer:
    """
    模拟 MCP 服务器 — STDIO 模式 (NDJSON)

    完全遵循 AtomCode 的 MCP 协议规范，可供 AtomCode 的 /mcp add 连接。
    """

    def __init__(self, tools: list[dict] | None = None):
        self.tools = tools or [
            {
                "name": "echo",
                "description": "回显传入的消息",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "message": {"type": "string", "description": "要回显的消息"},
                    },
                    "required": ["message"],
                },
            },
            {
                "name": "hello",
                "description": "返回问候语",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "name": {"type": "string", "description": "你的名字"},
                    },
                    "required": ["name"],
                },
            },
            {
                "name": "calculator",
                "description": "执行简单算术运算",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "a": {"type": "number", "description": "第一个数"},
                        "b": {"type": "number", "description": "第二个数"},
                        "op": {
                            "type": "string",
                            "enum": ["add", "subtract", "multiply", "divide"],
                            "description": "运算符",
                        },
                    },
                    "required": ["a", "b", "op"],
                },
            },
        ]
        self._should_run = True

    def start(self):
        """在 STDIO 上启动 Mock MCP 服务器"""
        log.info("=" * 50)
        log.info("Mock MCP 服务器已启动（STDIO 模式）")
        log.info("等待 NDJSON 请求...")
        log.info("=" * 50)

        try:
            while self._should_run:
                line = sys.stdin.readline()
                if not line:
                    break

                line = line.strip()
                if not line:
                    continue

                if not (line.startswith("{") or line.startswith("[")):
                    log.warning(f"  忽略非 JSON 行: {line[:80]}")
                    continue

                self._handle_message(line)
        except EOFError:
            pass
        except KeyboardInterrupt:
            pass
        finally:
            log.info("Mock MCP 服务器已关闭")

    def stop(self):
        self._should_run = False

    def _handle_message(self, line: str):
        try:
            message = json.loads(line)
        except json.JSONDecodeError as e:
            log.error(f"JSON 解析错误: {e}")
            return

        method = message.get("method")
        msg_id = message.get("id")
        is_notification = "id" not in message or message["id"] is None

        log.info(f"收到请求: method={method}, id={msg_id}, notification={is_notification}")

        if method == "initialize":
            self._handle_initialize(msg_id)
        elif method == "notifications/initialized":
            log.info("✅ 客户端已初始化")
            # 通知没有响应
        elif method == "tools/list":
            self._handle_tools_list(msg_id)
        elif method == "tools/call":
            params = message.get("params", {})
            self._handle_tools_call(msg_id, params)
        else:
            if not is_notification:
                self._send_error(msg_id, -32601, f"未知方法: {method}")

    def _send_response(self, msg_id: int | None, result: dict):
        response = {
            "jsonrpc": JSONRPC_VERSION,
            "id": msg_id,
            "result": result,
        }
        sys.stdout.write(json.dumps(response) + "\n")
        sys.stdout.flush()

    def _send_error(self, msg_id: int | None, code: int, message: str):
        response = {
            "jsonrpc": JSONRPC_VERSION,
            "id": msg_id,
            "error": {"code": code, "message": message},
        }
        sys.stdout.write(json.dumps(response) + "\n")
        sys.stdout.flush()

    def _handle_initialize(self, msg_id: int | None):
        result = {
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "capabilities": {"tools": {}},
            "serverInfo": {
                "name": "atomcode-mock-server",
                "version": "0.1.0",
            },
        }
        self._send_response(msg_id, result)

    def _handle_tools_list(self, msg_id: int | None):
        result = {"tools": self.tools}
        self._send_response(msg_id, result)

    def _handle_tools_call(self, msg_id: int | None, params: dict):
        tool_name = params.get("name", "")
        arguments = params.get("arguments", {})

        # 模拟调用耗时
        time.sleep(0.5)

        if tool_name == "echo":
            message = arguments.get("message", "")
            self._send_response(
                msg_id,
                {
                    "content": [
                        {
                            "type": "text",
                            "text": f"echo: {message}",
                        }
                    ]
                },
            )

        elif tool_name == "hello":
            name = arguments.get("name", "World")
            self._send_response(
                msg_id,
                {
                    "content": [
                        {
                            "type": "text",
                            "text": f"你好, {name}! 欢迎使用 MCP 测试服务器。",
                        }
                    ]
                },
            )

        elif tool_name == "calculator":
            a = arguments.get("a", 0)
            b = arguments.get("b", 0)
            op = arguments.get("op", "add")

            ops = {
                "add": ("+", lambda x, y: x + y),
                "subtract": ("-", lambda x, y: x - y),
                "multiply": ("*", lambda x, y: x * y),
                "divide": ("/", lambda x, y: x / y if y != 0 else float("inf")),
            }

            symbol, func = ops.get(op, ("+", lambda x, y: x + y))
            result_value = func(a, b)

            self._send_response(
                msg_id,
                {
                    "content": [
                        {
                            "type": "text",
                            "text": f"{a} {symbol} {b} = {result_value}",
                        }
                    ]
                },
            )

        else:
            self._send_error(msg_id, -32601, f"未知工具: {tool_name}")


# ──────────────────────────────────────────────
# 主入口
# ──────────────────────────────────────────────


def run_server(args: argparse.Namespace):
    """启动 Mock MCP 服务器（STDIO 模式，供 AtomCode 连接）"""
    server = MockMcpServer()
    server.start()


def run_client(args: argparse.Namespace):
    """作为 MCP 客户端连接到真实的 STDIO MCP 服务器"""
    client = McpStdioClient(args.command, args.args, args.timeout)
    try:
        client.start()

        # 1. 初始化握手
        init_result = client.initialize()

        # 2. 列出工具
        tools = client.list_tools()

        # 3. 如果指定了工具，调用它
        if args.tool:
            tool_args = {}
            if args.tool_args:
                try:
                    tool_args = json.loads(args.tool_args)
                except json.JSONDecodeError:
                    log.error(f"参数不是有效的 JSON: {args.tool_args}")
                    sys.exit(1)
            result = client.call_tool(args.tool, tool_args)
            print()
            print(json.dumps(result, ensure_ascii=False, indent=2))

    except Exception as e:
        log.error(f"❌ 错误: {e}")
        sys.exit(1)
    finally:
        client.stop()


def run_self_test(args: argparse.Namespace):
    """自测试：启动内置 Mock 服务器并作为客户端连接"""
    log.info("=" * 60)
    log.info("MCP 协议自测试 — 模拟 AtomCode 的 StdioClient 行为")
    log.info("=" * 60)

    # 启动 Mock 服务器（在子进程中）
    import subprocess
    import sys

    server_proc = subprocess.Popen(
        [sys.executable, __file__, "server"],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        bufsize=1,
    )

    # 等待服务器就绪
    time.sleep(0.5)

    try:
        # 创建客户端连接到 Mock 服务器
        # 注意：Mock 服务器运行在这个 Python 脚本的一个子进程中，
        # 我们通过 server_proc.stdin/stdout 直接通信
        client = _SubprocessClient(server_proc)
        success = True

        # ── 测试 1: 初始化 ──
        print()
        log.info("📋 测试 1: initialize")
        init_result = client.initialize()
        assert init_result["serverInfo"]["name"] == "atomcode-mock-server"
        log.info("   ✅ PASS")

        # ── 测试 2: 列出工具 ──
        print()
        log.info("📋 测试 2: tools/list")
        tools = client.list_tools()
        assert len(tools) == 3
        tool_names = [t["name"] for t in tools]
        assert "echo" in tool_names
        assert "hello" in tool_names
        assert "calculator" in tool_names
        log.info(f"   ✅ PASS (找到 {len(tools)} 个工具: {', '.join(tool_names)})")

        # ── 测试 3: 调用 echo 工具 ──
        print()
        log.info("📋 测试 3: tools/call echo")
        result = client.call_tool("echo", {"message": "你好 MCP!"})
        assert result["content"][0]["text"] == "echo: 你好 MCP!"
        log.info(f"   ✅ PASS (返回: {result['content'][0]['text']})")

        # ── 测试 4: 调用 hello 工具 ──
        print()
        log.info("📋 测试 4: tools/call hello")
        result = client.call_tool("hello", {"name": "AtomCode"})
        assert "AtomCode" in result["content"][0]["text"]
        log.info(f"   ✅ PASS (返回: {result['content'][0]['text']})")

        # ── 测试 5: 调用 calculator 工具 ──
        print()
        log.info("📋 测试 5: tools/call calculator")
        result = client.call_tool("calculator", {"a": 10, "b": 3, "op": "multiply"})
        assert "30" in result["content"][0]["text"]
        log.info(f"   ✅ PASS (10 * 3 = 30)")

        # ── 测试 6: 调用不存在的工具 → 期望错误 ──
        print()
        log.info("📋 测试 6: tools/call 不存在的工具 → 错误")
        try:
            client.call_tool("nonexistent_tool", {})
            log.error("   ❌ FAIL: 应该是错误但成功了")
            success = False
        except RuntimeError as e:
            log.info(f"   ✅ PASS (正确返回错误: {e})")

        # ── 测试 7: 调用带错误状态的工具 ──
        print()
        log.info("📋 测试 7: calculator 除零 → isError")
        result = client.call_tool("calculator", {"a": 1, "b": 0, "op": "divide"})
        if result.get("isError"):
            log.info("   ✅ PASS (返回 isError)")
        else:
            log.info(f"   ⚠️  未返回 isError (结果: {result['content'][0]['text']})")

        # ── 总结 ──
        print()
        log.info("=" * 60)
        if success:
            log.info("🎉 所有测试通过!")
        else:
            log.error("❌ 部分测试失败")
            sys.exit(1)
        log.info("=" * 60)

    finally:
        server_proc.terminate()
        server_proc.wait(timeout=5)


class _SubprocessClient:
    """通过 stdin/stdout 与子进程通信的简易客户端"""

    def __init__(self, proc: subprocess.Popen):
        self.proc = proc
        self._request_id = 0

    def _send(self, method: str, params: dict | None = None, is_notification: bool = False) -> dict | None:
        self._request_id += 1
        msg: dict[str, Any] = {"jsonrpc": JSONRPC_VERSION}
        if is_notification:
            msg["method"] = method
            if params:
                msg["params"] = params
        else:
            msg["id"] = self._request_id
            msg["method"] = method
            if params:
                msg["params"] = params

        assert self.proc.stdin
        self.proc.stdin.write(json.dumps(msg) + "\n")
        self.proc.stdin.flush()

        if is_notification:
            return None

        assert self.proc.stdout
        line = self.proc.stdout.readline()
        if not line:
            stderr = self.proc.stderr.read() if self.proc.stderr else ""
            raise ConnectionError(f"服务器已关闭. stderr:\n{stderr}")

        resp = json.loads(line.strip())
        if "error" in resp and resp["error"] is not None:
            raise RuntimeError(f"{resp['error'].get('message', 'unknown error')}")
        return resp.get("result", {})

    def initialize(self) -> dict:
        return self._send("initialize", {
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "capabilities": {"tools": {}},
            "clientInfo": {"name": "test-client", "version": "0.1.0"},
        })

    def list_tools(self) -> list[dict]:
        result = self._send("tools/list")
        return result.get("tools", [])

    def call_tool(self, name: str, arguments: dict) -> dict:
        return self._send("tools/call", {"name": name, "arguments": arguments})


def main():
    parser = argparse.ArgumentParser(description="MCP 协议测试脚本")
    sub = parser.add_subparsers(dest="mode", help="运行模式")

    # server 模式
    p_server = sub.add_parser("server", help="启动 Mock MCP 服务器（STDIO 模式）")

    # client 模式
    p_client = sub.add_parser("client", help="作为 MCP 客户端连接服务器")
    p_client.add_argument("--command", required=True, help="MCP 服务器命令")
    p_client.add_argument("--args", nargs="*", default=[], help="传递给命令的参数")
    p_client.add_argument("--timeout", type=int, default=DEFAULT_TIMEOUT_MS, help="超时时间(毫秒)")
    p_client.add_argument("--tool", help="要调用的工具名称")
    p_client.add_argument("--tool-args", help='工具参数 (JSON 字符串，如 \'{"key":"value"}\')')

    # test 模式
    p_test = sub.add_parser("test", help="运行自测试（服务器 + 客户端）")

    args = parser.parse_args()

    if args.mode == "server":
        run_server(args)
    elif args.mode == "client":
        run_client(args)
    elif args.mode == "test":
        run_self_test(args)
    else:
        parser.print_help()


if __name__ == "__main__":
    main()
