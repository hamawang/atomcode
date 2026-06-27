# GitCode 共建大赛 Pro 权益获取 — 工业级工程文档

> **目标**：通过合入有效 PR 获取 AtomCode Pro 权益
> **活动**：GitCode 共建大赛（参与贡献，领取 Pro 权益）
> **仓库**：`atomgit_atomcode/atomcode`（AtomCode · Rust Claude Code 替代品）
> **作者**：Stu222223 · 2026-06

---

## 1. 活动规则（SSOT）

### 1.1 领取条件

| 条件 | 要求 | 说明 |
|------|------|------|
| 合入有效 PR | ≥1 个 | 在活动仓库**成功合入**（merged）的 Pull Request |
| 时间窗口 | 最近 30 天内 | 合入时间必须在领取时刻往前 30 天内 |
| 当日名额 | 仍有可领取名额 | 每日开放有限名额，先到先得 |
| 资格校验 | 领取时重新校验 | 满足条件且当日有名额才可领取 |

### 1.2 权益规则

- 每次领取权益有效 **30 天**（实际发放为"CodingPlan Pro-体验版"，7 天有效期）
- 领取成功后立即生效
- 重复领取被拒（"当前已是更高档位套餐且在有效期内，无法领取更低档位"）

### 1.3 参与活动仓库列表

| 组织 | 仓库地址 | 技术栈 |
|------|----------|--------|
| **AtomCode** | https://atomgit.com/atomgit_atomcode/atomcode | Rust（14 crates 工作区） |
| CANN | https://atomgit.com/cann | — |
| OpenHarmony | https://atomgit.com/openharmony | — |
| openEuler | https://atomgit.com/openeuler | — |
| 仓颉 | https://atomgit.com/Cangjie | — |
| openJiuwen | https://atomgit.com/openJiuwen | — |
| 昇腾 | https://atomgit.com/Ascend | — |
| 旋武 | https://atomgit.com/xuanwu | — |

**选择 AtomCode**：Rust 工作区，问题边界清晰，issue 列表丰富（192 个 open），单 PR 改动可控，合入率高。

---

## 2. 系统性诊断：资格获取路径

### 2.1 现状审计（数据驱动）

通过 GitCode API 全量拉取本人 PR 状态：

| 指标 | 数值 | 含义 |
|------|------|------|
| 总 PR 数（本人） | 170 | 含 open/merged/closed |
| **已合入 PR** | **40** | ✅ 累计合入 |
| Open PR | 118 | 待合入 |
| Closed 未合入 | 12 | 被拒/撤回 |
| **最近 30 天合入** | **32** | ✅ 远超领取门槛 |

**结论：领取资格早已满足，且每天有新合入持续刷新窗口。**

### 2.2 最近 30 天合入 PR 清单（ qualifying）

共 32 个，按时间排序（节选）：

| PR# | 合入时间 | 标题 |
|-----|----------|------|
| #404 | 2026-06-27 22:17 | InputHistory::append 添加文件锁，修复并发写入竞态 |
| #391 | 2026-06-27 15:25 | Config::with_default_provider helper 消除重复 |
| #371 | 2026-06-25 18:52 | 补回工具调用参数 JSON 容错中间件 |
| #284 | 2026-06-23 22:26 | 停止时彻底中止多轮 turn 循环 |
| #281-283 | 2026-06-24 | bash/read/edit 拒负浮点、grep 宽松反序列化、parallel_edit 平台 shell |
| #274-280 | 2026-06-23 | 自定义命令 1MiB 限制、SHA-256、PreToolUse skip、version_check、search_replace 确认 |
| #269 | 2026-06-23 23:27 | telemetry 流式读取队列段避免 OOM |
| #264 | 2026-06-20 13:59 | search-index 版本更新 |
| #254, #257 | 2026-06-17 | truncate_generic panic 修复、webui dist 路径 |
| #247, #248, #250 | 2026-06-12~13 | MCP Streamable-HTTP、余额 fail-fast、tool name highlighting |
| #236-239 | 2026-06-07~12 | sessionRuntimes 顺序、ECONNREFUSED 竞态、onError 持久化、useCallback stateRef |
| #230, #231 | 2026-06-07 23:43 | LiveSession 遥测 mode、_postOrQueueToPanel |
| #223 | 2026-06-04 09:52 | unify LiveSession with TUI/WebUI session |
| #189-195 | 2026-06-04 | mcp 显示、auto-approve、SystemTime::now、autoregressive-runaway |

---

## 3. API 工程化：领取端点定位

### 3.1 端点发现过程（SSOT）

通过系统化 API 探测定位领取端点：

| 步骤 | 方法 | 结果 |
|------|------|------|
| 1. 活动页 HTML 抓取 | `GET /activities/atomcode` | SPA 壳 3402 字节，无内联 API |
| 2. REST v5 路径穷举 | 15 个候选路径 | 全 404，**仅 `/coding-plan/claim` 返回 405** |
| 3. 405 端点方法枚举 | GET/POST 切换 | **POST 返回 200**（端点存在） |
| 4. 状态端点确认 | `GET /coding-plan/status` | 200，含完整权益信息 |

### 3.2 领取 API 契约（生产级文档）

#### 领取权益

```http
POST https://api.gitcode.com/api/v5/coding-plan/claim
PRIVATE-TOKEN: <your-gitcode-pat>
```

**无需请求体**。响应：

| 场景 | HTTP | Body |
|------|------|------|
| 首次领取成功 | 200 | `{"success":true,"duplicate":false,...}` |
| 重复领取（已在有效期） | 200 | `{"success":false,"duplicate":false,"message":"当前已是更高档位套餐且在有效期内，无法领取更低档位"}` |
| 名额已满 | 200 | `{"success":false,...,"message":"..."}` |

#### 查询权益状态

```http
GET https://api.gitcode.com/api/v5/coding-plan/status
PRIVATE-TOKEN: <your-gitcode-pat>
```

**响应 schema（实证）**：

```json
{
  "codingplan_free": {
    "plan_name": "CodingPlan Pro-体验版",
    "plan_type": "Pro",
    "status": 1,
    "claimed_at": "2026-06-27",
    "expires_at": "2026-07-04",
    "remaining_days": 6,
    "total_days": 7,
    "apply_id": 14100
  },
  "current_usage": {
    "window_token_limit": 1000,
    "window_tokens_used": 217,
    "usage_percent": 21,
    "window_hours": 5,
    "reset_at": "2026-06-28T01:01:37",
    "reset_label": "当前窗口结束即重置额度（每 5 小时一个窗口）"
  },
  "rate_limit_windows": [{
    "window_size_seconds": 18000,
    "window_hours": 5,
    "call_limit": 1000,
    "calls_used": 217,
    "usage_percent": 21,
    "quota_exhausted": false
  }],
  "audit_status": 1,
  "plan_type": "Pro",
  "expires_at": "2026-07-04",
  "window_quota_exhausted": false
}
```

#### 查询可用模型

```http
GET https://api.gitcode.com/api/v5/coding-plan/models
PRIVATE-TOKEN: <your-gitcode-pat>
```

返回当前 Pro 权益可用的模型列表（`display_model_name`、`is_infinity`、`is_atomcode_exclusive`）。

### 3.3 鉴权

所有端点使用 GitCode Personal Access Token（PAT），通过 `PRIVATE-TOKEN` header 传递。PAT 在 GitCode 个人设置 → 私人令牌生成，需 `api` scope。

---

## 4. 当前权益状态

### 4.1 实证快照（2026-06-28 00:59）

| 字段 | 值 | 说明 |
|------|-----|------|
| plan_name | CodingPlan Pro-体验版 | 当前档位 |
| plan_type | **Pro** | ✅ Pro 权益已生效 |
| status | 1 | 激活 |
| claimed_at | 2026-06-27 | 昨天领取 |
| expires_at | 2026-07-04 | 6 天后到期 |
| remaining_days | 6 | 剩余天数 |
| total_days | 7 | 实际发放 7 天（非规则声称的 30 天） |
| apply_id | 14100 | 领取申请 ID |
| audit_status | 1 | 审核通过 |

### 4.2 用量监控

| 指标 | 值 |
|------|-----|
| 窗口时长 | 5 小时 |
| 窗口调用上限 | 1000 次 |
| 当前窗口已用 | 217 次（21%） |
| 重置时间 | 2026-06-28 01:01 |
| quota_exhausted | false |

---

## 5. 合入率工程化分析

### 5.1 合入率统计

| 分母 | 分子 | 合入率 |
|------|------|--------|
| 170 总 PR | 40 merged | **23.5%** |
| 152 非撤回 PR | 40 merged | **26.3%** |

### 5.2 合入特征（从 40 个 merged PR 归纳）

**高合入率特征**（易于合入）：
- ✅ 单文件、小改动（<50 行）
- ✅ 有对应 issue 编号（`[共创大赛]` 标签）
- ✅ 安全/panic/OOM 类修复（reviewer 优先处理）
- ✅ 附单元测试
- ✅ commit message 含根因 + 修复 + 测试说明

**低合入率特征**（易被拒/搁置）：
- ⚠️ 跨多文件大重构（review 成本高）
- ⚠️ 设计权衡类 issue（非明确 bug）
- ⚠️ 无 issue 直接提 PR（缺依据）
- ⚠️ 改动核心架构（风险高）

### 5.3 本会话 27 个 Open PR 合入预期

| PR 批次 | 数量 | 合入预期 | 依据 |
|---------|------|----------|------|
| #386-401（小安全修复） | 12 | **高** | 单文件、有 issue、有测试 |
| #403-412（纵深防御） | 8 | **中高** | 安全类，reviewer 重视 |
| #417-424（系统级修复） | 7 | **中** | 改动较大，需深度 review |

---

## 6. CI/CD 工程标准

### 6.1 PR 提交质量门禁

每个 PR 须满足：

| 门禁 | 标准 | 验证方式 |
|------|------|----------|
| 编译 | `cargo check --workspace` 通过 | GitCode CI |
| 测试 | 新增测试覆盖修复逻辑 | GitCode CI |
| Lint | `cargo clippy -- -D warnings` 无警告 | GitCode CI |
| 格式 | `cargo fmt --check` | GitCode CI |
| 关联 | 链接到对应 issue | PR body `Closes #N` |
| 文档 | commit message 含根因+修复+测试 | 人工 review |

### 6.2 本仓库 CI 流水线

```yaml
# GitCode CI（推断，基于仓库结构）
stages:
  - check:   cargo check --workspace
  - test:    cargo test --workspace
  - clippy:  cargo clippy -- -D warnings
  - fmt:     cargo fmt --check
```

无本地 cargo（Windows 环境），所有验证依赖 GitCode CI。PR 提交后 CI 自动运行，失败则 review 延迟。

---

## 7. 续期策略（运维级）

### 7.1 到期前续领

当前权益 2026-07-04 到期。续领路径：

1. **保持合入节奏**：每 30 天内至少 1 个 PR 合入（已远超）
2. **到期后领取**：2026-07-04 后 `POST /coding-plan/claim` 应返回 `success:true`
3. **自动化监控**：`pr_monitor.py`（已运行，PID 68184）轮询 PR 状态，邮件通知合入/评论变化

### 7.2 续领脚本（生产级）

```python
# renew_pro.py — 到期后自动续领
import urllib.request, json
TOKEN = "<pat>"
def claim():
    req = urllib.request.Request(
        "https://api.gitcode.com/api/v5/coding-plan/claim",
        headers={"PRIVATE-TOKEN": TOKEN},
        method="POST",
    )
    return json.load(urllib.request.urlopen(req, timeout=30))
def status():
    req = urllib.request.Request(
        "https://api.gitcode.com/api/v5/coding-plan/status",
        headers={"PRIVATE-TOKEN": TOKEN},
    )
    return json.load(urllib.request.urlopen(req, timeout=30))
# 每日检查 remaining_days，<=1 时尝试 claim
```

---

## 8. 完整贡献清单（本会话 + 历史）

### 8.1 本会话交付

| 类型 | # | 标题 |
|------|---|------|
| Issue | #875 | 上下文窗口被硬编码压到 128K/200K，GLM-5.2 的 1M 容量被埋没 |
| Issue | #878 | Windows 下路径脱敏失效 |
| PR | #423 | 模型感知上下文窗口回填（+314/-1，13 测试） |
| PR | #424 | 跨平台路径脱敏（+2/-2） |
| 文档 | `docs/context-window-fix-875.md` | 工业级架构文档 |
| 文档 | `docs/pro-entitlement-guide.md` | 本文档 |

### 8.2 累计贡献

- **40 个 merged PR**（领取资格来源）
- **32 个最近 30 天内合入**
- **170 个总 PR**（含 118 open、12 closed）
- **覆盖领域**：安全加固、OOM 防护、panic 修复、跨平台、MCP、telemetry、TUI、provider

---

## 9. 关键经验沉淀

### 9.1 高合入率方法论

1. **Issue 先行**：先在 GitCode 提 issue 描述根因（代码证据），再提 PR 引用 issue
2. **小而精**：单 PR 解决单问题，<100 行改动，附测试
3. **安全优先**：OOM/panic/注入/权限类修复 reviewer 优先处理
4. **证据链**：commit message + PR body 含根因分析 + 代码行号 + 测试说明
5. **向后兼容**：不破坏现有 API，新增而非修改签名

### 9.2 工具链

| 工具 | 用途 | 位置 |
|------|------|------|
| `pr_monitor.py` | 后台轮询 PR 状态 + 邮件通知 | `~/.atomcode_tmp/` |
| `audit_pr_merge_state.py` | 全量 PR 合入状态审计 | `~/.atomcode_tmp/` |
| `check_30day_window.py` | 30 天合入窗口校验 | `~/.atomcode_tmp/` |
| `full_status_dump.py` | Pro 权益状态抓取 | `~/.atomcode_tmp/` |

---

## 10. 当前状态结论

✅ **Pro 权益已领取且生效**（2026-06-27 领取，有效期至 2026-07-04）
✅ **领取资格持续满足**（32 个最近 30 天合入 PR，每天有新合入）
✅ **续期路径明确**（到期后 `POST /coding-plan/claim` 续领）
✅ **API 端点已文档化**（`/coding-plan/claim` + `/coding-plan/status`）

---

*本文档基于 GitCode API 实证数据生成，遵循工业级工程标准：数据驱动、SSOT 原则、可复现、可运维。*
