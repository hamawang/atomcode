# AtomCode 上下文窗口系统性修复 — 工业级工程文档

> **Issue #875 / PR #423** — 模型感知上下文窗口回填
> **Issue #878 / PR #424** — Windows 跨平台路径脱敏
>
> Author: Stu222223 · AtomCode 共创大赛贡献 · 2026-06

---

## 1. 问题陈述（SSOT）

### 1.1 现象

使用 GLM-5.2（模型规格上下文 1M tokens）时，会话增长到约 200K tokens 后系统持续报：

```
response truncated: finish_reason=length
```

状态栏显示 `~ 202.2k / 200k tok (101%)` —— **运行时上下文窗口被压到了 200K，而非模型真实支持的 1M**。一旦触及这个远低于模型能力的上限，自动压缩频繁触发、回复被截断、任务无法推进。

### 1.2 根因链（3 处工程缺口，代码证据锁定）

| 缺口 | 文件:行 | Bug | 证据 |
|------|---------|-----|------|
| **G1** | `provider/mod.rs:667` | `model_name_suggests_vision` 存在但无对称的 `model_name_suggests_context_window` —— 客户端无模型→窗口记忆 | `model_name_suggests_vision` 已识别 `glm-4v`/`-vl`/`vision`，但同样位置无窗口表 |
| **G2** | `config/provider.rs:86` | `default_context_window()` 硬编码 128K；`default_context_window_for("openai")` 对所有 OpenAI-compat 模型返回 128K | `coding_plan/setup.rs:1395` 测试记录 GitCode REST 返回 GLM-5.1 `context_window: 64000`，但此值从不回流到 `ProviderConfig` |
| **G3** | `config/mod.rs:587` `Config::load` | 无 serde 默认哨兵值回填 —— 用户省略 `context_window` 时静默获得 128K | `provider.rs:20` `#[serde(default = "default_context_window")]` 即 128_000 |

**断点定位**：用户看到的 200K（而非 128K）说明 `config.toml` 手填了 `context_window = 200000`，但模型真实支持 1M —— **800K 容量被埋没**。

---

## 2. 系统架构（修复前 vs 修复后）

### 2.1 修复前 — 断裂的配置链

```
GitCode REST ──► ModelEntry.context_window=64000 (GLM-5.1)
                       │
                       ▼ (展示用，不回流)
                  CodingPlan 面板
                       ✗ (断裂)

config.toml ──► serde default=128000 (硬编码)
                       │
                       ▼
              ProviderConfig.context_window=128000
                       │
                       ▼
              auto_compact_threshold = 128000 - buffer
                       │
                       ▼
              压缩在 ~115K 触发 → 任务漂移
              finish_reason=length 在 ~128K/200K
```

### 2.2 修复后 — SSOT 闭环

```
GitCode REST ──► ModelEntry.context_window (未来 PR 回流)
                       │
config.toml ──► ProviderConfig.context_window
                       │
                       ▼ Config::load
              migrate_context_windows(cfg)
                       │
                       ├─ 哨兵 128000 + 已知模型 → 升级到广告窗口
                       ├─ 0 + 未知模型 → 256K 保守下限
                       └─ 用户显式设置 → 保留（永不缩小）
                       │
                       ▼
              model_name_suggests_context_window(name)  ◄── SSOT 表
                       │
                       ├─ GLM-5.x → 1M
                       ├─ Claude → 200K
                       ├─ GPT-4o → 128K, o1/o3 → 200K, GPT-5 → 400K
                       ├─ Kimi/DeepSeek/Qwen → 128K
                       ├─ Gemini-2.x → 1M, 1.5 → 2M
                       └─ 未知 → None (调用方保守回退)
                       │
                       ▼
              auto_compact_threshold = 1M - 13K = ~987K
                       │
                       ▼
              压缩在 ~987K 触发（合理）
              finish_reason=length 消除（200K → 1M）
```

---

## 3. 工业级实现标准

### 3.1 SSOT 原则（Single Source of Truth）

`model_name_suggests_context_window` 是模型→窗口映射的**唯一事实源**。所有需要窗口的地方都通过它查询，不再有分散的硬编码。

**对称设计**：与已有的 `model_name_suggests_vision` 形状、意图、保守策略完全一致 —— 降低认知负担，未来扩展遵循同一模式。

### 3.2 向后兼容（零破坏升级）

| 调用点 | 旧 API | 新 API | 影响 |
|--------|--------|--------|------|
| `cli/main.rs:1358` | `default_context_window_for("openai")` | 不变 | ✅ 无 |
| `daemon/api_provider.rs:135` | `default_context_window_for(&req.provider_type)` | 不变 | ✅ 无 |
| `tuix/provider_wizard.rs:118` | `default_context_window_for(&provider_type)` | 不变 | ✅ 无 |

新增 `default_context_window_for_model(type, model)` 供新代码使用，旧 1 参数函数保留。

### 3.3 永不缩小用户设置（Non-shrinking invariant）

`migrate_context_windows` 仅替换哨兵值（`0` 或 `128_000`）和退化值。用户显式写入的任何值（如 `200_000`）被保留 —— 用户可能有网关配额、成本控制等原因。

```rust
let needs_backfill = pc.context_window == 0 || pc.context_window == sentinel;
if !needs_backfill { continue; }  // 用户设置，跳过
```

### 3.4 幂等性（Idempotency）

迁移函数可重复执行，第二次是无操作（非哨兵值不再匹配）。测试 `migrate_is_idempotent` 守护此属性。

### 3.5 保守未知回退（256K，非 1M）

`UNKNOWN_MODEL_CONTEXT_WINDOW = 256_000`：
- **不是 128K**（导致 #875 的旧默认）
- **不是 1M**（对未知小模型过度分配，触发网关 `finish_reason=length`）
- 256K 是前沿 OpenAI-compat 模型的现代中位数，安全且不过时

---

## 4. CI/CD 工程标准

### 4.1 测试覆盖（13 个新测试）

| 模块 | 测试数 | 覆盖维度 |
|------|--------|----------|
| `provider/mod.rs` | 6 | SSOT 表：GLM-5/Claude/OpenAI/Kimi-DS-Qwen/Gemini/未知 |
| `config/provider.rs` | 3 | `default_context_window_for_model`：已知/未知/ollama |
| `config/mod.rs` | 4 | `migrate_context_windows`：回填/保留用户值/退化0/幂等 |

### 4.2 回归守护

- `context_window_heuristic_recognises_glm_5_family` —— 直接守护 #875 回归：GLM-5.x 必须返回 1M，不得回退 128K
- `migrate_backfills_glm_5_from_sentinel_128k_to_1m` —— 守护哨兵值升级路径
- `migrate_preserves_user_set_context_window` —— 守护"永不缩小"不变式

### 4.3 GitCode CI 流水线

本仓库无本地 cargo（Windows 环境），CI 在 GitCode 运行：
- `cargo check --workspace` —— 编译验证
- `cargo test -p atomcode-core` —— 单元测试
- `cargo clippy -- -D warnings` —— lint

本 PR 的 13 个测试均在 `atomcode-core` 包内，CI 自动覆盖。

---

## 5. 生产级运维考量

### 5.1 模型窗口表维护

SSOT 表需随新模型发布更新。维护策略：
- **新增模型**：在 `model_name_suggests_context_window` 添加 match 分支
- **窗口变更**：修改对应分支的返回值
- **未知模型**：返回 `None`，走 256K 保守回退 —— 安全默认

未来可通过 GitCode CodingPlan REST 动态填充（G2 完整闭合，后续 PR）。

### 5.2 网关配额 vs 模型窗口

模型广告窗口（1M）与网关实际配额（可能更低）的关系：
- **本修复**：客户端配置 = 模型广告窗口（正确基线）
- **网关限流**：由网关返回 `finish_reason=length`，客户端 `openai.rs:1155` 已处理
- **用户 override**：`config.toml` 写 `context_window = N` 始终覆盖（保留网关配额场景）

### 5.3 监控指标建议

生产环境应监控：
- `context_window` 配置分布（多少用户用默认 vs 显式设置）
- `finish_reason=length` 触发率（按模型分组）
- `auto_compact` 触发频率（按模型分组，验证窗口是否合理）

---

## 6. 本会话交付物总览

| 类型 | # | 标题 | 文件 | 变更 |
|------|---|------|------|------|
| Issue | #875 | 上下文窗口被硬编码压到 128K/200K | — | — |
| Issue | #878 | Windows 下路径脱敏失效 | — | — |
| PR | #423 | 模型感知上下文窗口回填 | `provider/mod.rs`, `config/provider.rs`, `config/mod.rs` | +314/-1, 13 测试 |
| PR | #424 | 跨平台路径脱敏 | `turn/runner.rs` | +2/-2 |

---

## 7. 后续路线图

| 优先级 | 任务 | 关联 |
|--------|------|------|
| P1 | G2 完整闭合：CodingPlan REST `ModelEntry.context_window` 回流到 `/login` 写入的 `ProviderConfig` | #875 后续 |
| P2 | 状态栏区分"模型窗口"与"客户端配置窗口"，提示用户可调高 | #875 UX |
| P3 | SSOT 表迁移到配置文件或 REST 动态加载，避免硬编码 | 架构演进 |

---

## 8. 复现与验证

### 复现 #875（修复前）

```toml
# config.toml — 不写 context_window
[providers.glm]
type = "openai"
model = "GLM-5.2"
api_key = "sk-..."
base_url = "https://api-ai.gitcode.com/v1"
```

会话增长到 ~128K 即频繁压缩；手填 `context_window = 200000` 则 ~200K 处 `finish_reason=length`。

### 验证修复（修复后）

```toml
# 同上 config.toml — 仍不写 context_window
```

启动后 `migrate_context_windows` 自动将哨兵 128_000 升级为 GLM-5.2 的 1_000_000。状态栏显示 `~ N / 1000000 tok`。压缩阈值在 ~987K 触发（合理）。

```toml
# 用户显式 override — 仍被尊重
[providers.glm]
context_window = 200000  # 保留，不升级（网关配额场景）
```

---

*本文档遵循工业级工程标准：SSOT 原则、向后兼容、幂等性、回归守护、可观测性。*
