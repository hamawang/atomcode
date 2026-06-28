# 文件系统 MCP 服务器配置指南

本文说明如何在 AtomCode 中配置官方文件系统 MCP 服务器（@modelcontextprotocol/server-filesystem），并让模型通过 MCP 工具访问本地文件系统。

---

## 1. 前置条件

- 已构建或安装 `atomcode`。
- 已安装 Node.js 和 npm（用于安装 MCP 服务器）。
- 有要访问的本地目录权限。

## 2. 安装 MCP 服务器

官方文件系统 MCP 服务器通过 npm 安装：

```bash
npx -y @modelcontextprotocol/server-filesystem
```

安装完成后，可执行文件位于 `~/.npm-global/bin/server-filesystem` 或项目本地的 `node_modules/.bin/server-filesystem`。

## 3. 配置 `.mcp.json`

项目根或用户目录 `~/.atomcode/mcp.json` 中添加：

```json
{
  "mcpServers": {
    "filesystem": {
      "command": "npx",
      "args": [
        "-y",
        "@modelcontextprotocol/server-filesystem",
        "/path/to/your/directory"
      ],
      "timeout_ms": 10000
    }
  }
}
```

说明：

- `args` 的最后一个参数是**要监控的根目录**。建议指定具体目录而非 `/`，避免模型误操作敏感路径。
- 可配置多个根目录（见下方多目录方案）。
- `timeout_ms` 默认 30s，文件系统操作较慢，建议至少 10s。

## 4. 多目录配置

如需访问多个目录，有两种方案：

**方案一：启动多个 server 实例**

```json
{
  "mcpServers": {
    "filesystem-home": {
      "command": "npx",
      "args": ["-y", "@modelcontextprotocol/server-filesystem", "/home/xcm"],
      "timeout_ms": 10000
    },
    "filesystem-project": {
      "command": "npx",
      "args": ["-y", "@modelcontextprotocol/server-filesystem", "/tmp/atomcode-analysis"],
      "timeout_ms": 10000
    }
  }
}
```

两个 server 分别注册为 `mcp__filesystem-home__...` 和 `mcp__filesystem-project__...`，独立审批。

**方案二：使用单个 server 配置多个根（如服务器版本支持）**

查看 server 文档，部分版本支持 `--allow-dirs` 参数：

```json
{
  "command": "npx",
  "args": [
    "-y",
    "@modelcontextprotocol/server-filesystem",
    "--allow-dirs",
    "/home/xcm,/tmp/atomcode-analysis"
  ]
}
```

## 5. 在 AtomCode TUI 中验证

启动 AtomCode：

```bash
atomcode
```

在 TUI 中执行：

```text
/mcp reload
/mcp
/mcp tools filesystem
```

预期结果：

- `/mcp reload` 显示 filesystem server 正在连接，随后连接成功。
- `/mcp` 能看到 `filesystem` 状态为 connected。
- `/mcp tools filesystem` 能列出 `mcp__filesystem__...` 工具，如 `read_file`、`list_directory`、`search` 等。

## 6. 调用文件系统 MCP

模型可调用 MCP 工具进行文件操作，例如：

```text
用文件系统 MCP 列出 /tmp/atomcode-analysis 目录下的文件结构。
```

或：

```text
用文件系统 MCP 查找 /tmp/atomcode-analysis 中所有包含 "mcp" 字样的 .md 文件。
```

当模型调用 MCP 工具时，AtomCode 会展示工具审批。确认参数无误后批准执行。

## 7. 安全注意事项

- **文件系统 MCP 具有写文件能力**，对 `write_file`、`create_file` 等写操作工具保持审批。
- 建议指定具体的根目录，避免使用 `/` 作为根，防止模型误访问系统敏感路径。
- 不要将包含密钥、凭证的目录配置为 MCP 根目录。
- MCP 工具默认每次调用需走 `RequireApproval` 审批，不可被 session grant 绕过。

## 8. 常见问题

### MCP server not found in config

说明还没有写入 `filesystem` 这个 MCP server 配置。请检查 `.mcp.json` 或 `~/.atomcode/mcp.json` 是否正确添加 `filesystem` 键。

### Command not found: npx

确保 npm 已安装并在 PATH 中。找到 npx 绝对路径后配置：

```json
{
  "command": "/usr/bin/npx",
  "args": ["-y", "@modelcontextprotocol/server-filesystem", "/path/to/dir"]
}
```

### server 启动后自动退出

部分 MCP server 需要前台运行。确保 command 能保持进程不退出：

```json
{
  "command": "npx",
  "args": [
    "@modelcontextprotocol/server-filesystem",
    "/path/to/dir"
  ],
  "env": {
    "DEBUG": "mcp:*"
  }
}
```

如无 `--no-watch` 选项，server 会在文件变化时自动重启，属正常行为。