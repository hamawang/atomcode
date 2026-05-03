## 概述

新增 Remote Control 远程控制功能，严格对标 Claude Code Remote Control，支持从手机、平板或浏览器远程控制本地 AtomCode 会话。

**核心能力：**
- HTTP REST API — 会话管理、用户认证、模型查询
- WebSocket 实时通信 — 消息推送、工具调用状态、心跳检测
- JWT 认证 — 双令牌机制（Access Token + Refresh Token）
- 用户隔离 — 会话按 user_id 过滤，跨用户不可见
- Web UI — React + Vite 浏览器端界面

**架构：**

```
终端/Web/手机 → HTTP + WebSocket → atomcode-remote → atomcode-core
```

**使用示例：**

```bash
# 1. 启动远程控制服务
cargo run -p atomcode-remote

# 2. 启动 Web UI（可选）
cd web && npm install && npm run dev

# 3. 登录
curl -X POST http://localhost:13456/auth/login \
  -H "Content-Type: application/json" \
  -d '{"username":"admin","password":"password123"}'

# 4. 创建会话
curl -X POST http://localhost:13456/sessions \
  -H "Authorization: Bearer <token>" \
  -H "Content-Type: application/json" \
  -d '{"name":"My Session","working_dir":"/tmp"}'

# 5. WebSocket 连接
ws://localhost:13456/ws/connect
```

## 关联 Issue

对标 Claude Code Remote Control 功能

## 变更类型
- [ ] 🐛 Bug 修复
- [x] ✨ 新功能
- [ ] 🔄 重构（无行为变化）
- [ ] 📝 文档更新
- [ ] 🧪 评测 / 测试用例
- [ ] 🔧 工具链 / CI 修改
- [ ] 🗑️ 代码清理

## 变更文件

| 文件 | 变更 | 说明 |
|---|---|---|
| `crates/atomcode-remote/Cargo.toml` | 新增 | crate 依赖配置（axum, jwt, bcrypt, rusqlite） |
| `crates/atomcode-remote/src/main.rs` | 新增 | 服务器入口，路由配置，认证中间件挂载 |
| `crates/atomcode-remote/src/lib.rs` | 新增 | 模块声明 |
| `crates/atomcode-remote/src/config.rs` | 新增 | 配置管理（server, auth, sessions, security, database） |
| `crates/atomcode-remote/src/error.rs` | 新增 | 错误类型定义，生产环境脱敏 |
| `crates/atomcode-remote/src/auth/mod.rs` | 新增 | 认证模块入口 |
| `crates/atomcode-remote/src/auth/jwt.rs` | 新增 | JWT token 生成/验证，双令牌机制 |
| `crates/atomcode-remote/src/auth/password.rs` | 新增 | bcrypt 密码哈希/验证 |
| `crates/atomcode-remote/src/auth/middleware.rs` | 新增 | 认证中间件，从 Authorization header 提取 user_id |
| `crates/atomcode-remote/src/db/mod.rs` | 新增 | SQLite 连接池，自动迁移 |
| `crates/atomcode-remote/src/db/models.rs` | 新增 | 数据模型（User, Session, Device, Message） |
| `crates/atomcode-remote/src/db/schema.rs` | 新增 | Schema 声明 |
| `crates/atomcode-remote/src/api/mod.rs` | 新增 | API 模块入口 |
| `crates/atomcode-remote/src/api/auth.rs` | 新增 | 登录端点，JWT secret 验证 |
| `crates/atomcode-remote/src/api/sessions.rs` | 新增 | 会话 CRUD，按 user_id 隔离 |
| `crates/atomcode-remote/src/api/messages.rs` | 新增 | 消息端点（占位） |
| `crates/atomcode-remote/src/api/system.rs` | 新增 | 系统端点（占位） |
| `crates/atomcode-remote/src/ws/mod.rs` | 新增 | WebSocket 模块入口 |
| `crates/atomcode-remote/src/ws/handler.rs` | 新增 | WebSocket 连接处理，认证+订阅+消息 |
| `crates/atomcode-remote/src/ws/protocol.rs` | 新增 | WebSocket 消息协议定义 |
| `crates/atomcode-remote/src/ws/broadcast.rs` | 新增 | 消息广播管理器 |
| `crates/atomcode-remote/src/session/mod.rs` | 新增 | 会话模块入口 |
| `crates/atomcode-remote/src/session/manager.rs` | 新增 | 会话管理器（占位） |
| `crates/atomcode-remote/src/session/state.rs` | 新增 | 会话状态（占位） |
| `crates/atomcode-remote/migrations/001_initial.sql` | 新增 | 数据库初始化（users, sessions, devices, messages, audit_logs） |
| `crates/atomcode-remote/tests/common/mod.rs` | 新增 | 测试辅助函数 |
| `crates/atomcode-remote/tests/e2e_test.rs` | 新增 | 14 个端到端测试 |
| `crates/atomcode-remote/tests/integration/` | 新增 | 集成测试（auth, sessions, ws） |
| `web/package.json` | 新增 | Web UI 依赖 |
| `web/vite.config.ts` | 新增 | Vite 配置，代理 API |
| `web/src/App.tsx` | 新增 | 主应用组件 |
| `web/src/api/` | 新增 | API 客户端 |
| `web/src/stores/` | 新增 | Zustand 状态管理 |
| `web/src/hooks/` | 新增 | 自定义 Hooks |
| `web/src/components/` | 新增 | React 组件（SessionList, ChatArea, MessageInput） |
| `docs/remote-control-api.md` | 新增 | API 文档 |
| `docs/remote-control-user-guide.md` | 新增 | 用户指南 |
| `Cargo.toml` | 修改 | workspace members 添加 atomcode-remote |

## 测试计划

- [x] `cargo build` 成功
- [x] `cargo test -p atomcode-remote` 通过（9 个单元测试）
- [x] `cargo test -p atomcode-remote --test e2e_test` 通过（14 个 E2E 测试）
- [x] `cargo clippy` 无新增警告

**手动验证步骤：**
```bash
# 1. 启动服务
cargo run -p atomcode-remote

# 2. 健康检查
curl http://localhost:13456/health
# → {"status":"ok"}

# 3. 登录
curl -X POST http://localhost:13456/auth/login \
  -H "Content-Type: application/json" \
  -d '{"username":"admin","password":"password123"}'
# → {"success":true,"data":{"access_token":"...","refresh_token":"..."}}

# 4. 列出会话（需要 token）
curl http://localhost:13456/sessions \
  -H "Authorization: Bearer <token>"
# → {"success":true,"data":[...]}

# 5. 创建会话
curl -X POST http://localhost:13456/sessions \
  -H "Authorization: Bearer <token>" \
  -H "Content-Type: application/json" \
  -d '{"name":"Test","working_dir":"/tmp"}'
# → {"success":true,"data":{"id":"...","name":"Test"}}

# 6. WebSocket 连接（使用 websocat 或浏览器）
websocat ws://localhost:13456/ws/connect
# 发送: {"type":"Auth","payload":{"token":"<jwt-token>"}}
# 收到: {"type":"AuthSuccess","payload":{"user_id":"...","permissions":["read","write"]}}

# 7. 启动 Web UI
cd web && npm install && npm run dev
# 访问 http://localhost:3000
```

## 已验证的 Provider
- [x] OpenAI（MiMo, DeepSeek, Qwen）
- [ ] Claude (Anthropic)
- [ ] 硅基流动
- [ ] OpenRouter
- [ ] Ollama

## 安全审计

| 问题 | 严重程度 | 状态 |
|------|---------|------|
| 硬编码 JWT Secret | P0 | ✅ 已修复 — 从配置加载，启动时验证 |
| 认证中间件缺失 | P0 | ✅ 已修复 — 会话路由挂载 auth_middleware |
| WebSocket 认证未实现 | P0 | ✅ 已修复 — 连接时验证 JWT token |
| create_session 硬编码 user_id | P0 | ✅ 已修复 — 从 JWT claims 提取 |
| list_sessions 未过滤用户 | P0 | ✅ 已修复 — WHERE user_id = ?1 |
| CORS 完全开放 | P1 | ✅ 已修复 — 限制允许的源 |
| Token 过期时间不一致 | P1 | ✅ 已修复 — 统一使用配置值 |
| 错误信息泄露内部细节 | P2 | ✅ 已修复 — 生产环境返回通用错误 |

## 检查清单
- [x] 代码符合 Rust 格式化规范（`cargo fmt`）
- [x] 改动有对应的或新增的测试覆盖（23 个测试）
- [x] 必要时已更新文档（API 文档 + 用户指南）
- [x] PR 标题遵循 [Conventional Commits](https://www.conventionalcommits.org/) 规范
- [x] 破坏性变更已在描述中明确说明：**无破坏性变更**。纯新增功能
