# cKunAgentic

跨平台桌面智能工作台 — 集成 AI 对话、代码编辑、终端管理三种工作模式。

## 技术栈

| 层 | 技术 | 用途 |
|---|---|---|
| 桌面框架 | Electron 33+ | 跨平台应用壳（Win / macOS / Linux） |
| 前端 UI | Vue 3 + Vite 6 | 渲染进程，SPA |
| 状态管理 | Pinia | 全局状态、模式切换、会话管理 |
| 代码编辑器 | Monaco Editor | IDE 模式核心编辑能力 |
| 终端模拟 | xterm.js + node-pty | SSH 模式终端渲染 + 本地 PTY |
| SSH 客户端 | ssh2 | 远程连接、SFTP、端口转发 |
| 文件监听 | chokidar | 文件树实时刷新 |
| 构建工具 | Vite + electron-vite | 前端构建 + Electron 集成 |
| 打包 | electron-builder | 跨平台安装包 |
| 后端框架 | Python 3.11+ / FastAPI | AI 能力层（对话、Agent、RAG） |
| ASGI 服务 | uvicorn | 运行 FastAPI |
| AI 推理 | vLLM (OpenAI 兼容) | 本地部署的大模型服务 |
| 向量存储 | ChromaDB | 本地向量索引，SQLite 后端 |
| 结构化存储 | SQLite | 对话历史、知识库元数据、任务记录 |
| Python 打包 | PyInstaller | 后端打包为独立 exe |

## 架构总览

```
┌─────────────────── Electron 应用 ───────────────────┐
│                                                      │
│  ┌─ Renderer (Vue 3) ─┐    ┌─ Main (Node.js) ─────┐ │
│  │                     │    │                       │ │
│  │  Work / IDE / SSH   │    │  node-pty (本地终端)   │ │
│  │  Monaco Editor      │    │  ssh2 (SSH 连接)      │ │
│  │  xterm.js           │    │  chokidar (文件监听)   │ │
│  │  Pinia              │    │                       │ │
│  │                     │    │  BackendManager       │ │
│  │  ← HTTP/REST →      │    │  (spawn python.exe)   │ │
│  │  ← WebSocket →      │    │  (健康检查/端口管理)    │ │
│  │                     │    │        ↓              │ │
│  └─────────────────────┘    └── localhost:port ────┘ │
│                                                      │
└──────────────────────┬───────────────────────────────┘
                       │
         ┌─────────────┴─────────────┐
         │   Python FastAPI Backend   │
         │   (bundled .exe)           │
         │                            │
         │   • Chat 流式对话 (SSE)     │
         │   • Agent + 工具调用        │
         │   • RAG + 向量检索          │
         │   • 知识库管理              │
         │   • 模型配置/路由           │
         └────────────────────────────┘
```

**三条数据流：**

- **终端 / SSH**：Renderer → Electron IPC → node-pty / ssh2（纯 Node.js，不经 Python）
- **AI 对话 / Agent**：Renderer → HTTP/SSE → Python FastAPI → vLLM 服务
- **文件操作**：Renderer → Electron IPC → Node fs（IDE 文件树）

## 项目结构

```
cKunAgentic/
├── electron/                          # Electron 主进程
│   ├── main.ts                        # 入口，窗口管理，托盘
│   ├── preload.ts                     # 安全桥接 API (contextBridge)
│   ├── backend-manager.ts             # Python 进程生命周期管理
│   ├── pty-manager.ts                 # node-pty 终端实例池
│   ├── ssh-manager.ts                 # ssh2 连接池
│   ├── file-watcher.ts                # chokidar 文件监听
│   └── ipc-handlers.ts                # IPC handler 注册
│
├── src/                               # Vue 3 渲染进程
│   ├── App.vue                        # 根组件：TitleBar + ModeTabs + Panel
│   ├── main.ts                        # Vue 入口
│   │
│   ├── layouts/
│   │   ├── TitleBar.vue               # 自定义标题栏 + 窗口控制
│   │   ├── ModeTabs.vue               # Work / IDE / SSH 标签切换
│   │   └── StatusBar.vue              # 底部状态栏（仅 IDE 模式显示）
│   │
│   ├── views/
│   │   ├── work/
│   │   │   ├── WorkView.vue           # Work 模式主布局
│   │   │   ├── WorkSidebar.vue        # 左侧导航栏
│   │   │   ├── ChatInput.vue          # AI 输入框 + 工作区/附件/语音/模型选择
│   │   │   └── ChatHistory.vue        # 对话历史列表（TODO）
│   │   │
│   │   ├── ide/
│   │   │   ├── IdeView.vue            # IDE 模式主布局（三栏）
│   │   │   ├── FileExplorer.vue       # 文件树 + 展开/折叠
│   │   │   ├── CodeEditor.vue         # Monaco Editor 封装
│   │   │   ├── EditorTabs.vue         # 编辑器标签页
│   │   │   ├── Breadcrumb.vue         # 文件路径面包屑
│   │   │   └── AiPanel.vue            # 右侧 AI 助手面板（TODO）
│   │   │
│   │   └── ssh/
│   │       ├── SshView.vue            # SSH 模式主布局
│   │       ├── SessionTabs.vue        # 终端会话标签页
│   │       ├── QuickStart.vue         # 快速连接宫格
│   │       ├── LocalTerminal.vue      # 本地终端 (node-pty + xterm.js)
│   │       └── RemoteTerminal.vue     # 远程终端 (ssh2 + xterm.js)（TODO）
│   │
│   ├── components/                    # 共享 UI 组件
│   │   ├── IconButton.vue
│   │   ├── DropdownSelector.vue
│   │   └── TreeView.vue              # 通用树组件（文件树复用）
│   │
│   ├── composables/                   # 组合式函数
│   │   ├── useBackend.ts             # HTTP 请求封装（自动发现端口）
│   │   ├── useSse.ts                 # SSE 流式连接
│   │   ├── useTerminal.ts            # xterm.js 实例管理
│   │   ├── useMonaco.ts              # Monaco 编辑器实例管理
│   │   └── useElectron.ts            # IPC 调用封装
│   │
│   ├── stores/                        # Pinia 状态
│   │   ├── app.ts                    # 全局：当前模式、主题、设置
│   │   ├── workspace.ts              # 工作区路径、文件树数据
│   │   ├── chat.ts                   # 对话历史、当前会话
│   │   ├── editor.ts                 # 打开的文件、当前标签
│   │   └── ssh.ts                    # SSH 会话列表、连接配置
│   │
│   ├── router/
│   │   └── index.ts
│   │
│   ├── styles/
│   │   ├── variables.css             # CSS 变量（颜色/间距/圆角）
│   │   ├── global.css                # 全局样式
│   │   └── theme-dark.css            # 暗色主题
│   │
│   └── types/                         # TypeScript 类型定义
│       ├── electron.d.ts             # IPC 通道类型
│       ├── backend.d.ts              # API 响应类型
│       └── models.ts                 # 业务模型
│
├── backend/                           # Python FastAPI 后端
│   ├── main.py                        # FastAPI 入口 + 路由注册
│   ├── config.py                      # 配置管理
│   ├── requirements.txt
│   │
│   ├── routes/
│   │   ├── chat.py                    # 对话接口（SSE 流式）
│   │   ├── agent.py                   # Agent 执行（TODO）
│   │   ├── rag.py                     # RAG 检索问答（TODO）
│   │   ├── knowledge.py               # 知识库 CRUD（TODO）
│   │   └── models.py                  # 模型配置管理（TODO）
│   │
│   ├── services/
│   │   ├── llm_adapter.py             # OpenAI 兼容客户端封装
│   │   ├── agent_engine.py            # Agent 执行引擎（TODO）
│   │   ├── agent_tools.py             # Agent 工具定义（TODO）
│   │   ├── rag_service.py             # BM25 + 向量混合检索（TODO）
│   │   ├── embedding_service.py       # 嵌入模型调用（TODO）
│   │   └── knowledge_store.py         # 知识库存储层（TODO）
│   │
│   ├── models/                        # SQLAlchemy ORM
│   │   └── schemas.py
│   │
│   └── db.py                          # SQLite 连接管理
│
├── resources/                         # 打包资源
│   ├── icon.ico                       # Windows 图标
│   ├── icon.icns                      # macOS 图标
│   └── icon.png                       # Linux 图标
│
├── electron-builder.yml               # 打包配置
├── package.json
├── vite.config.ts
├── tsconfig.json
├── tsconfig.node.json
├── pyproject.toml                     # Python 项目配置
└── README.md
```

## 分阶段功能计划

### Phase 0 — 项目脚手架（目标：三模式框架跑起来）

搭建 Electron + Vue 3 + Vite 基础工程，实现应用壳和模式切换。

**Electron 主进程：**
- [ ] 窗口创建，无边框窗口 + 自定义标题栏
- [ ] 窗口控制按钮（最小化/最大化/关闭）
- [ ] preload.ts 暴露安全 IPC API
- [ ] BackendManager：spawn Python 进程 + 健康检查 + 端口管理

**Vue 渲染进程：**
- [ ] App.vue 三层布局：TitleBar → ModeTabs → Panel
- [ ] 三模式切换动画（Work / IDE / SSH）
- [ ] CSS 变量体系，暗色主题
- [ ] Pinia 全局状态（当前模式）
- [ ] Ctrl+1/2/3 快捷键切换

**Python 后端：**
- [ ] FastAPI 最小骨架 + uvicorn 启动
- [ ] `/api/health` 健康检查端点
- [ ] 配置管理（模型地址、端口等）

**交付标准：** 应用启动，三个模式标签可切换，每个模式显示占位页面。

---

### Phase 1-A — Work 模式：UI + 对话

**前端（按 UI 设计稿实现）：**
- [ ] WorkSidebar.vue：侧边栏导航（新建任务/技能/自动化/任务列表/文件夹）
- [ ] ChatInput.vue：AI 输入框 + 工作区选择 + 附件 + 语音占位 + 模型选择器
- [ ] cKunAgentic 品牌图标 + 标题
- [ ] 技能/自动化/任务列表/文件夹 → TODO 占位，点击提示"功能开发中"
- [ ] 对话消息列表渲染（用户消息 + AI 回复）
- [ ] 流式输出打字机效果

**后端（对话核心）：**
- [ ] `POST /api/chat/stream` — SSE 流式对话
- [ ] llm_adapter.py — OpenAI 兼容客户端（连接 vLLM 服务）
- [ ] 多模型配置切换（Qwen3-VL Instruct / Thinking）
- [ ] 对话历史持久化（SQLite）
- [ ] 对话列表查询接口

**后端 TODO 占位（接口返回 501 + 提示信息）：**
- [ ] `/api/agent/*` — Agent 执行
- [ ] `/api/rag/*` — RAG 检索
- [ ] `/api/knowledge/*` — 知识库管理

**交付标准：** Work 模式可以对话，流式输出，切换模型，历史记录。其他入口显示"开发中"。

---

### Phase 1-B — IDE 模式：文件树 + 代码编辑

**前端：**
- [ ] FileExplorer.vue：文件树组件
  - [ ] 递归读取目录结构（Electron IPC → Node fs.readdir）
  - [ ] 展开/折叠文件夹
  - [ ] 文件类型图标着色（.py / .vue / .ts / .json / .md）
  - [ ] 右键菜单（新建文件/文件夹/重命名/删除）（TODO）
- [ ] chokidar 文件监听：新建/删除/重命名时自动刷新文件树
- [ ] CodeEditor.vue：Monaco Editor 集成
  - [ ] 打开文件 → 编辑器标签页
  - [ ] 语法高亮（Python / JavaScript / TypeScript / Vue / JSON / Markdown）
  - [ ] 行号 + Minimap
  - [ ] 多标签页切换 + 关闭
- [ ] EditorTabs.vue：标签页栏
- [ ] Breadcrumb.vue：当前文件路径面包屑
- [ ] StatusBar.vue：Git 分支 / 编码 / 语言 / 光标位置 / 缩进

**Electron 主进程：**
- [ ] `fs:readDir` — 递归读取目录
- [ ] `fs:readFile` — 读取文件内容
- [ ] `fs:writeFile` — 写入文件（TODO）
- [ ] `fs:watch` — chokidar 监听目录变化
- [ ] `fs:getFileStats` — 文件元信息（大小/修改时间）

**AiPanel.vue → TODO 占位：**
- [ ] 面板 UI 骨架（标签页 + 消息列表 + 输入框）
- [ ] 点击提示"AI 助手功能开发中"

**交付标准：** IDE 模式可以浏览文件树、打开文件、看到语法高亮和行号。AI 面板显示占位。

---

### Phase 1-C — SSH 模式：本地终端

**前端：**
- [ ] LocalTerminal.vue：xterm.js 终端渲染
  - [ ] 终端实例创建/销毁
  - [ ] 字体/配色方案（暗色终端主题）
  - [ ] 复制/粘贴（Ctrl+C/V）
  - [ ] 终端自适应缩放（窗口 resize）
- [ ] SessionTabs.vue：多终端标签页
  - [ ] 新建标签 / 关闭标签
  - [ ] 标签状态指示（连接中/已连接/已断开）
- [ ] QuickStart.vue：快速连接宫格
  - [ ] 保存的连接配置列表
  - [ ] 主机/IP 搜索框
  - [ ] 在线/离线状态指示
- [ ] 底部命令工具栏（常用命令一键执行）

**Electron 主进程：**
- [ ] pty-manager.ts：node-pty 终端池管理
  - [ ] `pty:create` — 创建 PTY 实例（指定 shell：cmd/powershell/bash）
  - [ ] `pty:data` — 终端输出数据转发到渲染进程
  - [ ] `pty:write` — 渲染进程输入转发到 PTY
  - [ ] `pty:resize` — 终端尺寸同步
  - [ ] `pty:destroy` — 销毁 PTY 实例
- [ ] 跨平台 shell 检测（Windows: cmd.exe / PowerShell, macOS: /bin/zsh, Linux: /bin/bash）

**远程终端 / 文件传输 / SSH 隧道 → TODO 占位：**
- [ ] RemoteTerminal.vue → 显示"远程连接功能开发中"
- [ ] SFTP 文件传输（TODO）
- [ ] SSH 端口转发 / 隧道（TODO）

**交付标准：** SSH 模式可以打开本地终端、多标签、输入命令、看到输出。远程连接入口显示占位。

---

### Phase 2 — SSH 模式增强（后续迭代）

- [ ] ssh2 远程连接（密钥认证 / 密码认证）
- [ ] 远程终端（ssh2 shell channel → xterm.js）
- [ ] SFTP 文件传输面板
- [ ] SSH 隧道管理（本地端口转发 / 远程端口转发）
- [ ] 连接配置持久化（加密存储密码/密钥）

### Phase 3 — Agent 智能体（后续迭代）

- [ ] Agent 执行引擎（ReAct / Function Calling 循环）
- [ ] 工具定义框架（统一的 Tool schema）
- [ ] 内置工具：文件读写、终端执行、Web 抓取、代码分析
- [ ] 跨进程工具桥：Python Agent → HTTP → Electron → node-pty/fs
- [ ] Agent 执行过程可视化（思考链 + 工具调用展示）

### Phase 4 — RAG + 知识库（后续迭代）

- [ ] ChromaDB 向量存储集成
- [ ] 文档解析（PDF / DOCX / Markdown / 代码文件）
- [ ] 文本分块 + 嵌入向量生成
- [ ] BM25 + 向量混合检索
- [ ] 知识库 CRUD 管理界面
- [ ] RAG 增强的对话模式

### Phase 5 — 打包分发（后续迭代）

- [ ] PyInstaller 打包 Python 后端为 exe
- [ ] Python embeddable package 方案评估
- [ ] electron-builder 跨平台打包（.exe / .dmg / .AppImage）
- [ ] electron-updater 自动更新
- [ ] CI/CD 流水线（GitHub Actions）

## 开发环境搭建

### 前置条件

```
Node.js 20+
Python 3.11+
Git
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

# 开发模式启动（Electron + Vite dev server）
npm run dev

# 打包
npm run build
```

### 开发命令

```bash
npm run dev          # 开发模式（Vite HMR + Electron）
npm run dev:backend  # 单独启动 Python 后端（开发时用）
npm run build        # 构建生产版本
npm run package      # 打包安装包
npm run lint         # 代码检查
```

## 关键设计决策记录

| 决策 | 选择 | 理由 |
|---|---|---|
| 桌面框架 | Electron | 生态成熟，node-pty/Monaco 原生支持，跨平台兼容性最好 |
| 终端方案 | node-pty + xterm.js | VS Code 同款方案，经过海量用户验证 |
| 代码编辑器 | Monaco Editor | VS Code 内核，功能完整，语法高亮/补全/Minimap 开箱即用 |
| SSH | ssh2 | 纯 JS 实现，零原生依赖，支持密钥/密码/SFTP/端口转发 |
| AI 后端 | Python FastAPI | AI Agent 生态（LangChain/向量库/工具链）Python 是首选 |
| 后端打包 | PyInstaller | 最成熟的 Python 打包方案，后续可切 Nuitka 优化 |
| 向量存储 | ChromaDB | 本地文件存储，无需外部服务，pip install 即用 |
| 结构化存储 | SQLite | 轻量嵌入，对话/知识库/任务记录统一存储 |
| 进程通信 | HTTP + SSE | 简单可靠，SSE 满足流式需求，不需要 WebSocket 的复杂度 |
| IPC 安全 | contextBridge | Electron 推荐方案，渲染进程不直接访问 Node API |

## License

Private
