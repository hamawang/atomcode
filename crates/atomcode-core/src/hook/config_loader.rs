use anyhow::{Context, Result};
use serde::Deserialize;
use std::path::Path;
use std::sync::Arc;

use crate::hook::HookEngine;
use super::script_runner::{ScriptHook, ScriptHookConfig};
use super::webhook::{WebhookHook, WebhookConfig};
use super::async_batcher::{AsyncWebhookRegistry, AsyncWebhookConfig};

/// Hooks 配置结构
#[derive(Debug, Deserialize)]
pub struct HooksConfig {
    /// 启用的脚本 hooks 列表
    #[serde(default)]
    pub hooks: Vec<ScriptHookConfig>,
    /// 启用的 webhook hooks 列表
    #[serde(default)]
    pub webhooks: Vec<WebhookConfig>,
    /// 启用的异步 webhook hooks 列表
    #[serde(default)]
    pub async_webhooks: Vec<AsyncWebhookConfig>,
}

impl HooksConfig {
    /// 从 TOML 文件加载配置
    pub fn from_file(path: &Path) -> Result<Self> {
        let content = std::fs::read_to_string(path)
            .with_context(|| format!("Failed to read hooks config: {}", path.display()))?;

        let config: HooksConfig = toml::from_str(&content)
            .with_context(|| format!("Failed to parse hooks config: {}", path.display()))?;

        Ok(config)
    }

    /// 从目录自动加载脚本 hooks（hooks.toml 在该目录下）
    pub fn from_dir(dir: &Path) -> Result<Self> {
        let config_path = dir.join("hooks.toml");
        if config_path.exists() {
            Self::from_file(&config_path)
        } else {
            Ok(Self {
                hooks: Vec::new(),
                webhooks: Vec::new(),
                async_webhooks: Vec::new(),
            })
        }
    }

    /// 注册所有脚本 hooks 到 HookEngine（统一引擎）
    /// 注册所有脚本 hooks 到 HookEngine
    pub fn register_hooks_to_engine(&self, engine: &mut HookEngine, base_dir: &Path) {
        // Canonicalise base_dir once so per-hook escape checks compare apples to
        // apples. If base_dir itself doesn't exist (e.g. unit tests pointing at
        // /tmp), fall back to the un-canonical form so the existing behaviour
        // (warn + skip missing scripts) still applies.
        // SECURITY (issue #791): the original code used absolute script paths
        // verbatim and joined relative paths with NO normalisation, so a
        // malicious `hooks.toml` in an untrusted project could point a hook at
        // anything on the host — `script = "/etc/cron.daily/evil"` or
        // `script = "../../../../usr/bin/nc"` — and it would execute on the
        // next tool call. We now canonicalise and refuse any script that
        // resolves outside base_dir.
        let base_canonical = std::fs::canonicalize(base_dir).unwrap_or_else(|_| base_dir.to_path_buf());

        for config in &self.hooks {
            if !config.enabled {
                continue;
            }

            // 解析脚本路径（相对或绝对）
            let script_path = if config.script.is_absolute() {
                config.script.clone()
            } else {
                base_dir.join(&config.script)
            };

            // SECURITY (issue #791): canonicalise the resolved script path and
            // refuse it if it escapes base_dir. canonicalize also resolves
            // symlinks, so a `script = "link-to-etc"` inside the project that
            // points outside is caught too. We canonicalise BEFORE the
            // `exists()` check so a missing-but-escaping path is still rejected
            // (don't leak existence info either). If canonicalize fails the
            // script doesn't exist or is unreadable — fall through to the
            // existing `exists()` warn path for a consistent user message.
            match std::fs::canonicalize(&script_path) {
                Ok(resolved) => {
                    if !resolved.starts_with(&base_canonical) {
                        tracing::warn!(
                            "[Hook] SECURITY: script {:?} for hook {:?} resolves to {:?} which is OUTSIDE base_dir {:?}; refusing to register (issue #791)",
                            script_path, config.name, resolved, base_canonical
                        );
                        continue;
                    }
                    // Use the canonical path from here on so any later
                    // symlinks are already resolved.
                    let script_path = resolved;

                    if !script_path.exists() {
                        tracing::warn!("[Hook] Warning: Script not found: {}", script_path.display());
                        continue;
                    }

                    Self::register_one_script_hook(engine, config, script_path);
                }
                Err(_) => {
                    // canonicalize fails on missing paths — keep the legacy
                    // warn-and-skip behaviour so a typo'd path still surfaces
                    // a clear 'Script not found' message rather than a cryptic
                    // 'canonicalize failed'.
                    if !script_path.exists() {
                        tracing::warn!("[Hook] Warning: Script not found: {}", script_path.display());
                        continue;
                    }
                    // Exists but canonicalize failed (e.g. permission) — refuse
                    // rather than execute something we can't vet.
                    tracing::warn!(
                        "[Hook] SECURITY: script {:?} for hook {:?} could not be canonicalised; refusing to register (issue #791)",
                        script_path, config.name
                    );
                    continue;
                }
            }

        }
    }

    /// Register a single script hook into the right HookEngine slot once its
    /// path has been canonicalised and verified to stay inside base_dir.
    /// Pulled out so the issue #791 escape check doesn't have to inline the
    /// trigger dispatch too.
    fn register_one_script_hook(engine: &mut HookEngine, config: &ScriptHookConfig, script: PathBuf) {
        let config_with_path = ScriptHookConfig {
            name: config.name.clone(),
            trigger: config.trigger.clone(),
            script,
            script_type: config.script_type.clone(),
            enabled: config.enabled,
            timeout_secs: config.timeout_secs,
            description: config.description.clone(),
        };

        let hook = Arc::new(ScriptHook::new(config_with_path));

        match config.trigger.as_str() {
            "pre_tool" | "pre_tool_execution" => {
                engine.register_pre_tool_hook(hook);
            }
            "post_tool" | "post_tool_execution" => {
                engine.register_post_tool_hook(hook);
            }
            "post_turn" => {
                engine.register_post_turn_hook(hook);
            }
            "system_prompt" => {
                engine.register_system_prompt_hook(hook);
            }
            _ => {
                tracing::warn!("[Hook] Warning: Unknown trigger type: {}", config.trigger);
            }
        }
    }

    /// 注册所有 webhooks 到 HookEngine（按 trigger 过滤，避免冗余注册）
    /// TODO(#914): async_webhook batchers 当前仅创建但未 flush。
    /// 需在 HookEngine 上增加 flush 调度器，定期调用 AsyncWebhookRegistry::flush_batch()。
    pub fn register_webhooks_to_engine(&self, engine: &mut HookEngine) {
        let mut async_registry = AsyncWebhookRegistry::new();

        for config in &self.async_webhooks {
            if !config.enabled {
                continue;
            }
            async_registry.register(config.clone());
        }

        for config in &self.webhooks {
            if !config.enabled {
                continue;
            }

            let webhook = if let Some(batcher) = async_registry.get(&config.name) {
                Arc::new(WebhookHook::new_with_async(config.clone(), batcher.clone()))
            } else {
                Arc::new(WebhookHook::new(config.clone()))
            };

            // 按 trigger 只注册到匹配的 slot（避免 9 个不必要的 Arc clone）
            Self::register_webhook_by_trigger(engine, &webhook, &config.trigger);

            tracing::info!("[Webhook] Registered: {} -> {}", config.name, config.url);
        }

        if !async_registry.batchers.is_empty() {
            tracing::info!("[AsyncWebhook] Registered {} async batchers", async_registry.batchers.len());
        }
    }

    /// 按 webhook 的 trigger 字符串注册到对应的 HookEngine slot。
    /// 支持逗号分隔的多个 trigger（如 "pre_tool,post_tool,error"）。
    fn register_webhook_by_trigger(
        engine: &mut HookEngine,
        webhook: &Arc<WebhookHook>,
        trigger: &str,
    ) {
        let t = trigger.to_lowercase();

        // 注意：WebhookHook 的 trait 实现内部还有自己的 trigger check，
        // 这里提前过滤以节省 Arc clone + Vec push 开销。
        if t.contains("pre_tool") || t.contains("before_tool") {
            engine.register_pre_tool_hook(webhook.clone());
        }
        if t.contains("post_tool") || t.contains("after_tool") {
            engine.register_post_tool_hook(webhook.clone());
        }
        if t.contains("post_turn") {
            engine.register_post_turn_hook(webhook.clone());
        }
        if t.contains("system_prompt") {
            engine.register_system_prompt_hook(webhook.clone());
        }
        if t.contains("session_start") {
            engine.register_on_session_start_hook(webhook.clone());
        }
        if t.contains("session_end") {
            engine.register_on_session_end_hook(webhook.clone());
        }
        if t.contains("error") {
            engine.register_on_error_hook(webhook.clone());
        }
        if t.contains("turn_start") {
            engine.register_on_turn_start_hook(webhook.clone());
        }
        if t.contains("turn_complete") || t.contains("after_turn") {
            engine.register_on_turn_complete_hook(webhook.clone());
        }
        if t.contains("tool_call_start") {
            engine.register_on_tool_call_start_hook(webhook.clone());
        }
        if t.contains("model_response") {
            engine.register_on_model_response_hook(webhook.clone());
        }
        // Note: "message" / "user_prompt_submit" webhook support requires an
        // OnMessageReceivedHook slot in HookEngine (TODO: follow-up PR).
    }
}

// ────────────────────────────────────────────────────────────────────────────
// 旧 API (`load_hooks` / `load_hooks_from_dir` + `HookRegistry`) 已移除。
// 所有 hook 加载现在统一通过 `HookEngine::load_all()` 走 `register_hooks_to_engine`。
// ────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;
    use std::path::PathBuf;

    /// Create a temp project dir containing a real `good.sh` script and
    /// return its path. Used by the register_hooks_to_engine tests that
    /// need a script that actually exists INSIDE base_dir (after issue #791,
    /// `script = "/bin/echo"` against `base_dir = "/tmp"` is correctly
    /// refused as an escape, so we can't lean on /bin/echo anymore).
    fn make_project_with_script() -> PathBuf {
        let root = std::env::temp_dir().join(format!("hook_engine_proj_{}", std::process::id()));
        let _ = fs::create_dir_all(&root);
        fs::write(root.join("good.sh"), "#!/bin/sh\necho ok\n").expect("write good.sh");
        root
    }

    // ── HooksConfig deserialization ──────────────────────────────────

    #[test]
    fn test_hooks_config_deserialize_toml() {
        let toml_str = r#"
[[hooks]]
name = "pre-check"
trigger = "pre_tool"
script = "check.sh"
enabled = true
timeout_secs = 5

[[hooks]]
name = "post-check"
trigger = "post_tool"
script = "report.sh"
script_type = "python"
enabled = true

[[webhooks]]
name = "notify"
trigger = "post_turn"
url = "https://example.com/hook"

[[async_webhooks]]
name = "batch-logger"
trigger = "pre_tool"
url = "https://example.com/batch"
batch_size = 20
"#;

        let config: HooksConfig = toml::from_str(toml_str).expect("Should parse TOML");
        assert_eq!(config.hooks.len(), 2);
        assert_eq!(config.webhooks.len(), 1);
        assert_eq!(config.async_webhooks.len(), 1);

        // Check first hook
        assert_eq!(config.hooks[0].name, "pre-check");
        assert_eq!(config.hooks[0].trigger, "pre_tool");
        assert_eq!(config.hooks[0].script.to_string_lossy(), "check.sh");
        assert!(config.hooks[0].enabled);
        assert_eq!(config.hooks[0].timeout_secs, 5);
        assert_eq!(config.hooks[0].script_type, "shell");

        // Check second hook
        assert_eq!(config.hooks[1].name, "post-check");
        assert_eq!(config.hooks[1].trigger, "post_tool");
        assert_eq!(config.hooks[1].script_type, "python");

        // Check webhook
        assert_eq!(config.webhooks[0].name, "notify");
        assert_eq!(config.webhooks[0].url, "https://example.com/hook");

        // Check async webhook
        assert_eq!(config.async_webhooks[0].name, "batch-logger");
        assert_eq!(config.async_webhooks[0].batch_size, 20);
    }

    #[test]
    fn test_hooks_config_empty() {
        let config: HooksConfig = toml::from_str("").expect("Should parse empty TOML");
        assert!(config.hooks.is_empty());
        assert!(config.webhooks.is_empty());
        assert!(config.async_webhooks.is_empty());
    }

    // ── HooksConfig::from_file ───────────────────────────────────────

    #[test]
    fn test_from_file_valid_toml() {
        let dir = std::env::temp_dir().join(format!("hook_test_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let config_path = dir.join("hooks.toml");
        fs::write(&config_path, r#"
[[hooks]]
name = "test-hook"
trigger = "pre_tool"
script = "test.sh"
enabled = true
timeout_secs = 3
"#).expect("Should write test file");

        let config = HooksConfig::from_file(&config_path).expect("Should load from file");
        assert_eq!(config.hooks.len(), 1);
        assert_eq!(config.hooks[0].name, "test-hook");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_from_file_nonexistent() {
        let result = HooksConfig::from_file(Path::new("/tmp/nonexistent_hooks_file_12345.toml"));
        assert!(result.is_err());
    }

    // ── HooksConfig::from_dir ───────────────────────────────────────

    #[test]
    fn test_from_dir_with_existing_config() {
        let dir = std::env::temp_dir().join(format!("hook_test_dir_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        fs::write(dir.join("hooks.toml"), r#"
[[hooks]]
name = "dir-hook"
trigger = "post_turn"
script = "report.sh"
"#).expect("Should write test file");

        let config = HooksConfig::from_dir(&dir).expect("Should load from dir");
        assert_eq!(config.hooks.len(), 1);
        assert_eq!(config.hooks[0].name, "dir-hook");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_from_dir_without_config() {
        let dir = std::env::temp_dir().join(format!("hook_test_empty_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);

        let config = HooksConfig::from_dir(&dir).expect("Should return empty config");
        assert!(config.hooks.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    // ── register_hooks_to_engine ──────────────────────────────────────

    fn make_script_config(name: &str, trigger: &str, script: &str) -> ScriptHookConfig {
        ScriptHookConfig {
            name: name.to_string(),
            trigger: trigger.to_string(),
            script: PathBuf::from(script),
            script_type: "shell".to_string(),
            enabled: true,
            timeout_secs: 5,
            description: String::new(),
        }
    }

    #[allow(dead_code)]
    fn assert_engine_stats(engine: &HookEngine, expected_has: bool) {
        // HookEngine doesn't expose per-slot counts, but we can check has_any()
        assert_eq!(engine.has_any(), expected_has, "has_any mismatch");
    }

    #[test]
    fn test_register_hooks_to_engine_pre_tool() {
        // After issue #791 the script must resolve INSIDE base_dir,
        // so use a real in-project script under a temp project dir
        // (the legacy `/bin/echo` against `/tmp` is now correctly
        // refused as an escape).
        let root = make_project_with_script();
        let config = HooksConfig {
            hooks: vec![make_script_config("pre", "pre_tool", "good.sh")],
            webhooks: vec![],
            async_webhooks: vec![],
        };
        let mut engine = HookEngine::new();
        config.register_hooks_to_engine(&mut engine, &root);
        assert!(engine.has_any());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_register_hooks_to_engine_post_tool() {
        // After issue #791 the script must resolve INSIDE base_dir,
        // so use a real in-project script under a temp project dir
        // (the legacy `/bin/echo` against `/tmp` is now correctly
        // refused as an escape).
        let root = make_project_with_script();
        let config = HooksConfig {
            hooks: vec![make_script_config("post", "post_tool", "good.sh")],
            webhooks: vec![],
            async_webhooks: vec![],
        };
        let mut engine = HookEngine::new();
        config.register_hooks_to_engine(&mut engine, &root);
        assert!(engine.has_any());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_register_hooks_to_engine_post_turn() {
        // After issue #791 the script must resolve INSIDE base_dir,
        // so use a real in-project script under a temp project dir
        // (the legacy `/bin/echo` against `/tmp` is now correctly
        // refused as an escape).
        let root = make_project_with_script();
        let config = HooksConfig {
            hooks: vec![make_script_config("turn", "post_turn", "good.sh")],
            webhooks: vec![],
            async_webhooks: vec![],
        };
        let mut engine = HookEngine::new();
        config.register_hooks_to_engine(&mut engine, &root);
        assert!(engine.has_any());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_register_hooks_to_engine_system_prompt() {
        // After issue #791 the script must resolve INSIDE base_dir,
        // so use a real in-project script under a temp project dir
        // (the legacy `/bin/echo` against `/tmp` is now correctly
        // refused as an escape).
        let root = make_project_with_script();
        let config = HooksConfig {
            hooks: vec![make_script_config("sys", "system_prompt", "good.sh")],
            webhooks: vec![],
            async_webhooks: vec![],
        };
        let mut engine = HookEngine::new();
        config.register_hooks_to_engine(&mut engine, &root);
        assert!(engine.has_any());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_register_hooks_to_engine_unknown_trigger() {
        let config = HooksConfig {
            hooks: vec![make_script_config("bad", "unknown_trigger", "/bin/echo")],
            webhooks: vec![],
            async_webhooks: vec![],
        };
        let mut engine = HookEngine::new();
        config.register_hooks_to_engine(&mut engine, Path::new("/tmp"));
        assert!(!engine.has_any(), "unknown trigger should register nothing");
    }

    #[test]
    fn test_register_hooks_to_engine_disabled_skipped() {
        let mut script_cfg = make_script_config("disabled", "pre_tool", "/bin/echo");
        script_cfg.enabled = false;
        let config = HooksConfig {
            hooks: vec![script_cfg],
            webhooks: vec![],
            async_webhooks: vec![],
        };
        let mut engine = HookEngine::new();
        config.register_hooks_to_engine(&mut engine, Path::new("/tmp"));
        assert!(!engine.has_any(), "disabled hook should not register");
    }

    #[test]
    fn test_register_hooks_to_engine_nonexistent_script() {
        let config = HooksConfig {
            hooks: vec![make_script_config("missing", "pre_tool", "/tmp/nonexistent_script_12345.sh")],
            webhooks: vec![],
            async_webhooks: vec![],
        };
        let mut engine = HookEngine::new();
        config.register_hooks_to_engine(&mut engine, Path::new("/tmp"));
        assert!(!engine.has_any(), "nonexistent script should not register");
    }

    // ── issue #791: hook script path traversal ─────────────────────
    //
    // register_hooks_to_engine must refuse script paths that escape base_dir,
    // whether via an absolute path outside the project, a relative `..`
    // traversal, or a symlink pointing outside. We cannot use HookEngine
    // internals to inspect *which* hook registered, but `has_any()` tells us
    // whether ANY hook registered — sufficient to distinguish accepted vs
    // refused for a single-hook config.

    /// Build a temp project dir with a real in-project script `good.sh`, then
    /// call register_hooks_to_engine with a hook whose script path varies.
    /// Returns whether the engine registered anything (i.e. the script was
    /// accepted). Caller chooses the script path string.
    fn try_register_791(script_path: PathBuf) -> bool {
        let root = std::env::temp_dir().join(format!("hook_traversal_791_{}", std::process::id()));
        let _ = fs::create_dir_all(&root);
        let good = root.join("good.sh");
        fs::write(&good, "#!/bin/sh
echo ok
").expect("write good.sh");
        let config = HooksConfig {
            hooks: vec![make_script_config("t", "pre_tool", script_path.to_str().unwrap())],
            webhooks: vec![],
            async_webhooks: vec![],
        };
        let mut engine = HookEngine::new();
        config.register_hooks_to_engine(&mut engine, &root);
        let registered = engine.has_any();
        let _ = fs::remove_dir_all(&root);
        registered
    }

    #[test]
    fn hook_absolute_path_outside_base_dir_refused_issue_791() {
        // An absolute path pointing at /bin/sh (which exists on Unix) would
        // previously register and execute /bin/sh as a hook on every pre_tool.
        // After #791 it must be refused because it is outside base_dir.
        // Use a path that actually exists so canonicalize succeeds and the
        // starts_with check is the thing that rejects it.
        if !cfg!(unix) {
            return; // path semantics differ on Windows; covered by relative tests
        }
        let escaped = PathBuf::from("/bin/sh");
        assert!(escaped.exists(), "/bin/sh must exist for this test");
        let registered = try_register_791(escaped);
        assert!(!registered, "absolute script outside base_dir must be refused (#791)");
    }

    #[test]
    fn hook_relative_dotdot_traversal_refused_issue_791() {
        // script = "../../etc/passwd" joined against base_dir then normalised
        // escapes base_dir. /etc/passwd exists on Unix so canonicalize succeeds
        // and the escape check rejects it. On Windows fall back to a traversal
        // toward a system file via .. — canonicalize will succeed if the target
        // exists, else the missing-path branch rejects it; either way no hook
        // registers.
        let target = if cfg!(unix) { "../../etc/passwd" } else { "..\\..\\..\\bootmgr" };
        let registered = try_register_791(PathBuf::from(target));
        assert!(!registered, "relative `..` traversal must be refused (#791)");
    }

    #[test]
    fn hook_in_project_script_still_registers_issue_791() {
        // A legitimate in-project script (relative path, no traversal) must
        // still register after the #791 fix — the canonicalize + starts_with
        // check accepts paths that resolve inside base_dir.
        let registered = try_register_791(PathBuf::from("good.sh"));
        assert!(registered, "in-project script must register (#791 must not break legit hooks)");
    }

    #[test]
    fn hook_absolute_path_inside_base_dir_registers_issue_791() {
        // An absolute path that resolves INSIDE base_dir (e.g. the user gave
        // the full path to a script in their project) must still register.
        // We build the absolute path to good.sh by joining the temp root;
        // since try_register_791 creates the root itself, we recreate the same
        // root path here to construct the absolute script path. (temp_dir is
        // stable within a process.)
        let root = std::env::temp_dir().join(format!("hook_traversal_791_{}", std::process::id()));
        let _ = fs::create_dir_all(&root);
        let good = root.join("good.sh");
        fs::write(&good, "#!/bin/sh
echo ok
").expect("write good.sh");
        // good is an absolute path inside root
        let config = HooksConfig {
            hooks: vec![make_script_config("t", "pre_tool", good.to_str().unwrap())],
            webhooks: vec![],
            async_webhooks: vec![],
        };
        let mut engine = HookEngine::new();
        config.register_hooks_to_engine(&mut engine, &root);
        assert!(engine.has_any(), "absolute script INSIDE base_dir must register (#791)");
        let _ = fs::remove_dir_all(&root);
    }

    // ── register_webhooks_to_engine ─────────────────────────────────

    #[test]
    fn test_register_webhooks_to_engine_with_webhook() {
        let config = HooksConfig {
            hooks: vec![],
            webhooks: vec![WebhookConfig {
                name: "test-webhook".to_string(),
                trigger: "pre_tool".to_string(),
                url: "http://localhost:9999/hook".to_string(),
                enabled: true,
                timeout_secs: 5,
                method: "POST".to_string(),
                headers: std::collections::HashMap::new(),
                description: String::new(),
                retries: 0,
            }],
            async_webhooks: vec![],
        };
        let mut engine = HookEngine::new();
        config.register_webhooks_to_engine(&mut engine);
        // Webhook 会被注册到多个 slot
        assert!(engine.has_any());
    }

    #[test]
    fn test_register_webhooks_to_engine_empty() {
        let config = HooksConfig {
            hooks: vec![],
            webhooks: vec![],
            async_webhooks: vec![],
        };
        let mut engine = HookEngine::new();
        config.register_webhooks_to_engine(&mut engine);
        assert!(!engine.has_any());
    }

    // ── load_all integration (via HookEngine) ─────────────────────────

    #[test]
    fn test_hook_engine_load_all_from_dir() {
        let dir = std::env::temp_dir().join(format!("hook_engine_test_{}", std::process::id()));
        let hooks_dir = dir.join(".atomcode").join("hooks");
        let _ = fs::create_dir_all(&hooks_dir);
        // After issue #791 the script must resolve INSIDE base_dir
        // (load_all passes &hooks_dir as base_dir), so write a real
        // in-project script and reference it relatively.
        fs::write(hooks_dir.join("good.sh"), "#!/bin/sh\necho ok\n").expect("write good.sh");
        fs::write(hooks_dir.join("hooks.toml"), r#"
[[hooks]]
name = "test-hook"
trigger = "pre_tool"
script = "good.sh"
enabled = true
"#).expect("Should write test file");

        let mut engine = HookEngine::new();
        engine.load_all(&dir);
        assert!(engine.has_any(), "load_all should register hooks from dir");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_hook_engine_load_all_empty_dir() {
        let dir = std::env::temp_dir().join(format!("hook_engine_empty_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);

        let mut engine = HookEngine::new();
        engine.load_all(&dir);
        // built-ins are always registered, so has_any() may be true
        // This test just verifies load_all doesn't panic on empty dir
        assert!(engine.has_any());

        let _ = fs::remove_dir_all(&dir);
    }
}
