# AtomCode Remote Control API 文档

## 概述

AtomCode Remote Control 提供 HTTP REST API 和 WebSocket 实时通信接口，用于远程控制本地 AtomCode 会话。

**基础 URL**: `http://localhost:13456`

## 认证

所有 API 请求需要 JWT Token 认证。

### 获取 Token

**POST** `/auth/login`

请求体：
```json
{
  "username": "admin",
  "password": "password123"
}
```

响应：
```json
{
  "success": true,
  "data": {
    "access_token": "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9...",
    "refresh_token": "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9...",
    "expires_in": 86400,
    "user": {
      "id": "user-123",
      "username": "admin",
      "role": "admin"
    }
  }
}
```

### 使用 Token

在请求头中添加：
```
Authorization: Bearer <access_token>
```

## 会话管理

### 列出所有会话

**GET** `/sessions`

响应：
```json
{
  "success": true,
  "data": [
    {
      "id": "session-123",
      "name": "My Project",
      "status": "active",
      "working_dir": "/path/to/project",
      "created_at": "2026-05-03T10:00:00Z"
    }
  ]
}
```

### 创建会话

**POST** `/sessions`

请求体：
```json
{
  "name": "New Session",
  "working_dir": "/path/to/project",
  "spawn_mode": "same-dir"
}
```

### 获取会话详情

**GET** `/sessions/:id`

### 删除会话

**DELETE** `/sessions/:id`

## WebSocket 实时通信

### 连接

```
ws://localhost:13456/ws/connect
```

### 消息格式

客户端消息：
```json
{
  "type": "Auth",
  "payload": {
    "token": "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9..."
  }
}
```

服务器消息：
```json
{
  "type": "AuthSuccess",
  "payload": {
    "user_id": "user-123",
    "permissions": ["read", "write"]
  }
}
```

### 消息类型

#### 客户端 → 服务器

| 类型 | 说明 |
|------|------|
| `Auth` | 认证请求 |
| `Subscribe` | 订阅会话 |
| `Message` | 发送消息 |
| `Ping` | 心跳检测 |

#### 服务器 → 客户端

| 类型 | 说明 |
|------|------|
| `AuthSuccess` | 认证成功 |
| `AuthError` | 认证失败 |
| `SubscribeSuccess` | 订阅成功 |
| `MessageDelta` | 消息增量 |
| `ToolCall` | 工具调用 |
| `ToolResult` | 工具结果 |
| `Status` | 状态更新 |
| `Error` | 错误通知 |
| `Pong` | 心跳响应 |

## 错误处理

所有错误响应格式：
```json
{
  "success": false,
  "error": "Error message"
}
```

HTTP 状态码：
- 200: 成功
- 400: 请求错误
- 401: 未授权
- 404: 资源未找到
- 500: 服务器内部错误

## 示例代码

### JavaScript

```javascript
// 登录
const response = await fetch('/auth/login', {
  method: 'POST',
  headers: { 'Content-Type': 'application/json' },
  body: JSON.stringify({ username: 'admin', password: 'password123' })
});
const { data } = await response.json();
const token = data.access_token;

// 列出会话
const sessions = await fetch('/sessions', {
  headers: { 'Authorization': `Bearer ${token}` }
});

// WebSocket 连接
const ws = new WebSocket(`ws://localhost:13456/ws/connect?token=${token}`);
ws.onmessage = (event) => {
  const message = JSON.parse(event.data);
  console.log('Received:', message);
};
```

### cURL

```bash
# 登录
curl -X POST http://localhost:13456/auth/login \
  -H "Content-Type: application/json" \
  -d '{"username":"admin","password":"password123"}'

# 列出会话
curl http://localhost:13456/sessions \
  -H "Authorization: Bearer <token>"
```

## 配置

配置文件：`~/.atomcode/remote.toml`

```toml
[server]
host = "0.0.0.0"
port = 13456

[auth]
jwt_secret = "your-secret-key"
token_expiry_hours = 24

[sessions]
max_sessions = 32
spawn_mode = "same-dir"
```

## 启动

```bash
# 开发模式
cargo run -p atomcode-remote

# 生产模式
cargo build --release
./target/release/atomcode-remote
```
