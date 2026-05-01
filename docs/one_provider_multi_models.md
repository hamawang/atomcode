# Provider 多 Model 支持设计文档

## 1. 背景与目标

### 现状

当前每个 `ProviderConfig` 只包含一个 `model` 字段，一个 provider 实例只能使用一个模型。用户如果需要切换模型（例如 DeepSeek 的 `deepseek-chat` vs `deepseek-reasoner`），需要在 `config.toml` 中配置两个独立的 provider，复制全部基础配置（`api_key`, `base_url`, `type` 等）。

### 目标

允许一个 provider 下配置多个 model，每个 model 有独立的 `name` 和 `context_window`，共享基础配置（`type`, `api_key`, `base_url`, `system_prompt`, `skip_tls_verify` 等）。

### 非目标

- 不改变 `LlmProvider` trait 接口——每个 provider impl 仍然只持有一个 model 名，在 `create_provider()` 时按需选择。
- 不涉及 TUI 模型选择 UI 的重构（但需要提供数据结构层面的支持）。

---

## 2. 数据结构设计

### 2.1 新增 `ModelConfig`

```rust
// crates/atomcode-core/src/config/provider.rs

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelConfig {
    /// 模型标识符，发送到 API 时使用（如 "deepseek-chat"、"gpt-4o"）
    pub name: String,
    /// 该模型的 context window 大小
    #[serde(default = "default_context_window")]
    pub context_window: usize,
    /// 可选的最大输出 token 数（覆盖 provider 级别设置）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<usize>,
}
```

### 2.2 `ProviderConfig` 变更

**向后兼容策略**：保留 `model` 和 `context_window` 顶层字段作为兼容层。如果 `models` 字段不存在，则退化到当前行为——从顶层字段读取。如果 `models` 存在且非空，则忽略顶层 `model`/`context_window`。

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderConfig {
    // ... 现有字段保持不变 ...

    /// —— 多模型支持（新增）——
    /// 如果配置了此字段，则该 provider 支持多个模型。
    /// 兼容模式：不配置时退化为单模型行为，从顶层 `model`/`context_window` 读取。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub models: Option<Vec<ModelConfig>>,
}
```

### 2.3 toml 配置示例

**新方式——多 model：**

```toml
[providers.deepseek]
type = "openai"
api_key = "sk-..."
base_url = "https://api.deepseek.com/v1"
models = [
  { name = "deepseek-chat",       context_window = 64000 },
  { name = "deepseek-reasoner",   context_window = 64000 },
  { name = "deepseek-v4-0401",    context_window = 128000, max_tokens = 8192 },
]
```

**兼容方式——单 model（与现有完全一致）：**

```toml
[providers.deepseek]
type = "openai"
api_key = "sk-..."
model = "deepseek-chat"
base_url = "https://api.deepseek.com/v1"
context_window = 64000
```

---

## 3. 核心查询接口

在 `ProviderConfig` 上新增方法：

```rust
impl ProviderConfig {
    /// 获取该 provider 下所有可用的 model 名称列表。
    /// 多模型模式返回 models 列表中各 model 的 name；
    /// 单模型模式返回包含顶层 model 的单元素 Vec。
    pub fn model_names(&self) -> Vec<&str> { ... }

    /// 按名称解析 model 配置，返回 (model_name, context_window, max_tokens)。
    /// 多模型模式：在 models 中查找匹配的 name。
    /// 单模型模式：退化为顶层 model / context_window / max_tokens。
    /// 未找到时返回 Err。
    pub fn resolve_model(&self, name: &str)
        -> Result<(&str, usize, Option<usize>), ModelNotFoundError> { ... }

    /// 获取默认 model（第一个），用于未指定 model 时的降级。
    pub fn default_model(&self) -> &str { ... }
}
```

---

## 4. Provider 构造变更

`create_provider()` 需要额外接收一个 `model_name: &str` 参数，在构造时通过 `config.resolve_model(model_name)` 获取该 model 的 `context_window` 和 `max_tokens`，传递给 provider impl。

```rust
// crate/atomcode-core/src/provider/mod.rs

pub fn create_provider(
    config: &ProviderConfig,
    model_name: &str,
) -> Result<Box<dyn LlmProvider>> {
    let (model, ctx_window, max_tokens) = config.resolve_model(model_name)?;
    // ... 使用 ctx_window 和 max_tokens 构造具体 provider ...
}
```

⚠️ **向后兼容**：旧版只传 `config` 的单参数签名保留一个 deprecated wrapper。

---

## 5. 变更波及范围

| 模块 | 影响 | 工作量 |
|------|------|--------|
| `config/provider.rs` | 新增 `ModelConfig`、`provider.model_names()`、`provider.resolve_model()` | 小 |
| `config/mod.rs` | 无变更（`Config` 层面不变） | 无 |
| `provider/mod.rs` | `create_provider()` 增加 `model_name` 参数 | 小 |
| `provider/openai.rs` | 构造时用 `resolve_model` 结果覆盖 `model`/`context_window`/`max_tokens` | 小 |
| `provider/claude.rs` | 同上 | 小 |
| `provider/ollama.rs` | 同上 | 小 |
| `session.rs` / runner | 需要传递 model_name 到 `create_provider()` | 中 |
| `provider_wizard.rs` | 新增 Model 列表编辑步骤（多 model 场景） | 大 |
| TUI `LoopCtx` | `model_name: String` 已经存在，无需改动 | 无 |

---

## 6. 实施步骤（建议顺序）

1. **Step 1** — `config/provider.rs`：添加 `ModelConfig` 结构体、`models` 字段、`resolve_model()` / `model_names()` / `default_model()` 方法，带单元测试。
2. **Step 2** — `provider/mod.rs`：`create_provider()` 增加 `model_name` 参数，内部调用 `resolve_model()`。
3. **Step 3** — 逐个更新 3 个 provider impl（openai/claude/ollama），从 `resolve_model()` 返回值中取 model 名和 token 参数。
4. **Step 4** — 更新所有调用 `create_provider()` 的位置，传入当前 model_name。
5. **Step 5** — 更新 `config.example.toml`，添加多 model 的示例配置。
6. **Step 6** — 更新 TUI provider wizard（可选），支持编辑 model 列表。
7. **Step 7** — 集成测试验证。

---

## 7. 附录：与 TUI 模型切换的接口分析

当前 TUI 中模型切换的流程：

```
/provider 命令 → ProviderWizard::SetDefaultPick → 选择 provider
    → ctx.model_name = provider.model.clone()   // 取该 provider 的默认 model
    → 更新会话
```

切换到 model 列表后，`ctx.model_name` 仍然保存当前 model 名。
当用户通过 `/model` 命令切换时，需要：
1. 从 `ctx.config.providers` 取出当前 default_provider 的 `ProviderConfig`。
2. 调用 `provider.model_names()` 列出所有可用 model。
3. 用户选择一个 → 设置 `ctx.model_name`。

这个逻辑在 TUI 层面改动，不涉及 provider 层。

---

## 8. 注意事项

- **序列化兼容性**：`models` 字段使用 `#[serde(default, skip_serializing_if = "Option::is_none")]`，保证旧配置反序列化后 `models` 为 `None`，新配置写回文件时不会添加空 `models` 字段。
- **优先级**：如果同时配置了顶层 `model` 和 `models`，以 `models` 为准，忽略顶层字段。这是为了防止意料之外的歧义。
- **性能**：`resolve_model()` 在 `models` 中做线性查找，由于模型数量通常 ≤ 10，无需优化。