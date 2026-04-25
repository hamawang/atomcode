# AtomCode 网页界面

一个基于Web的AtomCode界面，允许您在浏览器中查看对话历史并继续聊天。

## 功能特性

- **会话管理**：查看、搜索和创建新会话
- **实时聊天**：从AtomCode守护进程流式传输响应
- **Markdown支持**：Markdown渲染与语法高亮
- **工具调用展示**：显示AI工具调用和结果
- **守护进程状态监控**：实时显示AtomCode守护进程状态
- **美观界面**：现代化、响应式的深色主题界面

## 技术栈

- **前端**：React 18 + TypeScript
- **样式**：Tailwind CSS
- **API通信**：Axios + SSE（服务器发送事件）
- **Markdown**：React Markdown
- **代码高亮**：React Syntax Highlighter
- **构建工具**：Vite

## 前置条件

在运行网页界面之前，您需要：

1. **AtomCode守护进程**：AtomCode守护进程必须正在运行
2. **Node.js**：版本18或更高
3. **npm**：或yarn**：包管理器

## 安装

1. **克隆仓库并导航到网页目录**：

```bash
cd atomcode-web
```

2. **安装依赖**：

```bash
npm install
```

## 运行应用

### 开发模式

1. **启动AtomCode守护进程**：

首先，确保AtomCode守护进程正在运行：

```bash
# 从AtomCode仓库根目录
cargo run -p atomcode-daemon
```

2. **启动网页开发服务器**：

```bash
npm run dev
```

3. **打开浏览器**并访问 `http://localhost:5173`

### 生产模式

1. **构建应用**：

```bash
npm run build
```

2. **预览生产构建**：

```bash
npm run preview
```

## 配置

网页界面默认连接到 `http://localhost:13456` 的AtomCode守护进程。如果您需要修改，可以在 `src/services/api.ts` 中修改 `API_BASE_URL`。

## 项目结构

```
atomcode-web/
├── src/
│   ├── components/
│   │   ├── ChatInterface.tsx    # 主聊天界面
│   │   └── SessionList.tsx      # 会话列表面板
│   ├── services/
│   │   └── api.ts            # API服务层
│   ├── types/
│   │   └── api.ts            # TypeScript类型定义
│   ├── App.tsx              # 主应用组件
│   ├── main.tsx            # 应用入口
│   └── index.css            # 全局样式
├── public/                    # 静态资源
├── index.html                # HTML模板
├── package.json              # 依赖和脚本
├── tailwind.config.js        # Tailwind CSS配置
├── postcss.config.js       # PostCSS配置
└── vite.config.ts         # Vite配置
```

## 使用说明

1. **选择会话**：从侧边栏选择一个会话或创建新会话
2. **开始聊天**：在输入框中输入消息并按Enter键
3. **查看历史**：滚动浏览对话历史
4. **监控守护进程**：检查右上角的守护进程状态指示器

## 开发

### 代码检查

```bash
npm run lint
```

### 类型检查

```bash
npx tsc
```

## 许可证

MIT许可证。详见主AtomCode LICENSE文件。

## 贡献

欢迎贡献！请随时提交Pull Request。