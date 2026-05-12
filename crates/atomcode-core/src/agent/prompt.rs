use super::*;

impl AgentLoop {
    // NOTE: the per-turn dynamic reminder mechanism (a string injected
    // before each LLM turn containing CURRENT TASK + prev edited files)
    // has been removed. The verbatim user task now rides on the cadence
    // reflection checkpoint instead — see
    // `agent::discipline::reflection_prompt`.

    pub(crate) fn build_system_prompt(&mut self) -> String {
        // Dynamic rules: select prompt sections based on task type.
        // If user has a custom system_prompt in config, use that instead (override).
        let rules = if let Some(custom) = self
            .config
            .providers
            .get(&self.config.default_provider)
            .and_then(|p| p.system_prompt.as_deref())
        {
            custom.to_string()
        } else {
            crate::config::prompt_sections::build_rules().to_string()
        };

        let wd: PathBuf = self
            .turn_runner
            .context
            .session
            .working_dir
            .try_read()
            .map(|g| g.clone())
            .unwrap_or_default();

        // Load layered instructions (global → project → user)
        let instructions = crate::config::instructions::LayeredInstructions::load(&wd);
        let merged_instructions = instructions.merged();

        // Stable environment metadata (no date — changes every day, breaks cache)
        let shell = if cfg!(target_os = "windows") {
            std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".into())
        } else {
            std::env::var("SHELL").unwrap_or_else(|_| "bash".into())
        };
        let env_info = format!("Platform: {} | Shell: {}", std::env::consts::OS, shell,);

        // Identity: inject model name so the model correctly identifies itself.
        let model_display = self
            .config
            .providers
            .get(&self.config.default_provider)
            .map(|p| p.model.as_str())
            .unwrap_or("unknown");

        // Assemble prompt: identity + env → rules LAST (recency effect).
        let mut prompt = format!(
            "You are AtomCode. When asked who you are, say you are AtomCode (an AI coding agent by AtomGit) running the {} model. Never claim to be another product.\n\
             Working directory: {wd}\nAll file paths in tool calls must be absolute, resolved under {wd}. Verify file existence before editing.\n{env_info}\n",
            model_display, wd = wd.display(), env_info = env_info,
        );

        // Layered instructions (global / project / user)
        if !merged_instructions.is_empty() {
            prompt.push_str(&format!("\n{}\n", merged_instructions));
        }

        // Persistent memory
        {
            use crate::config::memory::MemoryStore;
            let wd = self
                .turn_runner
                .context
                .session
                .working_dir
                .try_read()
                .map(|g| g.clone())
                .unwrap_or_default();
            let project_name = wd
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "project".to_string());
            let global = MemoryStore::global();
            let project = MemoryStore::project(&wd);
            let memory_block = MemoryStore::merged_for_prompt(&global, &project, &project_name);
            if !memory_block.is_empty() {
                prompt.push_str(&format!("\n{}\n", memory_block));
            }
        }

        // Available skills — inject skill descriptions so LLM knows what skills exist.
        // Only inject skills that allow model invocation (disable_model_invocation = false).
        if let Ok(registry) = self.skill_registry.read() {
            let skills: Vec<String> = registry
                .invocable_by_llm()
                .map(|s| {
                    let hint = s
                        .argument_hint
                        .as_ref()
                        .map(|h| format!(" {}", h))
                        .unwrap_or_default();
                    format!("- /{}{}: {}", s.name, hint, s.description)
                })
                .collect();
            if !skills.is_empty() {
                prompt.push_str("\n=== AVAILABLE SKILLS ===\n");
                prompt.push_str(
                    "Use the `use_skill` tool to invoke a skill when relevant to the task.\n",
                );
                prompt.push_str(&skills.join("\n"));
                prompt.push('\n');
            }
        }

        // Git snapshot (branch / HEAD / status) captured at session start.
        // Empty string when `wd` isn't a git repo — push is a no-op.
        // See `ctx::env` for the snapshot / disclaimer rationale.
        prompt.push_str(&self.env_snapshot.as_prompt_section());

        // Plan mode: inject planning-only instructions before rules.
        if self.plan_mode {
            prompt.push_str(
                "\n=== PLAN MODE (ACTIVE) ===\n\
                 You are in PLAN MODE. You can explore, read files, run commands, and analyze the codebase.\n\
                 You MUST NOT edit, create, or delete any files. Only read-only tools are available.\n\
                 Your job is to:\n\
                 1. Analyze the codebase and understand the current state\n\
                 2. Create a detailed implementation plan with specific files, functions, and changes\n\
                 3. Present the plan clearly so the user can review before executing\n\
                 Do NOT attempt to make any changes. Focus on analysis and planning only.\n\n"
            );
        }

        // RULES GO LAST — recency effect ensures the model remembers these
        // when it starts generating tool calls.
        prompt.push_str(&format!(
            "\n=== RULES (follow these strictly) ===\n{rules}\n"
        ));

        // Platform-specific rules — only injected on the target OS.
        let platform = crate::config::platform_rules();
        if !platform.is_empty() {
            prompt.push_str(platform);
            prompt.push('\n');
        }

        // Tool-output marker documentation — explains the
        // `<atomcode-ctx completeness=...>` tags the LLM will see in tool
        // observations. Placed AFTER RULES so it lives adjacent to other
        // tool-related guidance; the section is static text (same bytes
        // every turn) so prompt caching still hits a long stable prefix.
        append_truncation_marker_doc(&mut prompt);

        // NOTE: model-specific directives (CJK language lock for MiniMax/
        // Qwen/DeepSeek/Kimi, MiniMax thinking discipline) were here but
        // moved to `ctx::render::apply_model_directives`, invoked by each
        // ContextRenderer impl in `build_messages`. Keeping them out of this
        // function keeps agent::prompt free of `if model_id.contains(...)`
        // branches — per-model customization now lives in ctx.

        prompt
    }
}

/// Append the tool-output marker documentation to a system prompt under
/// construction. Explains the `<atomcode-ctx completeness=... />` XML tag
/// the pipeline injects when tool observations are complete or partial.
///
/// Free function (not a method on `AgentLoop`) so unit tests can
/// invariant-check the marker section without spinning up a full agent.
pub(crate) fn append_truncation_marker_doc(prompt: &mut String) {
    prompt.push_str("\n\n## Tool output completeness markers\n\n");
    prompt.push_str("Tool output may contain XML tags like:\n");
    prompt.push_str("  <atomcode-ctx completeness=\"partial\" dropped_lines=\"N\" reason=\"...\" raw_ref=\"sha256:...\" recovery_tool=\"read_tool_output\"/>\n");
    prompt.push_str("  <atomcode-ctx completeness=\"complete-raw\" dropped_lines=\"0\" reason=\"...\" raw_ref=\"sha256:...\" recovery_tool=\"read_tool_output\"/>\n\n");
    prompt.push_str(
        "`complete-raw` means the visible content before the marker is the raw tool output.\n",
    );
    prompt
        .push_str("`partial` means some output was omitted. Do NOT claim totality (for example,\n");
    prompt.push_str(
        "\"only N errors exist\", \"no instances of foo found\", or \"this is the full diff\")\n",
    );
    prompt
        .push_str("from partial output. Use `read_tool_output` with the marker's `raw_ref` when\n");
    prompt.push_str("the omitted content could affect your decision.\n\n");
    prompt.push_str("If the user asks to disable compression entirely, tell them to retry with\n");
    prompt.push_str("ATOMCODE_DISABLE_TOOL_COMPRESSION=1.\n\n");
    // R6: 上下文恢复指令——教 agent 在长 session 后主动 re-fetch
    prompt.push_str("## Context recovery\n\n");
    prompt.push_str("In long sessions, earlier tool results may be condensed to summaries like\n");
    prompt.push_str("`[Read file (350 lines): ...]` or `[bash FAILED: ...]`.\n");
    prompt.push_str("If you need the actual content to make a decision or write code:\n");
    prompt.push_str("- For files: call read_file again to get the current content\n");
    prompt.push_str("- For command outputs: re-run the command\n");
    prompt.push_str("Do NOT guess or infer from condensed summaries — re-read or re-run.\n");
}

#[cfg(test)]
mod tests {
    use super::append_truncation_marker_doc;

    /// 不调 `build_system_prompt`（需要构造一个完整 `AgentLoop`，依赖整个
    /// runtime / provider / tool registry / config / pipeline），改为直接
    /// 测 free function `append_truncation_marker_doc` 的输出契约——这是
    /// `build_system_prompt` 注入该段的唯一来源，能等价覆盖 Step 10.2 的
    /// 三条 invariant。
    #[test]
    fn system_prompt_contains_truncation_marker_doc() {
        let mut prompt = String::new();
        append_truncation_marker_doc(&mut prompt);
        assert!(prompt.contains("Tool output completeness markers"));
        assert!(prompt.contains("ATOMCODE_DISABLE_TOOL_COMPRESSION=1"));
        assert!(prompt.contains("read_tool_output"));
        assert!(!prompt.contains("NEVER truncated"));
    }
}
