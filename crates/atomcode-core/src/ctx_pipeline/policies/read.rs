//! ReadPolicy — 头 + 尾 truncate；Edit 前置 Read 必须 FallbackRaw。

use async_trait::async_trait;
use crate::ctx_pipeline::policy::{CompressionPolicy, CompressionMeta, CompressOutcome};
use crate::ctx_pipeline::normalizer::NormalizedOutput;

pub struct ReadPolicy;

const HEAD_LINES: usize = 80;
const TAIL_LINES: usize = 80;

#[async_trait]
impl CompressionPolicy for ReadPolicy {
    fn policy_name(&self) -> &'static str { "read" }

    async fn compress(&self, input: NormalizedOutput, meta: &CompressionMeta) -> CompressOutcome {
        if meta.is_pre_edit_read {
            return CompressOutcome::FallbackRaw("pre-edit-read");
        }
        let text = input.into_inner();
        let lines: Vec<&str> = text.lines().collect();
        if lines.len() <= HEAD_LINES + TAIL_LINES {
            return CompressOutcome::Skipped;
        }
        let head = lines.iter().take(HEAD_LINES).copied().collect::<Vec<_>>().join("\n");
        let tail = lines.iter().rev().take(TAIL_LINES).rev().copied().collect::<Vec<_>>().join("\n");
        let dropped = lines.len() - HEAD_LINES - TAIL_LINES;
        let combined = format!("{}\n<atomcode-ctx dropped=\"{}\" reason=\"read-middle-elide\"/>\n{}", head, dropped, tail);
        CompressOutcome::Compressed { text: combined, dropped_lines: dropped, reason: "read-middle-elide" }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ctx_pipeline::policy::ContentKind;

    fn meta(pre_edit: bool) -> CompressionMeta {
        CompressionMeta {
            tool_name: "Read",
            command_pattern: None,
            target_path: None,
            ctx_window: 200_000,
            turn_budget_remaining: 100_000,
            content_kind: ContentKind::Text,
            exit_code: None,
            is_pre_edit_read: pre_edit,
        }
    }

    #[tokio::test]
    async fn fallback_raw_when_pre_edit_read() {
        let p = ReadPolicy;
        let out = p.compress(NormalizedOutput("body".into()), &meta(true)).await;
        match out {
            CompressOutcome::FallbackRaw(r) => assert_eq!(r, "pre-edit-read"),
            _ => panic!("expected FallbackRaw"),
        }
    }

    #[tokio::test]
    async fn truncates_middle_with_marker() {
        let p = ReadPolicy;
        let big: String = (0..300).map(|i| format!("line{}\n", i)).collect();
        let out = p.compress(NormalizedOutput(big), &meta(false)).await;
        match out {
            CompressOutcome::Compressed { text, dropped_lines, .. } => {
                assert!(text.contains("line0"));
                assert!(text.contains("line299"));
                assert!(text.contains("<atomcode-ctx dropped="));
                assert_eq!(dropped_lines, 300 - HEAD_LINES - TAIL_LINES);
            }
            _ => panic!("expected Compressed"),
        }
    }

    #[tokio::test]
    async fn skipped_when_short() {
        let p = ReadPolicy;
        let small: String = (0..50).map(|i| format!("line{}\n", i)).collect();
        let out = p.compress(NormalizedOutput(small), &meta(false)).await;
        assert!(matches!(out, CompressOutcome::Skipped));
    }
}
