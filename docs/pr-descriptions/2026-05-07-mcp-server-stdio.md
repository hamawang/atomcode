## 概述

为 AtomCode 添加 MCP Server 端能力（stdio 传输），让 Claude Code / Cursor / Cline 等 IDE 通过 MCP 协议调用 AtomCode 的代码理解能力。

**核心定位**：AtomCode 的稀缺能力是 9 个 code-graph + LSP 工具（`list_symbols` / `read_symbol` / `find_references` / `trace_*` / `blast_radius` / `file_dependencies`），这些工具背后是 tree-sitter 多语言解析 + symbol index + blast radius 算法，业界主流 IDE 和 agent 都不具备。把这些能力通过 MCP 协议暴露 = AtomCode 成为"开源 Rust 代码理解 MCP server"——Codex CLI / Cline / Cursor 都没有的差异化定位。

**实现要点（3 commits）：**
- 新增 `crates/atomcode-core/src/mcp/server/` 模块：`Dispatcher` 路由 + `handlers` 三大 method（initialize / tools/list / tools/call）+ `stdio` 行式 JSON-RPC 传输层
- 新增 `atomcode mcp-server --cwd <path>` CLI 子命令作为入口（在 `crates/atomcode-cli/src/mcp_server_cmd.rs`）
- 硬编码 8 个工具白名单（diagnostics 因 LSP 未在 mcp-server 模式 wire 而暂未注册），全部只读，零安全风险
- `Tool::definition()` → MCP `inputSchema`、`ToolResult::output` → MCP content[0].text、`!success` → `isError`
- stdout 严格只输出 JSON-RPC frame；所有日志走 stderr（`[mcp-server]` 前缀）
- 8 个集成测试通过 subprocess + stdin/stdout 交互验证完整链路

## 关联 Issue

N/A

## 变更类型
- [x] ✨ 新功能

## 改动量

8 files changed, +703 insertions

| 文件 | 操作 | 说明 |
|---|---|---|
| `crates/atomcode-core/src/mcp/server/mod.rs` | 新增 | Dispatcher：JSON-RPC 路由 + 错误码映射 |
| `crates/atomcode-core/src/mcp/server/handlers.rs` | 新增 | initialize / tools/list / tools/call 三 handler + 9 工具白名单 |
| `crates/atomcode-core/src/mcp/server/stdio.rs` | 新增 | 行式 JSON-RPC stdin/stdout 传输 |
| `crates/atomcode-core/src/mcp/types.rs` | 修改 | 新增 `IncomingJsonRpcRequest` / `OutgoingJsonRpcResponse` / `OutgoingError` |
| `crates/atomcode-core/src/mcp/mod.rs` | 修改 | 声明 `pub mod server;` |
| `crates/atomcode-cli/src/main.rs` | 修改 | 新增 `Commands::McpServer { cwd }` + 早期分流（在 TUI/provider 初始化前） |
| `crates/atomcode-cli/src/mcp_server_cmd.rs` | 新增 | CLI 子命令入口：构造 ToolRegistry + ToolContext + 启动 stdio loop |
| `crates/atomcode-core/tests/mcp_server_test.rs` | 新增 | 8 个集成测试（subprocess 风格） |

## 暴露的工具清单（8 个）

| Tool | 类别 | 说明 |
|---|---|---|
| `list_symbols` | code-graph | 列出文件内的符号定义 |
| `read_symbol` | code-graph | 读取符号的完整定义 |
| `find_references` | code-graph | 查找符号的所有引用位置 |
| `trace_callers` | code-graph | 追踪函数的调用者 |
| `trace_callees` | code-graph | 追踪函数调用的下游 |
| `trace_chain` | code-graph | 端到端调用链 |
| `blast_radius` | code-graph | 修改某符号的影响范围 |
| `file_dependencies` | code-graph | 文件级依赖图 |

`diagnostics`（LSP）在白名单中但未在 mcp-server 模式注册（LSP 接通逻辑未 wire 到 mcp-server 子命令）——后续增量 PR 补。

## 测试计划
- [x] `cargo build -p atomcode` 成功
- [x] 8 个集成测试 PASS（subprocess + stdin/stdout 交互）：
  - `test_initialize_handshake`（initialize 返回 protocolVersion / capabilities）
  - `test_tools_list_returns_allowed_tools`（8 个白名单工具暴露 + 通用工具不暴露）
  - `test_unknown_method_returns_error`（-32601 method not found）
  - `test_malformed_json_returns_parse_error_and_server_survives`（-32700 + 进程不挂）
  - `test_tools_call_unknown_tool_returns_error`（调用 disallowed tool 报错）
  - `test_tools_call_missing_params_returns_error`（-32602 invalid params）
  - `test_tools_call_list_symbols_on_rust_file`（实际调用 list_symbols 返回正确结果）
  - `test_server_exits_on_stdin_close`（stdin EOF 优雅退出）
- [x] `cargo clippy` 无新增 warning
- [x] 冒烟测试：`echo '{...initialize...}' | atomcode mcp-server --cwd /tmp` 返回正确 JSON 响应
- [ ] 手动 E2E：在 Claude Code / Cursor 中配置 atomcode 为 MCP server 验证（请评审者协助）

## 已验证的 Provider

N/A（本 PR 改动 MCP server 端，不涉及 LLM provider）

## 检查清单
- [x] 代码符合 Rust 格式化规范
- [x] 改动有对应的新增测试覆盖（8 个集成测试 PASS）
- [ ] 必要时已更新文档（docs/mcp.md "AtomCode as MCP server" 章节待补）
- [x] PR 标题遵循 [Conventional Commits](https://www.conventionalcommits.org/) 规范
- [x] 无破坏性变更（纯新增功能 + 子命令）

## 用户配置示例（验证用）

在 Claude Code 的 `~/.claude/settings.json` 或 Cursor 的 mcp 配置中添加：

```json
{
  "mcpServers": {
    "atomcode": {
      "command": "atomcode",
      "args": ["mcp-server", "--cwd", "${workspaceFolder}"]
    }
  }
}
```

预期：external IDE 启动后 `tools/list` 返回 8 个 code-graph 工具，可直接调用。

## Out of scope（PR-2 单独 PR）

- **Skills-as-prompts**：把用户的 `.atomcode/skills/*.md` (user_invocable=true) 暴露为 MCP `prompts/list` + `prompts/get`
- **diagnostics 工具注册**：mcp-server 模式 wire LSP，让 diagnostics 进入白名单
- **HTTP transport**：让 daemon 暴露 `/mcp/server` endpoint，多 client 共享 graph index
- **Resources**：暴露 code-graph / sessions / file_history 作为 MCP resources

## 设计文档

docs/superpowers/specs/2026-05-06-mcp-server-design.md
docs/superpowers/plans/2026-05-06-mcp-server-pr1.md

## 关键设计决策

1. **stdio only**（不做 HTTP）：MCP 生态 90%+ server 是 stdio，进程隔离简单，无网络鉴权问题
2. **粒度**：每个 IDE 启动自己的 atomcode mcp-server 子进程（与业界 Codex CLI / Filesystem MCP 一致）
3. **stdout 严格静默**：mcp-server 进程的 stdout 只能写 JSON-RPC frame；所有日志走 stderr，避免协议帧污染
4. **错误隔离**：单次请求解析失败/工具失败 → 返回 JSON-RPC error，进程继续运行
5. **不复用既有 daemon**：daemon 的 SSE /chat 路由与 MCP 协议无关；新增 mcp-server 子命令是更干净的边界
