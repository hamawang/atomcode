# cKunAgentic Work模式功能扩展设计文档

**日期：** 2026-06-28
**状态：** 已确认
**架构：** 混合架构（Electron负责系统交互 + Python FastAPI负责AI业务逻辑）

---

## 1. 整体架构

### 1.1 架构选择
采用**混合架构**，各取所长：
- **Electron主进程/渲染进程**：负责UI渲染、系统对话框（目录选择、文件选择）、文件上传、系统通知、PTY终端执行、本地文件系统访问
- **Python FastAPI后端**：负责AI核心业务逻辑，包括LLM调用、技能管理、Function Calling调度、定时任务调度、任务队列、数据持久化
- **SQLite**：统一数据存储，保存工作区、技能、定时任务、任务历史、附件元数据等
- **通信方式**：前端→后端通过HTTP REST API + SSE（流式响应/实时更新）；后端需要调用Electron能力时通过HTTP接口或IPC中转

### 1.2 UI布局
采用**两栏布局**，完全匹配用户提供的设计图：

```
┌──────────────────┬────────────────────────────────────────────┐
│ 左侧边栏 (180px)  │ 主内容区（flex:1，居中对齐，最大宽度820px）│
│                  │                                            │
│ ┌──────────────┐ │  ┌──────────────────────────────────────┐ │
│ │ + 新建任务    │ │  │                                      │ │
│ └──────────────┘ │  │  Hero / 聊天消息区域                 │ │
│                  │  │                                      │ │
│ ⚡ 技能         │  │                                      │ │
│ ⚙️ 自动化       │  │  ┌──────────────────────────────────┐ │ │
│ ☰ 任务列表      │  │  │ 输入框 + 工作区/附件/模型/发送    │ │ │
│                  │  │  └──────────────────────────────────┘ │ │
│ ─────────────── │ │                                            │
│ 📁 项目1        │ └────────────────────────────────────────────┘
│ 📁 项目2        │
│                  │
│ ─────────────── │
│ 👤 CK   Pro     │
└──────────────────┴────────────────────────────────────────────┘
```

- **左侧边栏**：新建任务按钮 + 功能导航（技能/自动化/任务列表） + 工作区项目列表 + 底部用户信息
- **主内容区**：
  - 无对话时显示Hero页：CK Logo + 标题 + 大输入框
  - 有对话时显示聊天消息流 + 底部输入框
- **功能交互**：点击功能按钮（工作区/附件/技能/自动化/任务列表）弹出对应模态框，不常驻右侧面板

---

## 2. 模块1：工作区（Workspace）

### 2.1 功能范围
1. **多工作区管理**：支持添加/选择/删除多个本地工作目录
2. **目录选择**：通过Electron的`fsSelectFolder`API选择本地目录
3. **工作区切换**：侧边栏显示已添加的工作区列表，点击切换，激活项高亮显示
4. **权限控制**：AI仅能读写当前激活工作区内的文件，工作区外文件操作需要用户明确授权
5. **持久化**：工作区列表保存到SQLite，启动时自动加载上次激活的工作区
6. **IDE联动**：后续可扩展支持自动获取IDE当前打开的项目作为工作区

### 2.2 数据模型
```sql
CREATE TABLE IF NOT EXISTS workspaces (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    path TEXT NOT NULL UNIQUE,
    is_active INTEGER DEFAULT 0,
    created_at TEXT DEFAULT (datetime('now')),
    updated_at TEXT DEFAULT (datetime('now'))
);
```

### 2.3 API接口
| 方法 | 路径 | 描述 |
|------|------|------|
| GET | `/api/workspaces` | 获取所有工作区列表 |
| POST | `/api/workspaces` | 添加新工作区（传入路径，自动获取目录名作为name） |
| PATCH | `/api/workspaces/:id/activate` | 激活指定工作区 |
| DELETE | `/api/workspaces/:id` | 删除工作区（不删除实际文件） |
| GET | `/api/workspaces/current` | 获取当前激活的工作区 |
| GET | `/api/workspaces/files` | 列出指定目录下的文件（query参数path） |
| GET | `/api/workspaces/file` | 读取文件内容（query参数path） |
| POST | `/api/workspaces/file` | 写入文件内容 |

### 2.4 Electron能力复用
- 复用现有`fsSelectFolder`、`fsReadDir`、`fsReadFile`API
- 新增`fsWriteFile`IPC接口供后端调用

---

## 3. 模块2：附件（Attachments）

### 3.1 功能范围
1. **上传方式**：支持点击按钮选择文件、拖拽文件到输入框上传
2. **文件类型支持**：
   - 文本/代码文件：直接读取内容作为上下文发给AI
   - 图片文件：支持多模态模型（如Qwen3-VL）直接识别
   - 其他二进制文件：后续扩展解析（PDF/Excel等），初期仅保存文件信息
3. **UI展示**：已选择文件在输入框上方以标签形式显示，支持点击移除
4. **消息关联**：附件与消息绑定，在聊天消息中显示：
   - 图片：直接显示缩略图预览
   - 其他文件：显示文件名、大小、下载按钮
5. **存储**：上传文件保存到用户数据目录下`uploads/`文件夹，数据库记录元信息
6. **大小限制**：单文件最大50MB

### 3.2 数据模型
```sql
CREATE TABLE IF NOT EXISTS attachments (
    id TEXT PRIMARY KEY,
    message_id TEXT REFERENCES messages(id) ON DELETE CASCADE,
    filename TEXT NOT NULL,
    original_name TEXT NOT NULL,
    file_path TEXT NOT NULL,
    file_type TEXT NOT NULL, -- 'text', 'image', 'other'
    file_size INTEGER NOT NULL,
    mime_type TEXT,
    created_at TEXT DEFAULT (datetime('now'))
);
```

需要给现有messages表增加附件关联字段，或者通过attachments表的message_id外键关联即可。

### 3.3 API接口
| 方法 | 路径 | 描述 |
|------|------|------|
| POST | `/api/attachments/upload` | 上传文件（multipart/form-data），返回附件元信息 |
| GET | `/api/attachments/:id` | 获取附件内容（支持图片预览/文件下载） |
| DELETE | `/api/attachments/:id` | 删除附件 |

### 3.4 前端交互
- 点击输入框「📎 附件」按钮弹出文件选择对话框
- 拖拽文件到输入框区域自动触发上传
- 上传进度显示，上传完成后文件以标签形式展示在输入框上方
- 发送消息时附带已选择的附件ID列表
- 消息加载时附带附件信息，渲染对应预览

---

## 4. 模块3：技能（Skills）

### 4.1 功能范围
1. **预设技能库**：内置常用技能模板：
   - 🔍 代码审查：分析代码质量，发现bug，给出改进建议
   - 📝 文档生成：自动为代码生成注释和文档
   - 🧪 测试生成：为函数生成单元测试用例
   - 🔄 代码重构：优化代码结构，提升可读性
   - 🐛 Bug修复：分析错误信息，定位修复bug
   - 📊 数据分析：分析数据文件，生成可视化图表
2. **自定义技能**：用户可以创建/编辑/删除自己的技能：
   - 技能名称、图标、描述
   - 系统提示词（System Prompt）
   - 可用工具配置（哪些内置工具允许该技能调用）
3. **技能触发方式**：
   - 点击侧边栏「⚡ 技能」打开技能库模态框，选择技能直接使用
   - 在输入框输入`@`弹出技能选择菜单，快速选择技能
   - AI通过Function Calling自动选择合适的工具执行任务
4. **工具系统（Function Calling）**：内置可注册工具框架：
   - 文件操作：读取文件、写入文件、列目录
   - 终端执行：运行shell命令、执行代码
   - 网络搜索：查询实时信息（后续扩展）
   - 代码分析：AST分析、依赖分析等
   - 工具采用装饰器注册模式，方便后续扩展

### 4.2 数据模型
```sql
CREATE TABLE IF NOT EXISTS skills (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    icon TEXT DEFAULT '⚡',
    description TEXT,
    system_prompt TEXT NOT NULL,
    tools_config TEXT DEFAULT '[]', -- JSON数组，允许使用的工具ID列表
    is_builtin INTEGER DEFAULT 0, -- 1=内置技能，不可删除
    created_at TEXT DEFAULT (datetime('now')),
    updated_at TEXT DEFAULT (datetime('now'))
);
```

应用初始化时自动插入预设内置技能数据。

### 4.3 API接口
| 方法 | 路径 | 描述 |
|------|------|------|
| GET | `/api/skills` | 获取所有技能列表（内置+自定义） |
| POST | `/api/skills` | 创建自定义技能 |
| PATCH | `/api/skills/:id` | 更新技能 |
| DELETE | `/api/skills/:id` | 删除自定义技能（内置技能返回403） |
| POST | `/api/skills/:id/invoke` | 调用技能执行任务 |

---

## 5. 模块4：自动化/定时任务（Automation）

### 5.1 功能范围
1. **定时任务CRUD**：支持创建/编辑/删除/启用/禁用定时任务
2. **任务配置项**：
   - 任务名称、描述
   - Cron表达式（支持简单选项：每天/每周/每月，也支持自定义cron）
   - 任务提示词（要AI执行的指令）
   - 关联技能（可选，执行时自动使用指定技能）
   - 指定模型（可选）
   - 启用/禁用开关
3. **执行机制**：
   - 使用Python APScheduler作为调度器，应用启动时自动加载所有启用的定时任务
   - 到时间自动触发执行，创建后台任务运行
   - 执行完成后通过Electron发送系统通知
4. **执行历史**：记录每次任务执行的时间、状态、结果、错误信息，可查看日志
5. **手动触发**：支持手动立即执行一次定时任务

### 5.2 数据模型
```sql
CREATE TABLE IF NOT EXISTS scheduled_tasks (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    description TEXT,
    cron_expression TEXT NOT NULL,
    prompt TEXT NOT NULL,
    skill_id TEXT REFERENCES skills(id),
    model_id TEXT,
    is_enabled INTEGER DEFAULT 1,
    notify_on_complete INTEGER DEFAULT 1,
    created_at TEXT DEFAULT (datetime('now')),
    updated_at TEXT DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS scheduled_task_runs (
    id TEXT PRIMARY KEY,
    scheduled_task_id TEXT REFERENCES scheduled_tasks(id) ON DELETE CASCADE,
    status TEXT NOT NULL, -- 'running', 'success', 'failed'
    result TEXT,
    error_message TEXT,
    started_at TEXT NOT NULL,
    completed_at TEXT
);
```

### 5.3 API接口
| 方法 | 路径 | 描述 |
|------|------|------|
| GET | `/api/scheduled-tasks` | 获取所有定时任务列表 |
| POST | `/api/scheduled-tasks` | 创建定时任务 |
| PATCH | `/api/scheduled-tasks/:id` | 更新定时任务 |
| DELETE | `/api/scheduled-tasks/:id` | 删除定时任务 |
| POST | `/api/scheduled-tasks/:id/toggle` | 切换启用/禁用状态 |
| POST | `/api/scheduled-tasks/:id/run` | 立即手动执行一次任务 |
| GET | `/api/scheduled-tasks/:id/runs` | 获取任务执行历史列表 |

### 5.4 前端交互
- 点击侧边栏「⚙️ 自动化」打开模态框，展示任务列表
- 每个任务有toggle开关控制启用/禁用
- 点击"+ 创建定时任务"弹出表单配置
- 任务执行完成后弹系统通知

---

## 6. 模块5：任务列表（对话历史 + 后台任务）

### 6.1 功能范围
1. **侧边栏入口**：点击「☰ 任务列表」打开任务管理模态框
2. **模态框包含三个标签页**：
   - **我的任务**：显示所有历史对话（原来的会话列表移到这里），按更新时间倒序，每个任务显示：
     - 任务标题
     - 最新消息预览
     - 状态：进行中/已完成/失败
     - 支持切换到该任务、删除、重命名
   - **运行中**：显示所有后台正在运行的任务，包括：
     - 当前对话中AI执行的长时间工具调用
     - 定时任务触发的执行
     - 显示进度条、当前步骤，支持取消操作
   - **执行历史**：所有后台任务的执行记录（对话任务+定时任务），可以查看结果/错误，支持重试失败任务
3. **"+ 新建任务"按钮**：创建新空白对话，回到Hero首页（保持现有行为）
4. **状态同步**：
   - 对话开始流式响应时，对应任务状态更新为"进行中"
   - 响应完成/失败更新对应状态
   - 长时间运行的后台任务通过SSE实时推送进度更新
   - 有任务运行时，侧边栏"任务列表"显示运行数量badge

### 6.2 数据模型
1. 更新现有`conversations`表（对话即任务）：
```sql
-- 新增字段
ALTER TABLE conversations ADD COLUMN status TEXT DEFAULT 'completed'; 
-- 'in_progress', 'completed', 'failed'
ALTER TABLE conversations ADD COLUMN workspace_id TEXT REFERENCES workspaces(id);
```

2. 通用后台任务表：
```sql
CREATE TABLE IF NOT EXISTS background_tasks (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    type TEXT NOT NULL, -- 'conversation_task', 'scheduled_run', 'system_task'
    status TEXT NOT NULL DEFAULT 'pending', -- 'pending', 'running', 'completed', 'failed', 'cancelled'
    progress INTEGER DEFAULT 0, -- 0-100
    current_step TEXT,
    result TEXT,
    error_message TEXT,
    conversation_id TEXT REFERENCES conversations(id) ON DELETE SET NULL,
    scheduled_task_id TEXT REFERENCES scheduled_tasks(id) ON DELETE SET NULL,
    created_at TEXT DEFAULT (datetime('now')),
    started_at TEXT,
    completed_at TEXT
);
```

### 6.3 API接口
| 方法 | 路径 | 描述 |
|------|------|------|
| GET | `/api/chat/conversations` | （现有，兼容）获取对话列表，新增返回status、workspace_id字段 |
| POST | `/api/tasks` | 创建后台任务 |
| GET | `/api/tasks` | 获取后台任务列表（支持status过滤） |
| GET | `/api/tasks/:id` | 获取任务详情（包含步骤、日志） |
| POST | `/api/tasks/:id/cancel` | 取消运行中任务 |
| POST | `/api/tasks/:id/retry` | 重试失败任务 |
| DELETE | `/api/tasks/:id` | 删除任务记录 |
| GET | `/api/tasks/stream` | SSE实时推送任务状态更新 |

---

## 7. 数据库迁移
在现有`_migrate_db`函数中添加新表创建和字段迁移逻辑，保证升级时自动更新数据库结构，无需手动操作。

## 8. 实现顺序建议
分阶段实现，每个阶段可独立测试可用：
1. **第一阶段**：UI重构（按设计图调整Work视图布局） + 工作区功能
2. **第二阶段**：附件上传功能
3. **第三阶段**：技能系统 + Function Calling工具框架 + Agent执行循环
4. **第四阶段**：定时任务调度
5. **第五阶段**：后台任务队列 + 任务列表模态框 + 实时进度更新

---
