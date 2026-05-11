//! FindPolicy — 仅尾部 truncate（结果 > 50），禁 dedup。

use async_trait::async_trait;
use crate::ctx_pipeline::policy::{CompressionPolicy, CompressionMeta, CompressOutcome};
use crate::ctx_pipeline::normalizer::NormalizedOutput;

pub struct FindPolicy;

const MAX_RESULTS: usize = 50;

#[async_trait]
impl CompressionPolicy for FindPolicy {
    fn policy_name(&self) -> &'static str { "find" }

    async fn compress(&self, input: NormalizedOutput, _meta: &CompressionMeta) -> CompressOutcome {
        let text = input.into_inner();
        let lines: Vec<&str> = text.lines().collect();
        if lines.len() <= MAX_RESULTS {
            return CompressOutcome::Skipped;
        }
        let head: String = lines.iter().take(MAX_RESULTS).copied().collect::<Vec<_>>().join("\n");
        let dropped = lines.len() - MAX_RESULTS;
        CompressOutcome::Compressed { text: head, dropped_lines: dropped, reason: "find-tail-truncate" }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ctx_pipeline::policy::ContentKind;

    #[tokio::test]
    async fn truncates_when_over_50_results() {
        let p = FindPolicy;
        let big: String = (0..120).map(|i| format!("./src/file{}.rs\n", i)).collect();
        let meta = CompressionMeta {
            tool_name: "Find",
            command_pattern: None,
            target_path: None,
            ctx_window: 200_000,
            turn_budget_remaining: 50_000,
            content_kind: ContentKind::Text,
            exit_code: None,
            is_pre_edit_read: false,
        };
        let out = p.compress(NormalizedOutput(big), &meta).await;
        match out {
            CompressOutcome::Compressed { dropped_lines, reason, .. } => {
                assert_eq!(dropped_lines, 70);
                assert_eq!(reason, "find-tail-truncate");
            }
            _ => panic!("expected Compressed"),
        }
    }

    #[tokio::test]
    async fn find_skipped_when_under_50() {
        let p = FindPolicy;
        let small: String = (0..30).map(|i| format!("./src/file{}.rs\n", i)).collect();
        let meta = CompressionMeta {
            tool_name: "Find",
            command_pattern: None,
            target_path: None,
            ctx_window: 200_000,
            turn_budget_remaining: 50_000,
            content_kind: ContentKind::Text,
            exit_code: None,
            is_pre_edit_read: false,
        };
        let out = p.compress(NormalizedOutput(small), &meta).await;
        assert!(matches!(out, CompressOutcome::Skipped));
    }
}
