//! CompressionPolicy trait 和相关类型。详见 spec § 4.5。

use async_trait::async_trait;
use std::path::PathBuf;
use crate::ctx_pipeline::normalizer::NormalizedOutput;

#[async_trait]
pub trait CompressionPolicy: Send + Sync {
    async fn compress(
        &self,
        input: NormalizedOutput,
        meta: &CompressionMeta,
    ) -> CompressOutcome;

    fn policy_name(&self) -> &'static str;

    fn budget(&self, meta: &CompressionMeta) -> usize {
        meta.ctx_window / 10
    }
}

pub enum CompressOutcome {
    Compressed { text: String, dropped_lines: usize, reason: &'static str },
    Skipped,
    FallbackRaw(&'static str),
}

#[derive(Debug, Clone)]
pub enum ContentKind {
    Text, Json, Binary, Markdown,
}

pub struct CompressionMeta {
    pub tool_name: &'static str,
    pub command_pattern: Option<String>,
    pub target_path: Option<PathBuf>,
    pub ctx_window: usize,
    pub turn_budget_remaining: usize,
    pub content_kind: ContentKind,
    pub exit_code: Option<i32>,
    pub is_pre_edit_read: bool,
}
