# Contributing to AtomCode

感谢你有意为 AtomCode 做出贡献！本文档提供了参与项目开发的指南和流程。

## 目录

- [开发环境搭建](#开发环境搭建)
- [项目结构](#项目结构)
- [代码规范](#代码规范)
- [测试指南](#测试指南)
- [提交 PR 流程](#提交-pr-流程)
- [问题报告](#问题报告)

---

## 开发环境搭建

### 前置要求

- **Rust**: 1.75+ (stable toolchain)
- **Cargo**: 配套版本
- **Git**: 2.30+

### 快速开始

```bash
# 1. 克隆仓库
git clone https://github.com/<your-username>/atomcode.git
cd atomcode/libs/code/atomcode

# 2. 安装依赖
cargo build

# 3. 运行测试
cargo test --workspace --lib

# 4. 代码格式检查
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
```

### CI/CD 本地模拟

项目使用 GitHub Actions 进行 CI，你可以在本地模拟：

```bash
# 编译检查
cargo check --workspace --all-targets

# Clippy 静态分析
cargo clippy --all-targets --all-features -- -D warnings

# 格式检查
cargo fmt --all -- --check

# 文档生成检查
cargo doc --workspace --no-deps
```

---

## 项目结构

```
libs/code/atomcode/
├── crates/
│   ├── atomcode-core/     # 核心引擎 — 工具、上下文、语义分析、LLM 通信
│   ├── atomcode-tuix/     # 扩展终端 UI — 渲染、事件循环、模态对话框
│   ├── atomcode-tui/      # 终端 UI — 渲染、输入、主题、session 管理
│   ├── atomcode-daemon/   # 后台服务 — HTTP API 服务
│   └── atomcode-cli/      # CLI 入口 — 参数解析、OAuth 登录
├── .github/workflows/     # CI/CD 工作流配置
└── docs/                  # 项目文档
    ├── architecture.md    # 架构说明
    └── security/          # 安全相关文档
```

### 核心模块

- **agent/** — Agent 循环、任务分类、工具分发
- **tool/** — 文件操作、Shell 执行、搜索、网络等工具
- **ctx/** — 上下文管理和消息构建
- **provider/** — LLM 提供商抽象（OpenAI、Claude、Ollama）
- **semantic/** — 语义分析和代码图
- **turn/** — Turn 执行和数据日志

---

## 代码规范

### 命名约定

- **模块**: snake_case (`loop_impl.rs`)
- **类型**: PascalCase (`AgentLoop`, `ToolContext`)
- **函数**: snake_case (`handle_send_message`)
- **常量**: UPPER_SNAKE_CASE (`MAX_TOOL_RESPONSE_LENGTH`)
- **特征**: PascalCase + 动词前缀 (`Tool`, `ShellExecutor`)

### 导入规范

```rust
// 1. std 标准库
use std::path::PathBuf;
use std::sync::Arc;

// 2. 外部 crate
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

// 3. 内部模块
use crate::agent::types::*;
use crate::config::Config;
```

**禁止**: 不使用通配符导入 (`use crate::module::*`)，除非在 `types.rs` 中导出公共 API。

### 文档注释

所有公开 API 必须有文档注释：

```rust
/// Executes the given command with the specified timeout.
///
/// # Arguments
///
/// * `command` - The shell command to execute
/// * `timeout_ms` - Timeout in milliseconds
///
/// # Returns
///
/// A `Result` containing the command output or an error.
pub async fn execute_command(command: &str, timeout_ms: u64) -> Result<Output> {
    // ...
}
```

---

## 测试指南

### 运行测试

```bash
# 所有测试
cargo test --workspace

# 仅单元测试
cargo test --workspace --lib

# 仅集成测试
cargo test --workspace --test '*'

# 特定 crate 测试
cargo test -p atomcode-core
```

### 编写测试

**单元测试** — 放在源文件底部的 `#[cfg(test)]` 模块中：

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_basic_functionality() {
        assert_eq!(1 + 1, 2);
    }
}
```

**集成测试** — 放在 `tests/` 目录下：

```rust
// tests/my_feature_test.rs
#[test]
fn test_integration_scenario() {
    // 端到端测试逻辑
}
```

### 测试命名

- 使用描述性名称: `read_file_returns_content_for_existing_file`
- 避免: `test1`, `basic_test`

---

## 提交 PR 流程

### 1. Fork 仓库

在 GitHub 上 fork 项目到你的账号。

### 2. 创建分支

```bash
git checkout main
git pull origin main
git checkout -b feature/my-feature
```

分支命名:
- `feature/xxx` — 新功能
- `fix/xxx` — Bug 修复
- `docs/xxx` — 文档更新
- `refactor/xxx` — 代码重构

### 3. 开发和测试

```bash
# 确保代码通过所有检查
cargo fmt --all
cargo clippy --all-targets --all-features -- -D warnings
cargo test --workspace --lib
```

### 4. 提交规范

提交信息格式:

```
<type>(<scope>): <description>

[optional body]
```

类型:
- `feat` — 新功能
- `fix` — Bug 修复
- `docs` — 文档
- `style` — 代码格式
- `refactor` — 重构
- `test` — 测试
- `chore` — 构建/工具

示例:
```
feat(agent): add task classification module

Extract task classification logic from loop_impl.rs
into a dedicated module for better maintainability.
```

### 5. 提交 PR

- 确保 PR 描述清晰
- 关联相关 Issue
- 确保 CI 全部通过

---

## 问题报告

### Bug 报告

请提供以下信息：

1. **环境**: 操作系统、Rust 版本
2. **复现步骤**: 如何触发问题
3. **预期行为**: 期望发生什么
4. **实际行为**: 实际发生什么
5. **日志**: 相关错误日志

### 功能请求

请描述：

1. **问题**: 你想解决什么问题
2. **方案**: 你建议的实现方式
3. **替代方案**: 其他可能的方案

---

## 架构决策

### 模块拆分原则

- 单文件不超过 500 行（推荐 < 400 行）
- 按职责拆分，而非按技术层次
- 每个模块应有明确的公共 API

### 跨平台支持

- 使用 `#[cfg(unix)]` 和 `#[cfg(windows)]` 隔离平台特定代码
- 优先使用跨平台的 crate（如 `ignore` 替代 `find`）
- 路径处理使用 `path_utils` 模块

### 安全要求

- 敏感信息必须通过环境变量或 secrets 管理
- 禁止在代码中硬编码 IP、域名、密钥
- 工具执行前需进行权限审批

---

## 资源

- [架构文档](./docs/architecture.md)
- [权限模型](./docs/security/permission-model.md)
- [性能监控方案](./docs/PERFORMANCE_MONITORING.md)

---

感谢你的贡献！🎉
