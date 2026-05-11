//! SessionCtx — per-session 共享状态。详见 spec § 4.1。

use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::RwLock;
use lru::LruCache;
use std::num::NonZeroUsize;

// 临时类型占位 — 实际接入由后续 task 完成
pub struct PlaceholderTelemetry;
pub struct PlaceholderConfig;

pub struct SessionCtx {
    pub working_dir: RwLock<PathBuf>,
    pub raw_blob_store: RwLock<LruCache<[u8; 32], Arc<str>>>,
    // 其他字段在 Task 2 接入 AgentLoop 时填充
}

impl SessionCtx {
    pub fn new_minimal(working_dir: PathBuf) -> Self {
        Self {
            working_dir: RwLock::new(working_dir),
            raw_blob_store: RwLock::new(LruCache::new(NonZeroUsize::new(256).unwrap())),
        }
    }

    pub async fn store_raw_blob(&self, _normalized: &str) -> [u8; 32] {
        // Task 6 完整实现
        [0u8; 32]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn session_ctx_new_minimal_holds_working_dir() {
        let ctx = SessionCtx::new_minimal(PathBuf::from("/tmp/foo"));
        let wd = ctx.working_dir.read().await;
        assert_eq!(*wd, PathBuf::from("/tmp/foo"));
    }

    #[tokio::test]
    async fn session_ctx_raw_blob_store_default_capacity() {
        let ctx = SessionCtx::new_minimal(PathBuf::from("/"));
        let store = ctx.raw_blob_store.read().await;
        assert_eq!(store.cap().get(), 256);
    }
}
