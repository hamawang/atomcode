# cKunAgentic

跨平台桌面智能工作台 — 集成 AI 对话、代码编辑、终端管理三种工作模式。深色 IDE 风格界面，统一字体（Segoe UI / SF Pro）与配色。

## 功能特性

- **Work 模式**：AI 对话（流式 + 思考链）、多模型切换、@ 技能标签、本地工作区管理
- **IDE 模式**：Monaco 编辑器、文件树、AI 助手面板、代码 diff 预览
- **SSH 模式**：本地终端（node-pty）+ 远程终端（ssh2）、连接配置管理、目录浏览
- **定时任务**：Cron 表达式调度，AI 任务后台执行
- **技能系统**：用户上传技能包，@ 触发注入到 prompt
- **统一基础设施**：后端进程生命周期管理、SSE 流式响应、IPC 安全桥接

## 技术栈

### 桌面端

| 层 | 技术 | 用途 |
|---|---|---|
| 桌面框架 | Electron 33+ | 跨平台应用壳（Win / macOS / Linux） |
| 前端 UI | Vue 3 + Vite 6 | 渲染进程，SPA |
| 状态管理 | Pinia | 全局状态、模式切换、会话管理 |
| 代码编辑器 | Monaco Editor | IDE 模式核心编辑能力 |
| 终端模拟 | xterm.js + node-pty | SSH 模式本地终端 |
| 远程终端 | ssh2 | SSH 连接、远程 shell、SFTP |
| 构建工具 | electron-vite | Vite + Electron 集成 |
| 打包 | electron-builder | 跨平台安装包 |

### 后端

| 层 | 技术 | 用途 |
|---|---|---|
| 框架 | Python 3.11+ / FastAPI | AI 能力层（对话、模型路由、工作区） |
| ASGI | uvicorn | 运行 FastAPI |
| LLM 客户端 | openai SDK | OpenAI 兼容协议（vLLM / Ollama / OpenAI） |
| HTTP 客户端 | httpx | 后端内部请求 / 调试日志 |
| 关系存储 | SQLite | 对话历史、会话状态、任务记录 |
| 打包 | PyInstaller | 后端打包为独立 exe |

> **定时任务调度在渲染端**：使用 `composables/useScheduler.ts` 的 `setInterval`（30 秒轮询）触发，不依赖后端调度器。

## 架构总览

```
┌─────────────────── Electron 应用壳 ───────────────────┐
│                                                       │
│  ┌─ Renderer (Vue 3) ─┐    ┌─ Main (Node.js) ─────┐  │
│  │                     │    │                       │  │
│  │  Work / IDE / SSH   │    │  node-pty (本地终端)  │  │
│  │  Monaco Editor      │    │  ssh2 (远程终端)       │  │
│  │  xterm.js           │    │                       │  │
│  │  Pinia              │    │  BackendManager       │  │
│  │                     │    │  (spawn python.exe)   │  │
│  │  ← HTTP / SSE →     │    │  (健康检查/端口管理)   │  │
│  │  ← Electron IPC →   │    │  (PTY/SSH 会话池)     │  │
│  │                     │    │        ↓              │  │
│  └─────────────────────┘    └─── localhost:port ───┘  │
│                                                       │
└───────────────────────┬───────────────────────────────┘
                        │
        ┌───────────────┴────────────────┐
        │     Python FastAPI Backend     │
        │     (uvicorn / bundled exe)    │
        │                                │
        │  • Chat 流式对话 (SSE)          │
        │  • 工作区 / 会话持久化 (SQLite) │
        │  • 模型配置 / 路由             │
        │  • 定时任务调度 (APScheduler)   │
        │  • 技能包管理                   │
        └───────────────┬────────────────┘
                        │
                  vLLM (OpenAI 兼容)
```

**三条数据流：**

- **AI 对话 / 工作区**：Renderer → HTTP/SSE → Python FastAPI
- **终端 / SSH**：Renderer → Electron IPC → node-pty / ssh2（纯 Node.js，不经 Python）
- **文件操作**：Renderer → Electron IPC → Node fs（IDE 文件树）

## 项目结构

```
cKunAgentic/
├── electron/                          # Electron 主进程
│   ├── main.ts                        # 入口，窗口管理，托盘，IPC handler 注册
│   ├── preload.ts                     # 安全桥接 API (contextBridge)
│   ├── backend-manager.ts             # Python 进程生命周期管理（启动/健康检查/重启）
│   ├── pty-manager.ts                 # node-pty 终端实例池
│   └── ssh-manager.ts                 # ssh2 连接池
│
├── src/                               # Vue 3 渲染进程
│   ├── App.vue                        # 根组件：TitleBar + 当前模式视图
│   ├── main.ts                        # Vue 入口
│   ├── monaco-setup.ts                # Monaco 编辑器初始化
│   ├── env.d.ts                       # window.electronAPI 类型声明
│   │
│   ├── api/
│   │   └── client.ts                  # 后端 HTTP / SSE 客户端
│   │
│   ├── layouts/
│   │   └── TitleBar.vue               # 自定义标题栏 + 模式标签 (Work/IDE/SSH)
│   │
│   ├── views/                         # 三大模式主视图
│   │   ├── work/WorkView.vue
│   │   ├── ide/IdeView.vue
│   │   └── ssh/SshView.vue
│   │
│   ├── components/
│   │   ├── common/
│   │   │   └── ToastContainer.vue     # 全局消息提示
│   │   │
│   │   ├── work/
│   │   │   ├── WorkSidebar.vue        # 左侧导航：新建任务/技能/任务列表/定时
│   │   │   ├── ChatInput.vue          # AI 输入框（@ 技能 / 模型选择 / 发送）
│   │   │   ├── ChatMessages.vue       # 消息流（用户/AI，含思考链折叠）
│   │   │   ├── modals/
│   │   │   │   └── InstallSkillDialog.vue   # 上传技能包
│   │   │   └── pages/
│   │   │       ├── SkillsPage.vue     # 技能管理（列表/安装/删除）
│   │   │       ├── TasksPage.vue      # 定时任务管理
│   │   │       └── AutomationPage.vue # 自动化记录
│   │   │
│   │   ├── ide/
│   │   │   ├── FileExplorer.vue       # 资源管理器（树形 + AI 切换）
│   │   │   ├── CodeEditor.vue         # Monaco 编辑器封装（markRaw 防代理）
│   │   │   ├── AiChatPanel.vue        # IDE 模式 AI 助手（含 diff 预览）
│   │   │   └── DiffPreview.vue        # 代码 diff 渲染
│   │   │
│   │   └── ssh/
│   │       ├── SshSidebar.vue         # SSH 模式侧边栏（首页/新建远程/远程管理/本地终端/设置）
│   │       ├── ConnectionModal.vue    # 新建/编辑 SSH 连接
│   │       ├── DirectoryPanel.vue     # 远程目录浏览（SFTP）
│   │       ├── LocalTerminal.vue      # 本地终端（node-pty + xterm.js）
│   │       └── RemoteTerminal.vue     # 远程终端（ssh2 shell + xterm.js）
│   │
│   ├── composables/
│   │   └── useScheduler.ts            # 定时任务单例调度器
│   │
│   ├── stores/                        # Pinia 状态
│   │   ├── app.ts                     # 全局：后端端口、模型列表
│   │   ├── chat.ts                    # Work 模式对话
│   │   ├── ide.ts                     # IDE 模式 AI 会话 + 编辑器
│   │   ├── ssh.ts                     # SSH 会话池 + 连接配置
│   │   ├── skills.ts                  # 技能加载与 @ 触发
│   │   ├── automation.ts              # 自动化任务持久化
│   │   └── toast.ts                   # 消息提示
│   │
│   └── styles/
│       ├── variables.css              # CSS 变量（颜色/字体/间距/圆角）
│       └── global.css                 # 全局样式（重置 + 滚动条 + 文本基础）
│
├── backend/                           # Python FastAPI 后端
│   ├── main.py                        # FastAPI 入口 + 路由注册 + 启动配置
│   ├── config.py                      # 配置管理（多模型 + LLM 地址）
│   ├── database.py                    # SQLite 操作层
│   ├── llm_adapter.py                 # OpenAI 兼容流式客户端
│   ├── requirements.txt
│   │
│   └── routes/
│       ├── chat.py                    # 对话接口（SSE 流式）
│       ├── models.py                  # 模型配置查询
│       ├── agent.py                   # Agent 占位（返回 501）
│       └── workspace.py               # 工作区 CRUD
│
├── electron.vite.config.ts            # electron-vite 构建配置
├── electron-builder.yml               # 打包配置
├── package.json
├── tsconfig.json / tsconfig.web.json / tsconfig.node.json
└── README.md
```

## 核心模块说明

### Electron 主进程

- **[main.ts](file:///d:/workspace/cKunAgentic/electron/main.ts)** — 入口。负责窗口创建（无边框 + 自定义标题栏）、后端启动协调、IPC handler 注册（pty/ssh/fs/win/backend:status），并通过 `onBackendStatus` 事件将后端就绪端口广播到渲染进程。
- **[preload.ts](file:///d:/workspace/cKunAgentic/electron/preload.ts)** — 通过 `contextBridge.exposeInMainWorld('electronAPI', ...)` 暴露受限 API。类型契约在 `src/env.d.ts`。
- **[backend-manager.ts](file:///d:/workspace/cKunAgentic/electron/backend-manager.ts)** — Python 进程生命周期：spawn、健康检查、自动重启、端口发现。`backend:status` 事件供渲染端订阅。
- **[pty-manager.ts](file:///d:/workspace/cKunAgentic/electron/pty-manager.ts)** — node-pty 实例池。`create` / `write` / `resize` / `destroy` + 跨平台 shell 检测（cmd / PowerShell / bash / zsh）。
- **[ssh-manager.ts](file:///d:/workspace/cKunAgentic/electron/ssh-manager.ts)** — ssh2 连接池。支持密码 / 密钥认证、shell channel、SFTP。

### 渲染进程：模式入口

- **[App.vue](file:///d:/workspace/cKunAgentic/src/App.vue)** — 根布局：`TitleBar` + 当前模式视图。模式切换由 `app.currentMode` 驱动。
- **[TitleBar.vue](file:///d:/workspace/cKunAgentic/src/layouts/TitleBar.vue)** — 自定义标题栏。包含拖拽区、Work/IDE/SSH 三个等宽标签（80px/个）、窗口控制按钮。

### 渲染进程：Work 模式

- **[WorkView.vue](file:///d:/workspace/cKunAgentic/src/views/work/WorkView.vue)** — Work 模式主布局：左 `WorkSidebar`（240px 黑底），右内容区（#111 灰底，最大宽度 820px 居中）。
- **[WorkSidebar.vue](file:///d:/workspace/cKunAgentic/src/components/work/WorkSidebar.vue)** — 左侧导航：新建任务 / 技能 / 定时任务 / 任务列表（垂直排列，无搜索框，无 pinned 组）。
- **[ChatInput.vue](file:///d:/workspace/cKunAgentic/src/components/work/ChatInput.vue)** — AI 输入框。支持 `@技能` 触发菜单、附件占位、模型选择下拉、Enter 发送 / Shift+Enter 换行。
- **[ChatMessages.vue](file:///d:/workspace/cKunAgentic/src/components/work/ChatMessages.vue)** — 消息流渲染。包含思考链（可折叠 "思考中" / "已思考"）、代码块高亮、流式光标。
- **[pages/SkillsPage.vue](file:///d:/workspace/cKunAgentic/src/components/work/pages/SkillsPage.vue)** — 技能管理：已安装技能列表、安装新技能、上传 `.zip` 技能包。
- **[pages/TasksPage.vue](file:///d:/workspace/cKunAgentic/src/components/work/pages/TasksPage.vue)** — 定时任务管理：CRUD + 启用/暂停 + 上次执行结果。
- **[pages/AutomationPage.vue](file:///d:/workspace/cKunAgentic/src/components/work/pages/AutomationPage.vue)** — 自动化记录查看。
- **[modals/InstallSkillDialog.vue](file:///d:/workspace/cKunAgentic/src/components/work/modals/InstallSkillDialog.vue)** — 上传技能包对话框。

### 渲染进程：IDE 模式

- **[IdeView.vue](file:///d:/workspace/cKunAgentic/src/views/ide/IdeView.vue)** — IDE 模式主布局：左 `FileExplorer`（资源管理器），中 `CodeEditor`（编辑器），右 `AiChatPanel`（AI 助手，可隐藏）。
- **[FileExplorer.vue](file:///d:/workspace/cKunAgentic/src/components/ide/FileExplorer.vue)** — 资源管理器。标题栏右侧包含 AI 图标（紫色 #818CF8 active 状态）和文件夹按钮。树形递归展示，右键菜单支持新建/重命名/删除。
- **[CodeEditor.vue](file:///d:/workspace/cKunAgentic/src/components/ide/CodeEditor.vue)** — Monaco 封装。使用 `markRaw` 防止 Vue 代理 Monaco 实例。监听文件切换重建模型，文件 tab 滚动条隐藏。
- **[AiChatPanel.vue](file:///d:/workspace/cKunAgentic/src/components/ide/AiChatPanel.vue)** — IDE 模式 AI 助手。复用 `useIdeStore`，多会话管理，支持代码上下文注入和 diff 预览。
- **[DiffPreview.vue](file:///d:/workspace/cKunAgentic/src/components/ide/DiffPreview.vue)** — 代码 diff 渲染。AI 建议改动时显示并排/行内 diff。

### 渲染进程：SSH 模式

- **[SshView.vue](file:///d:/workspace/cKunAgentic/src/views/ssh/SshView.vue)** — SSH 模式主布局：左 `SshSidebar`（首页/新建远程/远程管理/本地终端/设置），右内容区（终端 tab 栏 + 当前终端）。`v-if` 控制终端容器避免 xterm.js 尺寸计算错误。
- **[SshSidebar.vue](file:///d:/workspace/cKunAgentic/src/components/ssh/SshSidebar.vue)** — SSH 模式侧边栏。菜单项：首页（不可关闭）、新建远程、远程管理、本地终端、设置。
- **[ConnectionModal.vue](file:///d:/workspace/cKunAgentic/src/components/ssh/ConnectionModal.vue)** — 新建/编辑 SSH 连接对话框。字段：名称、主机、端口、用户名、密码/私钥。
- **[LocalTerminal.vue](file:///d:/workspace/cKunAgentic/src/components/ssh/LocalTerminal.vue)** — 本地终端。xterm.js + node-pty，附 fit / web-links addon。
- **[RemoteTerminal.vue](file:///d:/workspace/cKunAgentic/src/components/ssh/RemoteTerminal.vue)** — 远程终端。xterm.js + ssh2 shell channel。
- **[DirectoryPanel.vue](file:///d:/workspace/cKunAgentic/src/components/ssh/DirectoryPanel.vue)** — 远程目录浏览（SFTP）。

### 状态管理（Pinia stores）

- **[app.ts](file:///d:/workspace/cKunAgentic/src/stores/app.ts)** — 全局：后端端口（`backendPort`，由 `onBackendStatus` 事件填充）、可用模型列表（从 `/api/models` 拉取）、错误日志。
- **[chat.ts](file:///d:/workspace/cKunAgentic/src/stores/chat.ts)** — Work 模式对话：会话列表、消息、当前会话、模型选择、SSE 流式发送与中止、工作区列表。
- **[ide.ts](file:///d:/workspace/cKunAgentic/src/stores/ide.ts)** — IDE 模式 AI 会话：`showAiPanel` 全局开关、`setCodeEditor` 注入当前编辑器实例、`extractCodeBlocks` 解析 markdown 代码块。
- **[ssh.ts](file:///d:/workspace/cKunAgentic/src/stores/ssh.ts)** — SSH 会话池（local / remote 区分）、连接配置 CRUD、tab 上下文菜单动作。
- **[skills.ts](file:///d:/workspace/cKunAgentic/src/stores/skills.ts)** — 技能加载、查询、@ 触发过滤、注入到 prompt。
- **[automation.ts](file:///d:/workspace/cKunAgentic/src/stores/automation.ts)** — 自动化任务持久化。
- **[toast.ts](file:///d:/workspace/cKunAgentic/src/stores/toast.ts)** — 全局消息提示队列。

### 组合式与 API

- **[useScheduler.ts](file:///d:/workspace/cKunAgentic/src/composables/useScheduler.ts)** — 定时任务调度器单例（避免 HMR 多实例）。
- **[api/client.ts](file:///d:/workspace/cKunAgentic/src/api/client.ts)** — 后端 HTTP / SSE 客户端。`api` 对象封装 REST 调用；`streamChat` 暴露 EventSource 风格的流式订阅。
- **[monaco-setup.ts](file:///d:/workspace/cKunAgentic/src/monaco-setup.ts)** — Monaco 环境初始化（web worker 配置）。

### Python 后端

- **[main.py](file:///d:/workspace/cKunAgentic/backend/main.py)** — FastAPI 入口。注册路由、配置 CORS、启动 uvicorn。
- **[config.py](file:///d:/workspace/cKunAgentic/backend/config.py)** — 多模型配置（`get_model_configs()` 返回 `full_id` + `provider`）。
- **[database.py](file:///d:/workspace/cKunAgentic/backend/database.py)** — SQLite 操作层：会话 CRUD、消息存储、工作区、任务记录。
- **[llm_adapter.py](file:///d:/workspace/cKunAgentic/backend/llm_adapter.py)** — OpenAI 兼容异步流式客户端。处理 `reasoning_content` / `reasoning` 两种思考内容字段（适配 vLLM `--reasoning-parser qwen3`）。
- **[routes/chat.py](file:///d:/workspace/cKunAgentic/backend/routes/chat.py)** — 对话接口。`POST /api/chat/stream` 返回 SSE 流。
- **[routes/models.py](file:///d:/workspace/cKunAgentic/backend/routes/models.py)** — 模型配置查询（供前端下拉框使用）。
- **[routes/workspace.py](file:///d:/workspace/cKunAgentic/backend/routes/workspace.py)** — 工作区 CRUD。
- **[routes/agent.py](file:///d:/workspace/cKunAgentic/backend/routes/agent.py)** — Agent 占位路由（返回 501）。

## 关键设计决策

| 决策 | 选择 | 理由 |
|---|---|---|
| 桌面框架 | Electron | node-pty / Monaco 原生支持，跨平台生态成熟 |
| 终端方案 | node-pty + xterm.js | VS Code 同款方案，经过海量用户验证 |
| 代码编辑器 | Monaco Editor | VS Code 内核，语法高亮/补全/Minimap 开箱即用 |
| SSH | ssh2 | 纯 JS，零原生依赖，支持密钥/密码/SFTP |
| AI 后端 | Python FastAPI | LLM / Agent / 向量库生态首选 |
| LLM 协议 | OpenAI 兼容 | 兼容 vLLM / Ollama / OpenAI / Azure 部署 |
| 关系存储 | SQLite | 轻量嵌入，无需外部服务 |
| 进程通信 | HTTP + SSE | 简单可靠，SSE 满足流式需求 |
| 渲染-主进程桥 | contextBridge | Electron 安全方案，渲染端不直连 Node |
| 主题 | 暗色统一（#000 侧边 / #111 主区） | IDE 风格，长时间使用低眼疲劳 |
| 字体 | 系统默认无衬线栈 | Win/macOS 平台原生，零外部字体加载 |
| Monaco 反应性 | markRaw 包裹 | 避免 Vue 深度代理破坏 Monaco 内部状态 |

## 开发环境搭建

### 前置条件

```
Node.js 20+
Python 3.11+
Git
可访问的 OpenAI 兼容 LLM 服务（vLLM / Ollama / OpenAI）
```

### 启动步骤

```bash
# 克隆项目
git clone <repo-url>
cd cKunAgentic

# 安装前端依赖
npm install

# 安装 Python 依赖
cd backend
pip install -r requirements.txt
cd ..

# 开发模式启动（Electron + Vite dev server）
npm run dev

# 仅启动后端（开发时用，便于单独调试）
npm run dev:backend
```

### LLM 配置

在 `backend/config.py` 中配置模型。`get_model_configs()` 返回模型列表（`full_id` + `provider`），后端路由 `/api/models` 将其暴露给前端下拉框。

```python
# 示例：vLLM 部署的 Qwen3-VL
{"full_id": "Qwen/Qwen3-VL-8B-Instruct", "provider": "vllm", "base_url": "http://.../v1"}
```

### 开发命令

```bash
npm run dev          # 开发模式（Vite HMR + Electron）
npm run dev:backend  # 单独启动 Python 后端
npm run build        # 构建生产版本（输出 out/）
```

## 已实现功能

- [x] **应用壳**：三模式切换、无边框窗口、自定义标题栏、托盘
- [x] **后端协调**：spawn + 健康检查 + 端口发现 + 自动重启
- [x] **Work 模式**：AI 流式对话、思考链折叠、模型切换、@ 技能注入
- [x] **技能系统**：技能包上传、@ 触发、prompt 注入
- [x] **定时任务**：CRUD、Cron 表达式、上次结果查看
- [x] **IDE 模式**：文件树（递归 + 展开/折叠 + 右键菜单）、Monaco 编辑器、tab 栏、代码 diff 预览
- [x] **IDE AI 助手**：多会话、代码上下文注入、diff 预览
- [x] **SSH 模式**：本地终端、远程终端（密码/密钥）、连接配置管理、目录浏览
- [x] **样式体系**：CSS 变量、暗色主题、统一字体

## 后续迭代

- **Agent 智能体**：工具调用循环、跨进程工具桥（Python → Electron → Node fs/pty）
- **RAG / 知识库**：文档解析、嵌入向量、混合检索
- **打包分发**：PyInstaller + electron-builder 跨平台安装包、electron-updater 自动更新
- **CI/CD**：GitHub Actions 流水线

## License

Private
