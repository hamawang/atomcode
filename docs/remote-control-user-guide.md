# AtomCode Remote Control 用户指南

## 简介

AtomCode Remote Control 允许你从手机、平板或任何浏览器远程控制本地的 AtomCode 会话。

## 快速开始

### 1. 启动服务器

```bash
cargo run -p atomcode-remote
```

服务器将在 `http://localhost:13456` 启动。

### 2. 访问 Web UI

打开浏览器访问 `http://localhost:3000`

### 3. 登录

默认用户名：`admin`
默认密码：`password123`

### 4. 创建会话

点击 "New Session" 按钮创建新的远程会话。

### 5. 开始对话

在会话中输入消息，AtomCode 将实时响应。

## 功能特性

### 跨设备同步

- 在桌面开始对话
- 在手机上继续
- 所有设备实时同步

### 会话管理

- 创建多个会话
- 切换会话
- 删除会话

### 实时通信

- WebSocket 实时消息
- 工具调用状态显示
- 流式响应

## 配置

### 配置文件

创建 `~/.atomcode/remote.toml`：

```toml
[server]
host = "0.0.0.0"  # 监听地址
port = 13456       # 监听端口

[auth]
jwt_secret = "your-secret-key"  # JWT 密钥（请修改）
token_expiry_hours = 24         # Token 过期时间

[sessions]
max_sessions = 32      # 最大会话数
spawn_mode = "same-dir"  # 会话隔离模式

[database]
path = "~/.atomcode/remote.db"  # 数据库路径
```

### 环境变量

```bash
export ATOMCODE_REMOTE_HOST=0.0.0.0
export ATOMCODE_REMOTE_PORT=13456
export ATOMCODE_JWT_SECRET=your-secret-key
```

## 安全建议

### 1. 修改默认密码

首次使用后立即修改默认密码。

### 2. 使用强密钥

生成随机 JWT 密钥：
```bash
openssl rand -base64 32
```

### 3. 限制访问

- 使用防火墙限制访问 IP
- 仅在可信网络中使用
- 考虑使用 HTTPS

### 4. 定期更新

保持 AtomCode 和依赖库更新。

## 故障排除

### 无法连接

1. 检查服务器是否启动
2. 检查端口是否被占用
3. 检查防火墙设置

### 认证失败

1. 检查用户名密码
2. 检查 Token 是否过期
3. 重新登录

### 消息不同步

1. 检查 WebSocket 连接
2. 刷新页面
3. 重新连接会话

## API 使用

### 命令行工具

```bash
# 登录
curl -X POST http://localhost:13456/auth/login \
  -H "Content-Type: application/json" \
  -d '{"username":"admin","password":"password123"}'

# 列出会话
curl http://localhost:13456/sessions \
  -H "Authorization: Bearer <token>"

# 创建会话
curl -X POST http://localhost:13456/sessions \
  -H "Authorization: Bearer <token>" \
  -H "Content-Type: application/json" \
  -d '{"name":"My Session","working_dir":"/tmp"}'
```

### WebSocket

```javascript
const ws = new WebSocket('ws://localhost:13456/ws/connect');

ws.onopen = () => {
  // 认证
  ws.send(JSON.stringify({
    type: 'Auth',
    payload: { token: 'your-jwt-token' }
  }));
};

ws.onmessage = (event) => {
  const message = JSON.parse(event.data);
  console.log('Received:', message);
};
```

## 开发

### 构建

```bash
# 开发构建
cargo build

# 生产构建
cargo build --release
```

### 测试

```bash
# 运行所有测试
cargo test -p atomcode-remote

# 运行特定测试
cargo test -p atomcode-remote auth::tests
```

### 调试

```bash
# 启用详细日志
RUST_LOG=debug cargo run -p atomcode-remote

# 使用配置文件
cargo run -p atomcode-remote -- --config path/to/config.toml
```

## 常见问题

### Q: 支持哪些浏览器？

A: 支持所有现代浏览器（Chrome、Firefox、Safari、Edge）。

### Q: 最大支持多少并发会话？

A: 默认 32 个，可在配置中修改。

### Q: 数据存储在哪里？

A: 默认存储在 `~/.atomcode/remote.db`（SQLite）。

### Q: 如何备份数据？

A: 复制 `~/.atomcode/remote.db` 文件即可。

## 联系支持

- GitHub Issues: [atomcode/issues](https://github.com/anthropics/claude-code/issues)
- 文档: [docs/remote-control-api.md](./remote-control-api.md)
