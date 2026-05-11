//! DefaultPolicy — 尾部 truncate，最保守。

use async_trait::async_trait;
use crate::ctx_pipeline::policy::{CompressionPolicy, CompressionMeta, CompressOutcome};
use crate::ctx_pipeline::normalizer::NormalizedOutput;

pub struct DefaultPolicy;

#[async_trait]
impl CompressionPolicy for DefaultPolicy {
    fn policy_name(&self) -> &'static str { "default" }

    async fn compress(&self, input: NormalizedOutput, meta: &CompressionMeta) -> CompressOutcome {
        let budget = self.budget(meta).min(meta.turn_budget_remaining);
        let text = input.into_inner();
        let bytes = text.len();
        if bytes <= budget {
            return CompressOutcome::Skipped;
        }
        let lines: Vec<&str> = text.lines().collect();
        // 尾部 truncate：保前 80% budget 字节
        let keep_bytes = budget * 8 / 10;
        let mut accumulated = 0usize;
        let mut keep_lines = 0usize;
        for line in &lines {
            if accumulated + line.len() + 1 > keep_bytes { break; }
            accumulated += line.len() + 1;
            keep_lines += 1;
        }
        let dropped = lines.len().saturating_sub(keep_lines);
        if dropped == 0 {
            return CompressOutcome::Skipped;
        }
        let head: String = lines.iter().take(keep_lines).copied().collect::<Vec<_>>().join("\n");
        CompressOutcome::Compressed { text: head, dropped_lines: dropped, reason: "tail-truncate" }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ctx_pipeline::policy::ContentKind;

    fn meta(budget: usize) -> CompressionMeta {
        CompressionMeta {
            tool_name: "Bash",
            command_pattern: None,
            target_path: None,
            ctx_window: budget * 10,
            turn_budget_remaining: budget,
            content_kind: ContentKind::Text,
            exit_code: Some(0),
            is_pre_edit_read: false,
        }
    }

    #[tokio::test]
    async fn skipped_when_under_budget() {
        let p = DefaultPolicy;
        let out = p.compress(NormalizedOutput("short\n".into()), &meta(10_000)).await;
        assert!(matches!(out, CompressOutcome::Skipped));
    }

    #[tokio::test]
    async fn truncates_when_over_budget() {
        let p = DefaultPolicy;
        let big: String = (0..10_000).map(|i| format!("line{}\n", i)).collect();
        let out = p.compress(NormalizedOutput(big), &meta(1000)).await;
        match out {
            CompressOutcome::Compressed { dropped_lines, reason, .. } => {
                assert!(dropped_lines > 0);
                assert_eq!(reason, "tail-truncate");
            }
            _ => panic!("expected Compressed"),
        }
    }
}
