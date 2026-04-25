# AtomCode Architecture — Module Map

> 33,100 lines Rust (src) | 5 crates | 167+ source files | 2026-04-26 updated

## Crate Overview

| Crate | Lines (src) | Lines (total) | Role |
|-------|:-----:|:-----:|------|
| **atomcode-core** | 33,100 | 36,619 | Agent 引擎 — 工具、上下文、语义分析、LLM 通信 |
| **atomcode-tuix** | 15,059 | 15,059 | 扩展终端 UI — 渲染、事件循环、模态对话框 |
| **atomcode-tui** | 9,929 | 9,929 | 终端 UI — 渲染、输入、主题、session 管理 |
| **atomcode-daemon** | 1,891 | 1,891 | 后台服务 — HTTP API 服务（独立部署） |
| **atomcode-cli** | 1,226 | 1,226 | CLI 入口 — 参数解析、OAuth 登录 |

> **注**：2026-04 P0 重构已完成，`agent/mod.rs` 从 2549 行拆分为 5 个子模块，核心代码总量从 ~26,019 行增长至 ~33,100 行（src）。2026-04-26 跨平台优化完成，新增 `shell.rs` 和 `path_utils.rs` 模块。

---

## atomcode-core 模块

### Agent 层 — 决策与编排

> **P0 重构状态**：✅ 已完成（2026-04-25）。原 `agent/mod.rs`（2549 行 God Module）已拆分为以下子模块，入口文件精简至 42 行。

| 模块 | 行数 | 职责 |
|------|:----:|------|
| `agent/mod.rs` | 42 | **模块入口** — 模块声明、pub use 重导出、`use super::*` 导入 |
| `agent/types.rs` | 330 | **类型定义** — AgentCommand/TurnStopReason/AgentEvent/AgentPhase/DisciplineState 等核心类型 |
| `agent/construction.rs` | 179 | **构造函数** — AgentLoop::new() 工具注册、权限设置、渠道建立 |
| `agent/loop_impl.rs` | 387 | **主循环** — run() 事件循环、handle_send_message() 消息预处理 |
| `agent/turn_loop.rs` | 1050 | **多轮对话** — run_turn_loop、上下文压缩、完成检测、子代理分发 |
| `agent/tool_dispatch.rs` | 566 | **工具分发** — forward_turn_event、post_process_tool_results、结果存储 |
| `agent/helpers.rs` | 438 | **辅助函数** — 错误分类、路径搜索、配置重载判断、压缩状态构建 + 测试用例 |
| `agent/execute.rs` | 358 | **执行逻辑** — 工具执行和结果处理 |
| `agent/discipline.rs` | 341 | **纪律检查** — 步数限制、循环检测、重读警告 |
| `agent/diagnose.rs` | 306 | **自动诊断** — 错误日志扫描、异常提取、代码定位 |
| `agent/sub_agent.rs` | 299 | **子代理** — 子代理管理和任务分发 |
| `agent/subtask_driver.rs` | 298 | **子任务驱动** — 将计划拆为文件级子任务，auto_compile 通过后推进下一步 |
| `agent/verify.rs` | 242 | **验证** — 编译检查、语法验证 |
| `agent/task_classifier.rs` | 231 | **意图分类** — 用户消息分类为 BugFix/FollowUp/FeatureDev/Question/Command/SingleFileEdit |
| `agent/services.rs` | 189 | **服务检测** — dev server 检测、目录切换 |
| `agent/knowledge.rs` | 140 | **跨 session 知识持久化** — 从 tool result 自动提取端口/密码，存入 .atomcode/knowledge.md |
| `agent/prompt.rs` | 119 | **System Prompt** — 构建系统提示词 |
| `agent/git_checkpoint.rs` | 73 | **Git 检查点** — git stash create 创建轻量备份，/undo 恢复 |

### 工具层 — 执行与安全

| 模块 | 行数 | 职责 |
|------|:----:|------|
| `tool/mod.rs` | 372 | **工具注册表** — Tool trait、ToolContext、ToolRegistry、权限系统（RequireApproval 不可被 session grant 绕过） |
| `tool/shell.rs` | ~120 | **Shell 抽象层** — `ShellExecutor` trait、平台特定实现（`BashShell` for Unix, `CmdShell` for Windows），统一命令执行接口 |
| `tool/path_utils.rs` | ~100 | **统一路径工具库** — 跨平台路径规范化、比较、敏感路径检测（含 Windows UNC 路径处理、大小写不敏感匹配） |
| `tool/edit.rs` | 952 | **编辑文件** — text-match / line-number / symbol-scoped / fuzzy 四种模式，edit 后附 surrounding context（recency bias），空 old_string 拒绝 |
| `tool/bash.rs` | 380 | **执行命令** — 超时管理、nohup 包装（devserver 自动检测）、破坏性命令拦截（18 种模式）、30s idle 检测、输出附 [cwd:]，双平台测试支持 |
| `tool/read.rs` | ~150 | **读文件** — 大文件截断 1500 行 + tree-sitter skeleton |
| `tool/write.rs` | ~150 | **写文件** — 新文件创建、file_history 备份 |
| `tool/grep.rs` | ~230 | **搜索内容** — regex + smart-case + 自动 literal 降级 + tree-sitter 函数标注 + 3 行默认上下文 |
| `tool/glob.rs` | ~150 | **搜索文件名** — 跨平台实现，使用 `ignore` crate 替代 Unix `find` 命令，支持 .gitignore 模式 |
| `tool/search_replace.rs` | ~170 | **跨文件替换** — 正则批量替换 + file_history 备份 |
| `tool/find_references.rs` | 155 | **查找引用** — ripgrep + tree-sitter 分类（定义 vs 调用） |
| `tool/list_symbols.rs` | ~60 | **列出符号** — tree-sitter 提取函数/类签名 |
| `tool/read_symbol.rs` | ~60 | **读取符号** — 按函数名提取完整代码 |
| `tool/file_history.rs` | ~200 | **文件快照** — edit/write 前自动 copyFile 备份，按 session 隔离，每文件最多 50 版本 |
| `tool/result_store.rs` | ~100 | **结果外部化** — >512B 的 tool result 写磁盘，ToolResultRef 只保留摘要+hash |
| `tool/web_search.rs` | 308 | **Web 搜索** — DuckDuckGo HTML 解析 |
| `tool/web_fetch.rs` | ~80 | **抓取网页** — HTML → 文本提取 |
| `tool/use_skill.rs` | ~80 | **技能调用** — 加载 .atomcode/skills/ 下的 markdown 技能 |
| `tool/cd.rs` | ~50 | **切换目录** |
| `tool/list_dir.rs` | ~50 | **列出目录** |
| `tool/devserver/` | ~600 | **Dev Server 检测** — java/javascript/python/rust 四个语言模块，检测服务命令 + nohup 包装 + 端口探测 + 编译错误增强 |

> **跨平台优化备注**：2026-04-26 完成跨平台优化，新增 `shell.rs`（Shell 抽象层）和 `path_utils.rs`（统一路径工具库）模块。`glob.rs` 重构为使用 `ignore` crate 实现跨平台文件搜索。`bash.rs` 支持 Unix 和 Windows 双平台测试。

### 上下文层 — 对话与预算

| 模块 | 行数 | 职责 |
|------|:----:|------|
| `conversation/mod.rs` | 986 | **上下文管理** — hot/cold 分区（30/70）、batch summary、ToolResult 浓缩、消息清理（孤儿 result 删除） |
| `conversation/message.rs` | ~110 | **消息结构** — Text/AssistantWithToolCalls/ToolResult/ToolResultRef，token 估算（byte_size 真实估算） |
| `conversation/turn.rs` | ~80 | **Turn 跟踪** — 轮次边界检测、完成计数 |

### Turn 层 — LLM 通信

| 模块 | 行数 | 职责 |
|------|:----:|------|
| `turn/runner.rs` | 368 | **TurnRunner** — 构建 messages + inflate refs + 调 LLM + 执行 tool + 权限检查，context stats post-inflate 记录 |
| `ctx/truncate.rs` | 521 | **输出截断** — 按工具类型截断（bash 保错误行、read 出 skeleton）、>512B 外部化到 result_store (2026-04 从 turn/truncation.rs 迁入 ctx 模块) |
| `turn/permission.rs` | ~100 | **权限决策** — InteractivePermissionDecider（弹确认框）、AutoBypass/AutoDeny |
| `turn/json_repair.rs` | 439 | **JSON 修复** — 自动修复 JSON 语法错误（缺逗号、单引号、未闭合） |
| `turn/event.rs` | ~50 | **事件定义** — TurnEvent 枚举（TextDelta/ToolCallStarted/ToolCallResult 等） |
| `turn/log.rs` | ~160 | **LLM 请求日志** — 每次 LLM 调用写 JSON 到 ~/.atomcode/logs/ |

### 语义层 — 代码理解

| 模块 | 行数 | 职责 |
|------|:----:|------|
| `semantic/mod.rs` | 793 | **语义分析** — list_symbols / extract_symbol / skeleton / find_similar_calls / count_syntax_errors，支持 9 种语言 |
| `semantic/language.rs` | ~70 | **语言注册** — Lang 枚举 + grammar + symbols_query(.scm 文件) |
| `semantic/cache.rs` | ~80 | **AST 缓存** — 按 mtime 缓存 tree-sitter 解析树 |

### 基础设施

| 模块 | 行数 | 职责 |
|------|:----:|------|
| `config/mod.rs` | 286 | **配置** — Config/ProviderConfig 加载、DEFAULT_SYSTEM_PROMPT（124 行规则） |
| `config/prompt_sections.rs` | ~60 | **动态 prompt** — UNIFIED_PROMPT 构建 |
| `config/provider.rs` | 40 | **Provider 配置** — type/api_key/model/base_url/context_window |
| `project_context.rs` | 487 | **项目上下文** — 目录树扫描（3 层）+ tree-sitter 符号标注 + tech stack 探测 + 配置文件摘要 |
| `provider/openai.rs` | 401 | **OpenAI 兼容 Provider** — OpenRouter/硅基流动/本地 API 通信 |
| `provider/claude.rs` | 325 | **Anthropic Provider** — Claude API 通信 |
| `provider/ollama.rs` | ~150 | **Ollama Provider** — 本地模型通信 |
| `provider/retry.rs` | ~100 | **重试机制** — LLM 调用重试、退避策略 |
| `session.rs` | 280 | **会话管理** — 保存/加载/恢复对话历史 |
| `skill.rs` | 599 | **技能系统** — Markdown 技能文件加载、参数展开 |
| `stream/mod.rs` | ~80 | **SSE 流解析** — LLM 响应流处理 |
| `notify.rs` | ~400 | **通知系统** — 终端通知、系统通知、焦点检测 |
| `auth/mod.rs` | ~200 | **认证** — OAuth 2.0 登录、Token 安全存储 |
| `auth/oauth.rs` | ~600 | **OAuth 实现** — AtomGit OAuth 2.0、SSO 登录 |
| `atomgit/client.rs` | ~400 | **AtomGit API** — Issue 管理、仓库操作 |
| `coding_plan/` | ~1280 | **编码计划** — CodingPlan 集成、同步标记 |
| `graph/` | ~1090 | **代码图谱** — AST 索引、持久化、解析 |
| `input_history.rs` | ~100 | **输入历史** — 命令历史持久化 |
| `self_update.rs` | ~100 | **自更新** — 版本检查、自动下载 |
| `version_check.rs` | ~100 | **版本检测** — 最新版本查询 |

---

## atomcode-tui 模块

| 模块 | 行数 | 职责 |
|------|:----:|------|
| `app.rs` | ~1200 | **应用状态** — AppMode、事件处理、AgentEvent 转发、消息管理、命令分发 |
| `lib.rs` | ~500 | **TUI 启动** — ratatui 初始化、主循环、OAuth 处理 |
| `ui/mod.rs` | ~100 | **布局编排** — 三区布局（status bar + chat + input） |
| `ui/chat_panel.rs` | ~800 | **聊天渲染** — 消息显示、工具图标、diff 高亮、工具展开/折叠、spinner |
| `ui/markdown.rs` | ~550 | **Markdown 渲染** — pulldown-cmark + syntect 语法高亮 + CJK 间距 |
| `ui/input_box.rs` | ~200 | **输入框** — 多行编辑、自动换行、粘贴检测 |
| `ui/status_bar.rs` | ~140 | **状态栏** — build ID、目录、session 名、turn 数、耗时、ctx 用量、模型名 |
| `ui/theme.rs` | ~200 | **主题** — Dark/Light 双主题 + $COLORFGBG 自动检测 |
| `ui/welcome.rs` | ~270 | **欢迎页** — 首次启动引导 |
| `ui/provider_panel.rs` | ~420 | **Provider 管理** — 添加/编辑/删除 provider |
| `ui/model_selector.rs` | ~100 | **模型选择** — 运行时切换模型 |
| `ui/session_selector.rs` | ~100 | **会话选择** — /resume 恢复历史会话 |
| `ui/slash_menu.rs` | ~80 | **斜杠命令菜单** — /clear /model /cd 等 |
| `ui/issue_input.rs` | ~100 | **Issue 输入** — Issue 编号输入和验证 |
| `provider_manager.rs` | ~500 | **Provider 向导** — 添加 provider 的交互式步骤 |
| `command.rs` | ~80 | **命令定义** — 斜杠命令注册 |
| `event.rs` | ~50 | **终端事件** — 键盘/鼠标/resize 事件封装 |
| `file_attach.rs` | ~260 | **文件附件** — 拖拽/粘贴文件到输入框 |
| `project_context.rs` | ~200 | **项目上下文 UI** — 项目信息展示 |
| `wecom_login.rs` | ~200 | **企业微信登录** — 企业微信 OAuth 流程 |

---

## atomcode-tuix 模块（扩展终端 UI）

| 模块 | 行数 | 职责 |
|------|:----:|------|
| `render/` | ~5900 | **渲染引擎** — 单元格渲染、屏幕缓冲、主题渲染、异步渲染工作线程 |
| `event_loop/` | ~3700 | **事件循环** — 终端事件监控、命令处理、焦点状态跟踪 |
| `lib.rs` | ~500 | **库入口** — 公共类型导出、终端初始化 |
| `state.rs` | ~300 | **状态管理** — 应用状态机、页面导航 |
| `terminal.rs` | ~200 | **终端抽象** — 跨平台终端操作 |
| `modals/` | ~1700 | **模态对话框** — 目录选择、Issue 向导、模型选择、Provider 向导、Session 选择 |
| `input/` | ~860 | **输入处理** — 键盘输入读取、历史管理、键位映射 |
| `think.rs` | ~200 | **思考模式** — AI 思考状态展示 |
| `sanitize.rs` | ~100 | **输入清理** — 特殊字符处理和过滤 |
| `platform.rs` | ~100 | **平台适配** — Windows/macOS/Linux 平台差异处理 |
| `test_term.rs` | ~200 | **测试终端** — 渲染测试的 mock 终端 |

---

## 数据流

```
用户输入
    ↓
task_classifier → 分类（BugFix/FeatureDev/...）
    ↓
"Analyze first" 前缀注入
    ↓
auto_diagnose → 扫描日志、提取异常、tree-sitter 代码定位
    ↓
conversation.to_provider_messages_budgeted() → hot/cold 分区
    ↓
inflate ToolResultRef → 恢复最近 20 个大 tool result
    ↓
TurnRunner.run() → 发给 LLM
    ↓
LLM 返回 tool_use → 执行工具
    ↓
file_history.backup() → edit/write 前备份
    ↓
tool 执行 → surrounding_context 附在结果末尾
    ↓
post_process → 截断 + 外部化到 result_store
    ↓
auto_compile_verify → 编译检查
    ↓
syntax_check_edited_files → tree-sitter 语法检查
    ↓
apply_post_turn_discipline → 步数提醒、重读检测
    ↓
继续下一轮 or finish_turn
```
