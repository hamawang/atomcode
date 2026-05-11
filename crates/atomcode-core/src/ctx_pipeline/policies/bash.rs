//! BashPolicy — dangerous miss 时走默认 tail-truncate，exit_code ≠ 0 时 FallbackRaw。

use async_trait::async_trait;
use crate::ctx_pipeline::policy::{CompressionPolicy, CompressionMeta, CompressOutcome};
use crate::ctx_pipeline::normalizer::NormalizedOutput;
use crate::ctx_pipeline::policies::default::DefaultPolicy;

pub struct BashPolicy;

#[async_trait]
impl CompressionPolicy for BashPolicy {
    fn policy_name(&self) -> &'static str { "bash" }

    async fn compress(&self, input: NormalizedOutput, meta: &CompressionMeta) -> CompressOutcome {
        if meta.exit_code != Some(0) {
            return CompressOutcome::FallbackRaw("nonzero-exit");
        }
        // dangerous match miss 时复用 default truncate
        DefaultPolicy.compress(input, meta).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ctx_pipeline::policy::ContentKind;

    fn meta_with_exit(exit: i32) -> CompressionMeta {
        CompressionMeta {
            tool_name: "Bash",
            command_pattern: Some("ls".into()),
            target_path: None,
            ctx_window: 200_000,
            turn_budget_remaining: 10_000,
            content_kind: ContentKind::Text,
            exit_code: Some(exit),
            is_pre_edit_read: false,
        }
    }

    #[tokio::test]
    async fn fallback_raw_on_nonzero_exit() {
        let p = BashPolicy;
        let out = p.compress(NormalizedOutput("error".into()), &meta_with_exit(1)).await;
        match out {
            CompressOutcome::FallbackRaw(r) => assert_eq!(r, "nonzero-exit"),
            _ => panic!("expected FallbackRaw"),
        }
    }

    #[tokio::test]
    async fn delegates_to_default_on_zero_exit() {
        let p = BashPolicy;
        let small = "abc\n";
        let out = p.compress(NormalizedOutput(small.into()), &meta_with_exit(0)).await;
        assert!(matches!(out, CompressOutcome::Skipped));
    }
}
