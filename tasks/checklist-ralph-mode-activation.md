# Ralph 模式激活系统 - Checklist

## 开发检查清单

### Pre-Development
- [x] PRD 文档创建完成
- [x] 任务清单创建完成
- [ ] Code Review 通过
- [ ] 所有测试通过

### Phase 1: RalphState 核心结构
- [ ] T1.1 RalphState 结构体添加
- [ ] T1.2 AgentLoop ralph_state 字段
- [ ] T1.3 activate_ralph() 方法
- [ ] T1.4 deactivate_ralph() 方法
- [ ] T1.5 is_ralph_active() 方法

### Phase 2: 工具状态检查
- [ ] T2.1 ToolContext ralph_mode_active 字段
- [ ] T2.2 工具执行激活状态检查
- [ ] T2.3 友好错误信息

### Phase 3: System Prompt 注入
- [ ] T3.1 build_system_prompt 修改
- [ ] T3.2 条件判断添加
- [ ] T3.3 Session 信息注入

### Phase 4: 命令处理
- [ ] T4.1 AgentCommand::RalphEnd 添加
- [ ] T4.2 /ralph end 命令处理
- [ ] T4.3 handle_ralph_end() 方法

### Phase 5: 强制进度验证
- [ ] T5.1 工具调用跟踪
- [ ] T5.2 finish_turn 验证
- [ ] T5.3 自动提醒注入

### Phase 6: 测试
- [ ] T6.1 单元测试
- [ ] T6.2 激活状态测试
- [ ] T6.3 Session 测试
- [ ] T6.4 集成测试

### Build & Deploy
- [ ] cargo build --release 通过
- [ ] cargo test 通过
- [ ] 代码推送到仓库

---

## Sign-Off

- [ ] 开发者: _________________ 日期: __________
- [ ] Reviewer: _________________ 日期: __________
