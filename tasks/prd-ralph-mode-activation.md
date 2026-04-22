# Ralph 模式激活系统 PRD

## 1. 概述

### 目标
实现 Ralph 模式的"按需激活"机制，确保：
- 普通对话不受 Ralph 影响
- 只有用户显式启用 `/ralph` 时才激活 Ralph 功能
- Ralph 工具和提示只在激活期间可用
- Session 持久化支持跨对话恢复

### 背景
当前 Ralph Loop 存在以下问题：
1. Ralph 工具在 TUI 模式未注册
2. LLM 不强制使用 ralph_update
3. 无法在普通模式和 Ralph 模式之间切换

---

## 2. 架构设计

### 2.1 核心状态

```rust
// agent/mod.rs
pub struct RalphState {
    pub is_active: bool,           // Ralph 模式是否激活
    pub session: Option<RalphSession>,  // 当前 Session
    pub config: Option<SessionConfig>,  // 配置
}
```

### 2.2 模式切换流程

```
用户输入
    │
    ├─ /ralph xxx ──────→ 激活 Ralph 模式
    │                        ├─ 设置 ralph_state.is_active = true
    │                        ├─ 注册 Ralph 工具
    │                        ├─ 注入 Ralph 提示到 System Prompt
    │                        └─ 创建/恢复 Session
    │
    ├─ /ralph end ──────→ 退出 Ralph 模式
    │                        ├─ 设置 ralph_state.is_active = false
    │                        ├─ 注销 Ralph 工具
    │                        └─ 保存 Session 状态
    │
    └─ 普通对话 ─────────→ 普通模式
                               ├─ Ralph 工具不可用
                               └─ 正常 LLM 对话
```

---

## 3. 功能模块

### 3.1 RalphState 管理

**文件**: `crates/atomcode-core/src/agent/mod.rs`

```rust
// 新增结构
pub struct RalphState {
    pub is_active: bool,
    pub session: Option<RalphSession>,
    pub config: Option<SessionConfig>,
}

// Agent 新增字段
pub struct AgentLoop {
    // ... existing fields
    pub ralph_state: RalphState,
}
```

**功能**:
- `activate_ralph()` - 激活 Ralph 模式
- `deactivate_ralph()` - 退出 Ralph 模式
- `is_ralph_active()` - 检查是否激活

### 3.2 工具注册/注销

**方案 B（推荐）**: 始终注册，执行时检查状态

**文件**: `crates/atomcode-core/src/ralph/tools.rs`

```rust
impl RalphTools {
    async fn execute(&self, args: &str, ctx: &ToolContext) -> ToolResult {
        // 检查 Ralph 模式是否激活
        if !ctx.ralph_mode_active {
            return ToolResult {
                output: "Ralph mode not active. Use /ralph to start.".to_string(),
                success: false,
            };
        }
        // 执行正常逻辑
        self.do_execute(args, ctx).await
    }
}
```

**需要修改**:
- `ToolContext` 新增 `ralph_mode_active: bool`
- `AgentLoop` 在激活/退出时更新此字段

### 3.3 System Prompt 注入

**文件**: `crates/atomcode-core/src/agent/mod.rs`

```rust
fn build_system_prompt(&self) -> String {
    let mut prompt = self.base_prompt();

    if self.ralph_state.is_active {
        prompt += "\n\n## Ralph Loop Mode (ACTIVE)\n";
        prompt += "You are in Ralph Loop mode. Key principles:\n";
        prompt += "1. After completing each story, you MUST call ralph_update\n";
        prompt += "2. Current session: {}\n".format(self.ralph_state.session.id);
        prompt += "3. Use ralph_status to check progress\n";
        // ... 更多提示
    }

    prompt
}
```

### 3.4 命令处理

**文件**: `crates/atomcode-tuix/src/event_loop/commands.rs`

```rust
"ralph" => {
    match arg.trim() {
        "" => show_help(),
        "end" | "stop" => {
            ctx.agent.cmd_tx.send(AgentCommand::RalphEnd).ok();
        }
        _ => {
            ctx.agent.cmd_tx.send(AgentCommand::StartRalph {
                task_description: Some(arg.trim().to_string()),
                // ...
            }).ok();
        }
    }
}
```

**AgentCommand 新增**:
```rust
enum AgentCommand {
    // ...
    RalphEnd,  // 退出 Ralph 模式
}
```

### 3.5 强制工具调用验证

**文件**: `crates/atomcode-core/src/agent/mod.rs`

```rust
async fn finish_turn(&mut self) -> TurnResult {
    if self.ralph_state.is_active {
        let tools_used = self.get_tools_used_this_turn();
        if !tools_used.contains("ralph_update") {
            // 检查是否有 story 完成但未记录
            if self.has_completed_work_without_update() {
                self.append_message(
                    "IMPORTANT: You completed a story but did not call ralph_update! \
                     Please call ralph_update to record your progress."
                );
                return TurnResult::NeedsRetry;
            }
        }
    }
}
```

---

## 4. 用户故事

### US-001: Ralph 模式激活
- **作为** 用户
- **我想要** 输入 `/ralph xxx` 来激活 Ralph 模式
- **以便** 开始基于 PRD 的迭代开发

**验收标准**:
- [ ] `/ralph` 命令触发 Ralph 模式激活
- [ ] Ralph 工具变为可用
- [ ] System Prompt 注入 Ralph 相关提示
- [ ] 创建新 Session 或恢复已有 Session

### US-002: Ralph 模式退出
- **作为** 用户
- **我想要** 输入 `/ralph end` 来退出 Ralph 模式
- **以便** 回到普通对话模式

**验收标准**:
- [ ] `/ralph end` 命令触发退出
- [ ] Ralph 工具变为不可用
- [ ] Session 状态保存到磁盘
- [ ] System Prompt 不再包含 Ralph 提示

### US-003: 普通模式不受影响
- **作为** 普通用户
- **我想要** 不使用 Ralph 时完全不受影响
- **以便** 保持原有流畅的对话体验

**验收标准**:
- [ ] 没有 `/ralph` 命令时，Ralph 工具不可用
- [ ] 普通对话不注入任何 Ralph 提示
- [ ] 工具列表不显示 Ralph 相关工具

### US-004: 强制进度跟踪
- **作为** Ralph Loop 维护者
- **我想要** LLM 必须调用 ralph_update 来记录进度
- **以便** 确保 Session 状态正确更新

**验收标准**:
- [ ] LLM 完成 story 后检测是否调用 ralph_update
- [ ] 未调用时自动注入提醒
- [ ] Session 状态正确保存到磁盘

---

## 5. 文件修改清单

| 文件 | 修改内容 |
|------|----------|
| `crates/atomcode-core/src/agent/mod.rs` | 添加 RalphState 结构，修改 AgentLoop |
| `crates/atomcode-core/src/tool/mod.rs` | ToolContext 新增 ralph_mode_active |
| `crates/atomcode-core/src/ralph/tools.rs` | 工具执行时检查激活状态 |
| `crates/atomcode-tuix/src/event_loop/commands.rs` | `/ralph end` 命令处理 |

---

## 6. 测试计划

### 6.1 单元测试
- `RalphState::activate()` / `deactivate()` 测试
- 工具激活状态检查测试
- Session 保存/加载测试

### 6.2 集成测试
- `/ralph` 命令激活流程测试
- `/ralph end` 退出流程测试
- 普通对话不受影响测试
- 强制 ralph_update 验证测试

### 6.3 手动测试
1. 启动 atomcode
2. 输入普通对话，确认无 Ralph 提示
3. 输入 `/ralph test task`
4. 确认 Ralph 模式激活
5. 完成工作后检查 ralph_update 调用
6. 输入 `/ralph end`
7. 确认退出 Ralph 模式
8. 输入普通对话，确认无影响

---

## 7. 风险与缓解

| 风险 | 影响 | 缓解措施 |
|------|------|----------|
| LLM 不遵守提示 | 高 | 强制验证 + 自动注入提醒 |
| Session 保存失败 | 中 | 添加错误处理和日志 |
| 工具状态不一致 | 中 | 统一状态管理 |

---

## 8. 时间估算

- RalphState 结构设计: 0.5h
- 激活/退出逻辑: 1h
- 工具状态检查: 0.5h
- Prompt 注入: 1h
- 强制验证: 1h
- 测试: 2h

**总计**: ~6h

