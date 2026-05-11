//! GrepPolicy — 仅尾部 truncate（行数 > 200），禁 group/dedup。

use async_trait::async_trait;
use crate::ctx_pipeline::policy::{CompressionPolicy, CompressionMeta, CompressOutcome};
use crate::ctx_pipeline::normalizer::NormalizedOutput;

pub struct GrepPolicy;

const MAX_LINES: usize = 200;

#[async_trait]
impl CompressionPolicy for GrepPolicy {
    fn policy_name(&self) -> &'static str { "grep" }

    async fn compress(&self, input: NormalizedOutput, _meta: &CompressionMeta) -> CompressOutcome {
        let text = input.into_inner();
        // --count mode 输出极短，Skipped 由 length 判断兜底
        let lines: Vec<&str> = text.lines().collect();
        if lines.len() <= MAX_LINES {
            return CompressOutcome::Skipped;
        }
        let head: String = lines.iter().take(MAX_LINES).copied().collect::<Vec<_>>().join("\n");
        let dropped = lines.len() - MAX_LINES;
        CompressOutcome::Compressed { text: head, dropped_lines: dropped, reason: "grep-tail-truncate" }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ctx_pipeline::policy::ContentKind;

    fn meta() -> CompressionMeta {
        CompressionMeta {
            tool_name: "Grep",
            command_pattern: None,
            target_path: None,
            ctx_window: 200_000,
            turn_budget_remaining: 50_000,
            content_kind: ContentKind::Text,
            exit_code: None,
            is_pre_edit_read: false,
        }
    }

    #[tokio::test]
    async fn truncates_when_over_200_lines() {
        let p = GrepPolicy;
        let big: String = (0..500).map(|i| format!("src/foo.rs:{}: bar\n", i)).collect();
        let out = p.compress(NormalizedOutput(big), &meta()).await;
        match out {
            CompressOutcome::Compressed { dropped_lines, reason, .. } => {
                assert_eq!(dropped_lines, 300);
                assert_eq!(reason, "grep-tail-truncate");
            }
            _ => panic!("expected Compressed"),
        }
    }

    #[tokio::test]
    async fn skipped_when_under_200() {
        let p = GrepPolicy;
        let small: String = (0..100).map(|i| format!("src/foo.rs:{}: bar\n", i)).collect();
        let out = p.compress(NormalizedOutput(small), &meta()).await;
        assert!(matches!(out, CompressOutcome::Skipped));
    }
}
