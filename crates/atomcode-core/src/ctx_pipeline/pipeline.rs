//! ToolOutputPipeline 主结构。详见 spec § 4.4。

use std::collections::HashMap;
use std::sync::Arc;
use crate::session_ctx::SessionCtx;
use crate::turn_ctx::TurnCtx;
use crate::ctx_pipeline::{
    dangerous::{DangerousMatcher, DangerousMatch},
    dangerous_rules::builtin_registry,
    normalizer::Normalizer,
    preserve::PreserveExecutor,
    policy::{CompressionPolicy, CompressionMeta, CompressOutcome},
    metrics::PipelineMetrics,
};

pub struct ToolOutputPipeline {
    pub(crate) policies: Arc<HashMap<&'static str, Arc<dyn CompressionPolicy>>>,
    pub(crate) normalizer: Arc<Normalizer>,
    pub(crate) dangerous: Arc<DangerousMatcher>,
    pub(crate) metrics: Arc<PipelineMetrics>,
    pub(crate) disabled: bool,
}

#[derive(Debug)]
pub enum ProcessedOutput {
    Passthrough(String),
    Marked { text: String, sha256: [u8; 32] },
}

impl ProcessedOutput {
    pub fn into_text(self) -> String {
        match self {
            ProcessedOutput::Passthrough(s) => s,
            ProcessedOutput::Marked { text, .. } => text,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PipelineInitError {
    #[error("globset compile failed: {0}")]
    Glob(#[from] globset::Error),
    #[error("duplicate tool_name registered: {0}")]
    DuplicateTool(&'static str),
}

impl ToolOutputPipeline {
    pub fn new(policies_vec: Vec<(&'static str, Arc<dyn CompressionPolicy>)>) -> Result<Self, PipelineInitError> {
        let mut policies = HashMap::new();
        for (name, p) in policies_vec {
            if policies.contains_key(name) {
                return Err(PipelineInitError::DuplicateTool(name));
            }
            policies.insert(name, p);
        }
        let dangerous_registry = builtin_registry();
        let disabled = std::env::var("ATOMCODE_DISABLE_TOOL_COMPRESSION").is_ok();
        let n = policies.len();
        let dangerous_count = dangerous_registry.by_tool.values()
            .map(|r| r.sub_patterns.len() + r.content_predicates.len())
            .sum::<usize>();
        eprintln!("[pipeline] {} policies, {} dangerous patterns, disabled={}", n, dangerous_count, disabled);
        Ok(Self {
            policies: Arc::new(policies),
            normalizer: Arc::new(Normalizer::builtin()),
            dangerous: Arc::new(DangerousMatcher::new(dangerous_registry)),
            metrics: Arc::new(PipelineMetrics::new()),
            disabled,
        })
    }

    pub fn disable(&mut self) { self.disabled = true; }
    pub fn metrics(&self) -> Arc<PipelineMetrics> { Arc::clone(&self.metrics) }

    /// 5-stage 主路径。Task 9 接入 TurnRunner 时调用。
    pub async fn process(
        &self,
        raw: String,
        meta: CompressionMeta,
        _turn: &Arc<TurnCtx>,
        session: &Arc<SessionCtx>,
    ) -> ProcessedOutput {
        self.metrics.inc_total();

        if self.disabled {
            return ProcessedOutput::Passthrough(raw);
        }

        // ① Normalize
        let normalized = self.normalizer.normalize(&raw);
        let sha = session.store_raw_blob(normalized.as_str()).await;

        // ② Dangerous check
        match self.dangerous.matches(&meta) {
            DangerousMatch::FullRaw(reason) => {
                self.metrics.inc_skipped("dangerous-full-raw");
                tracing::debug!(policy = "dangerous", reason, "full-raw passthrough");
                return ProcessedOutput::Passthrough(normalized.into_inner());
            }
            DangerousMatch::Partial(spec, reason) => {
                match PreserveExecutor::execute(normalized.as_str(), &spec) {
                    CompressOutcome::Compressed { text, dropped_lines, .. } => {
                        self.metrics.inc_compressed("preserve", dropped_lines as u64);
                        tracing::debug!(policy = "dangerous-partial", reason, dropped_lines, "preserved");
                        return ProcessedOutput::Marked {
                            text: text + &format!("<atomcode-ctx dropped=\"{}\" reason=\"{}\" sha256=\"{}\"/>", dropped_lines, reason, hex_short(&sha)),
                            sha256: sha,
                        };
                    }
                    _ => {
                        return ProcessedOutput::Passthrough(normalized.into_inner());
                    }
                }
            }
            DangerousMatch::None => {}
        }

        // ③ Policy dispatch + ④ Compress
        // policy.compress 会消费 normalized，但 Skipped 分支需要返回 normalize 后的文本以保
        // prompt cache deterministic（同输入应得同输出）。所以这里先克隆一份字符串留给 Skipped。
        let normalized_text = normalized.as_str().to_owned();
        let policy = self.policies.get(meta.tool_name);
        let outcome = match policy {
            Some(p) => p.compress(normalized, &meta).await,
            None => {
                let default = self.policies.get("__default__");
                match default {
                    Some(d) => d.compress(normalized, &meta).await,
                    None => CompressOutcome::FallbackRaw("no-policy"),
                }
            }
        };

        // ⑤b Mark + return
        let policy_name = policy.map(|p| p.policy_name()).unwrap_or("default");
        match outcome {
            CompressOutcome::Compressed { text, dropped_lines, reason } => {
                self.metrics.inc_compressed(policy_name, dropped_lines as u64);
                let marker = format!("<atomcode-ctx dropped=\"{}\" reason=\"{}\" sha256=\"{}\"/>", dropped_lines, reason, hex_short(&sha));
                ProcessedOutput::Marked { text: text + &marker, sha256: sha }
            }
            CompressOutcome::Skipped => {
                self.metrics.inc_skipped(policy_name);
                // Skipped 表示输入足够短/无须压缩；返 normalized 文本而非 raw，
                // 让 prompt cache 命中率保持一致（同输入 → 同输出）。
                ProcessedOutput::Passthrough(normalized_text)
            }
            CompressOutcome::FallbackRaw(reason) => {
                self.metrics.inc_fallback(policy_name);
                tracing::warn!(policy = policy_name, reason, "compression fell back to raw");
                ProcessedOutput::Passthrough(raw)
            }
        }
    }
}

fn hex_short(sha: &[u8; 32]) -> String {
    // 取前 8 字节 hex = 16 字符
    sha[..8].iter().map(|b| format!("{:02x}", b)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ctx_pipeline::policy::ContentKind;
    use std::path::PathBuf;
    use tokio_util::sync::CancellationToken;

    fn dummy_meta(tool: &'static str, cmd: Option<&str>) -> CompressionMeta {
        CompressionMeta {
            tool_name: tool,
            command_pattern: cmd.map(|s| s.to_string()),
            target_path: None,
            ctx_window: 200_000,
            turn_budget_remaining: 50_000,
            content_kind: ContentKind::Text,
            exit_code: Some(0),
            is_pre_edit_read: false,
        }
    }

    #[tokio::test]
    async fn pipeline_passthrough_when_disabled() {
        let mut p = ToolOutputPipeline::new(vec![]).unwrap();
        p.disable();
        let session = Arc::new(SessionCtx::new_minimal(PathBuf::from("/")));
        let turn = Arc::new(TurnCtx::new(1, CancellationToken::new(), 0, 0, 0));
        let out = p.process("hello".into(), dummy_meta("Unknown", None), &turn, &session).await;
        assert_eq!(out.into_text(), "hello");
    }

    #[tokio::test]
    async fn pipeline_dangerous_full_raw_passthrough() {
        let p = ToolOutputPipeline::new(vec![]).unwrap();
        let session = Arc::new(SessionCtx::new_minimal(PathBuf::from("/")));
        let turn = Arc::new(TurnCtx::new(1, CancellationToken::new(), 0, 0, 0));
        let out = p.process("diff content".into(), dummy_meta("Bash", Some("git diff src/foo.rs")), &turn, &session).await;
        // git diff is FullRaw → passthrough (normalized) without marker
        assert!(out.into_text().contains("diff content"));
    }
}
