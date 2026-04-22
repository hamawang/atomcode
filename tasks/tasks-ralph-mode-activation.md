# Ralph 模式激活系统 - 开发任务

## 任务清单

### Phase 1: RalphState 核心结构

- [ ] **T1.1** 在 `agent/mod.rs` 中添加 `RalphState` 结构
- [ ] **T1.2** 在 `AgentLoop` 中添加 `ralph_state` 字段
- [ ] **T1.3** 实现 `activate_ralph()` 方法
- [ ] **T1.4** 实现 `deactivate_ralph()` 方法
- [ ] **T1.5** 实现 `is_ralph_active()` 方法

### Phase 2: 工具状态检查

- [ ] **T2.1** 在 `tool/mod.rs` 的 `ToolContext` 中添加 `ralph_mode_active` 字段
- [ ] **T2.2** 修改 `ralph/tools.rs` 中的工具执行，添加激活状态检查
- [ ] **T2.3** 未激活时返回友好错误信息

### Phase 3: System Prompt 注入

- [ ] **T3.1** 修改 `build_system_prompt()` 添加 Ralph 提示
- [ ] **T3.2** 添加条件判断 `ralph_state.is_active`
- [ ] **T3.3** 注入 Session ID 和当前进度信息

### Phase 4: 命令处理

- [ ] **T4.1** 在 `AgentCommand` 枚举中添加 `RalphEnd` 命令
- [ ] **T4.2** 修改 `/ralph` 命令处理，支持 `end` 子命令
- [ ] **T4.3** 实现 `handle_ralph_end()` 方法

### Phase 5: 强制进度验证

- [ ] **T5.1** 添加工具调用跟踪
- [ ] **T5.2** 实现 `finish_turn()` 中的 ralph_update 验证
- [ ] **T5.3** 未调用时自动注入提醒

### Phase 6: 测试

- [ ] **T6.1** RalphState 单元测试
- [ ] **T6.2** 工具激活状态测试
- [ ] **T6.3** Session 保存/加载测试
- [ ] **T6.4** 集成测试

---

## 依赖关系

```
T1.1 ──┬── T1.2 ──┬── T2.1 ──┬── T3.1
       │          │          │
       │          └──────────┴── T5.1
       │
       └── T1.3 ──┬── T1.4 ──┬── T4.3
                  │          │
                  └──────────┴── T4.2 ── T6.4
```

---

## 完成标准

- 所有 Checkbox 勾选
- `cargo build --release` 通过
- 单元测试通过
- 手动测试通过
