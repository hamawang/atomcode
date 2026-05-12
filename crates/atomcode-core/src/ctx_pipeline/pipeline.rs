//! ToolOutputPipeline 主结构。详见 spec § 4.4。

use crate::ctx_pipeline::{
    dangerous::{DangerousMatch, DangerousMatcher},
    dangerous_rules::builtin_registry,
    marker::{format_complete_raw_marker, format_partial_marker},
    metrics::PipelineMetrics,
    normalizer::Normalizer,
    policy::{CompressOutcome, CompressionMeta, CompressionPolicy},
    preserve::PreserveExecutor,
};
use crate::session_ctx::SessionCtx;
use crate::turn_ctx::TurnCtx;
use atomcode_telemetry::Telemetry;
use std::collections::HashMap;
use std::sync::Arc;

pub struct ToolOutputPipeline {
    pub(crate) policies: Arc<HashMap<&'static str, Arc<dyn CompressionPolicy>>>,
    pub(crate) normalizer: Arc<Normalizer>,
    pub(crate) dangerous: Arc<DangerousMatcher>,
    pub(crate) metrics: Arc<PipelineMetrics>,
    pub(crate) disabled: bool,
    /// Telemetry 句柄，用于发结构化日志事件（`ctx.pipeline_init` /
    /// `ctx.compressed` / `ctx.fallback`）。`atomcode-telemetry` 当前
    /// 是 6+1 固定 schema 的封闭 Event 枚举，不接受动态 event name，
    /// 因此本 pipeline 通过 `tracing::info!(target = "atomcode::ctx_pipeline", ...)`
    /// 发结构化日志（生产环境可由 OTel/journald 桥接 tracing 进入观测
    /// 系统）。保留 Arc 字段是为了未来 atomcode-telemetry 扩出
    /// 通用 event API 时只需改 1 处。
    pub(crate) telemetry: Arc<Telemetry>,
}

#[derive(Debug)]
pub enum ProcessedOutput {
    Passthrough(String),
    Marked { text: String, raw_ref: String },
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
    pub fn new(
        policies_vec: Vec<(&'static str, Arc<dyn CompressionPolicy>)>,
        telemetry: Arc<Telemetry>,
    ) -> Result<Self, PipelineInitError> {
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
        let dangerous_count = dangerous_registry
            .by_tool
            .values()
            .map(|r| r.sub_patterns.len() + r.content_predicates.len())
            .sum::<usize>();
        // ctx.pipeline_init —— 通过 tracing 发结构化事件（atomcode-telemetry
        // schema 不可扩，故走 tracing target = "atomcode::ctx_pipeline"）。
        // 同时打 telemetry 启用状态，便于观察"发出 event 是否可达"。
        tracing::info!(
            target: "atomcode::ctx_pipeline",
            event = "pipeline_init",
            policies = n,
            dangerous_patterns = dangerous_count,
            disabled,
            telemetry_enabled = telemetry.is_enabled(),
            "ctx pipeline initialized"
        );
        Ok(Self {
            policies: Arc::new(policies),
            normalizer: Arc::new(Normalizer::builtin()),
            dangerous: Arc::new(DangerousMatcher::new(dangerous_registry)),
            metrics: Arc::new(PipelineMetrics::new()),
            disabled,
            telemetry,
        })
    }

    pub fn disable(&mut self) {
        self.disabled = true;
    }
    pub fn metrics(&self) -> Arc<PipelineMetrics> {
        Arc::clone(&self.metrics)
    }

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
            self.metrics.record_bytes(raw.len(), raw.len());
            return ProcessedOutput::Passthrough(raw);
        }

        let sha = session.store_raw_blob(&raw).await;
        let raw_ref = session.raw_blob_ref(&sha);

        // ① Normalize. Semantic replacement is limited to low-risk command
        // output; source/config/search observations only get ANSI cleanup.
        let normalized = if allow_semantic_normalization(&meta) {
            self.normalizer.normalize(&raw)
        } else {
            self.normalizer.normalize_lossless(&raw)
        };

        // ② Dangerous check
        match self.dangerous.matches(&meta) {
            DangerousMatch::FullRaw(reason) => {
                self.metrics.inc_skipped("dangerous-full-raw");
                tracing::debug!(policy = "dangerous", reason, "full-raw passthrough");
                return complete_raw_or_partial(raw, raw_ref, reason, &meta, &self.metrics);
            }
            DangerousMatch::Partial(spec, reason) => {
                match PreserveExecutor::execute(normalized.as_str(), &spec) {
                    CompressOutcome::Compressed {
                        text,
                        dropped_lines,
                        ..
                    } => {
                        self.metrics
                            .inc_compressed("preserve", dropped_lines as u64);
                        tracing::info!(
                            target: "atomcode::ctx_pipeline",
                            event = "compressed",
                            policy = "preserve",
                            reason,
                            dropped_lines,
                            "dangerous-partial preserve compression"
                        );
                        let marker = format_partial_marker(&raw_ref, dropped_lines, reason);
                        let final_text = text + &marker;
                        self.metrics.record_bytes(raw.len(), final_text.len());
                        self.metrics.inc_partial();
                        return ProcessedOutput::Marked {
                            text: final_text,
                            raw_ref,
                        };
                    }
                    _ => {
                        return complete_raw_or_partial(
                            raw,
                            raw_ref,
                            "preserve-fallback",
                            &meta,
                            &self.metrics,
                        );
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
        // 已在 telemetry pipeline 内的标记：若 telemetry 启用，事件会经
        // tracing → OTel/Datadog 桥接发出；否则仅做本地 tracing。
        let tel_on = self.telemetry.is_enabled();
        match outcome {
            CompressOutcome::Compressed {
                text,
                dropped_lines,
                reason,
            } => {
                self.metrics
                    .inc_compressed(policy_name, dropped_lines as u64);
                tracing::info!(
                    target: "atomcode::ctx_pipeline",
                    event = "compressed",
                    policy = policy_name,
                    reason,
                    dropped_lines,
                    telemetry_enabled = tel_on,
                    "tool output compressed"
                );
                let marker = format_partial_marker(&raw_ref, dropped_lines, reason);
                let final_text = text + &marker;
                self.metrics.record_bytes(raw.len(), final_text.len());
                self.metrics.inc_partial();
                ProcessedOutput::Marked {
                    text: final_text,
                    raw_ref,
                }
            }
            CompressOutcome::Skipped => {
                self.metrics.inc_skipped(policy_name);
                // Skipped 不发 event（reduce noise，仅 metrics 计数）。
                // Skipped 表示输入足够短/无须压缩；返 normalized 文本而非 raw，
                // 让 prompt cache 命中率保持一致（同输入 → 同输出）。
                self.metrics.record_bytes(raw.len(), normalized_text.len());
                ProcessedOutput::Passthrough(normalized_text)
            }
            CompressOutcome::FallbackRaw(reason) => {
                self.metrics.inc_fallback(policy_name);
                tracing::warn!(
                    target: "atomcode::ctx_pipeline",
                    event = "fallback",
                    policy = policy_name,
                    reason,
                    telemetry_enabled = tel_on,
                    "compression fell back to raw"
                );
                complete_raw_or_partial(raw, raw_ref, reason, &meta, &self.metrics)
            }
        }
    }
}

fn complete_raw_or_partial(
    raw: String,
    raw_ref: String,
    reason: &str,
    meta: &CompressionMeta,
    metrics: &PipelineMetrics,
) -> ProcessedOutput {
    let budget = complete_raw_budget(meta);
    if raw.len() <= budget {
        let marker = format_complete_raw_marker(&raw_ref, reason);
        let final_len = raw.len() + marker.len();
        metrics.record_bytes(raw.len(), final_len);
        metrics.inc_complete();
        return ProcessedOutput::Marked {
            text: raw + &marker,
            raw_ref,
        };
    }

    let (partial, dropped_lines) = recoverable_head_tail(&raw, budget);
    let partial_reason = format!("{reason}-over-budget");
    let marker = format_partial_marker(&raw_ref, dropped_lines, &partial_reason);
    let final_len = partial.len() + marker.len();
    metrics.record_bytes(raw.len(), final_len);
    metrics.inc_partial();
    ProcessedOutput::Marked {
        text: partial + &marker,
        raw_ref,
    }
}

fn complete_raw_budget(meta: &CompressionMeta) -> usize {
    (meta.ctx_window / 10).clamp(8_000, 64_000)
}

fn recoverable_head_tail(raw: &str, budget: usize) -> (String, usize) {
    let chars: Vec<char> = raw.chars().collect();
    if chars.len() <= budget {
        return (raw.to_string(), 0);
    }

    let head_len = budget * 2 / 3;
    let tail_len = budget.saturating_sub(head_len);
    let head: String = chars[..head_len.min(chars.len())].iter().collect();
    let tail_start = chars.len().saturating_sub(tail_len);
    let tail: String = chars[tail_start..].iter().collect();
    let total_lines = raw.lines().count();
    let kept_lines = head.lines().count() + tail.lines().count();
    let dropped_lines = total_lines.saturating_sub(kept_lines);
    (
        format!("{head}\n[... partial raw output omitted; use read_tool_output with raw_ref from atomcode-ctx marker ...]\n{tail}"),
        dropped_lines,
    )
}

fn allow_semantic_normalization(meta: &CompressionMeta) -> bool {
    if !matches!(
        meta.content_kind,
        crate::ctx_pipeline::policy::ContentKind::Text
    ) {
        return false;
    }
    if meta.tool_name != "Bash" && meta.tool_name != "__default__" {
        return false;
    }
    let Some(command) = meta.command_pattern.as_deref() else {
        return meta.tool_name == "__default__";
    };
    !matches!(
        command.split_whitespace().next(),
        Some("git" | "rg" | "grep" | "cargo" | "npm" | "pnpm" | "yarn" | "pytest" | "go" | "mvn")
    )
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

    fn test_telemetry() -> Arc<atomcode_telemetry::Telemetry> {
        // 测试只需 disabled telemetry：track() 立刻 no-op，不写 mpsc / 不分配
        // device_id；与 `SessionCtx::new_minimal` 一致。
        let cfg = atomcode_telemetry::ResolvedConfig {
            state: atomcode_telemetry::TelemetryState::Disabled("test"),
            endpoint: "http://localhost/v1/events".into(),
            atomcode_dir: std::path::PathBuf::from("/tmp"),
        };
        atomcode_telemetry::Telemetry::init(cfg, env!("CARGO_PKG_VERSION").into())
    }

    #[tokio::test]
    async fn pipeline_passthrough_when_disabled() {
        let mut p = ToolOutputPipeline::new(vec![], test_telemetry()).unwrap();
        p.disable();
        let session = Arc::new(SessionCtx::new_minimal(PathBuf::from("/")));
        let turn = Arc::new(TurnCtx::new(1, CancellationToken::new(), 0, 0, 0));
        let out = p
            .process("hello".into(), dummy_meta("Unknown", None), &turn, &session)
            .await;
        assert_eq!(out.into_text(), "hello");
    }

    #[tokio::test]
    async fn pipeline_dangerous_full_raw_passthrough() {
        let p = ToolOutputPipeline::new(vec![], test_telemetry()).unwrap();
        let session = Arc::new(SessionCtx::new_minimal(PathBuf::from("/")));
        let turn = Arc::new(TurnCtx::new(1, CancellationToken::new(), 0, 0, 0));
        let out = p
            .process(
                "diff content".into(),
                dummy_meta("Bash", Some("git diff src/foo.rs")),
                &turn,
                &session,
            )
            .await;
        // git diff is FullRaw → passthrough (normalized) without marker
        assert!(out.into_text().contains("diff content"));
    }
}
