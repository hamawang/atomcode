//! SessionCtx — per-session 共享状态。详见 spec § 4.1。
//!
//! Task 2: 装配 AgentLoop 上**可共享**的 session 级字段（Arc / Sender /
//! Clone 类型），让子组件（Task 3+ 引入的 TurnCtx、tool 调度回调）能通过单
//! 一 `Arc<SessionCtx>` 句柄访问，而不再依赖 AgentLoop 的具体 fields。
//!
//! 注：spec § 4.1 草案中提到的若干字段当前在 atomcode 的实际位置：
//! - `read_cache / semantic / file_history / graph / lsp / telemetry`：在
//!   `crate::tool::ToolContext` 内。本 Task 不动 ToolContext。
//! - `conversation / env_snapshot / config`：在 AgentLoop 内以 owned 非 Arc
//!   形态持有，且有多处同步 mutation 路径。把它们迁入 `Arc<SessionCtx>`
//!   需要把所有读写点升级到 `RwLock + .await`，这是 behavior 变更，超出
//!   Task 2 "pure refactor" 边界。留待后续 task。
//!
//! 因此当前 SessionCtx 只装载下列**真正能共享**的字段：
//! - `working_dir`：与 ToolContext 共享同一个 `Arc<RwLock<PathBuf>>`。
//! - `tool_registry`：`Arc<ToolRegistry>`。
//! - `permission_store`：`Arc<std::sync::RwLock<PermissionStore>>`。
//! - `ctx_renderer`：`Arc<dyn CtxBuilder>`（Task 5 改名 `ContextRenderer`）。
//! - `event_tx`：`UnboundedSender<AgentEvent>`（Clone 廉价）。
//! - `raw_blob_store`：`RwLock<LruCache>`（Task 1 引入；Task 6 后正式启用）。

use std::sync::Arc;
use tokio::sync::RwLock;
use std::path::PathBuf;
use lru::LruCache;
use std::num::NonZeroUsize;

use crate::ctx::CtxBuilder;
use crate::tool::{PermissionStore, ToolRegistry};

/// Per-session 共享状态。AgentLoop 持 `Arc<SessionCtx>`。
pub struct SessionCtx {
    /// Working directory snapshot — 与 `ToolContext.working_dir` 通过同一个
    /// `Arc` 共享 storage。任何 `/cd` 写入都会反映在双方。
    pub working_dir: Arc<RwLock<PathBuf>>,

    /// 工具注册表。原 AgentLoop 用 `Arc<ToolRegistry>`，原 Arc 共享进来。
    pub tool_registry: Arc<ToolRegistry>,

    /// 权限决策仓库。原 AgentLoop 是 `Arc<std::sync::RwLock<PermissionStore>>`，
    /// 原 Arc 共享进来。保留 `std::sync::RwLock`（非 tokio）是因为多处
    /// `try_read` / `try_write` 是同步路径，behavior 一致。
    pub permission_store: Arc<std::sync::RwLock<PermissionStore>>,

    /// 上下文构造策略。原 AgentLoop 是 `Arc<dyn CtxBuilder>`，原 Arc 共享。
    /// 字段名先用 `ctx_renderer`（plan 过渡名）；Task 5 一并改 trait 名。
    pub ctx_renderer: Arc<dyn CtxBuilder>,

    /// 事件 tx → UI。原 AgentLoop 是 `mpsc::UnboundedSender<AgentEvent>`，
    /// clone 廉价（内部 Arc）。
    pub event_tx: tokio::sync::mpsc::UnboundedSender<crate::agent::AgentEvent>,

    /// Raw blob LRU — 工具输出归档（Task 1 引入；Task 6 后才正式使用）。
    pub raw_blob_store: RwLock<LruCache<[u8; 32], Arc<str>>>,
}

impl SessionCtx {
    /// 完整构造器。`AgentLoop::new` 在装配 agent struct 之前调用。
    pub fn new(
        working_dir: Arc<RwLock<PathBuf>>,
        tool_registry: Arc<ToolRegistry>,
        permission_store: Arc<std::sync::RwLock<PermissionStore>>,
        ctx_renderer: Arc<dyn CtxBuilder>,
        event_tx: tokio::sync::mpsc::UnboundedSender<crate::agent::AgentEvent>,
    ) -> Self {
        Self {
            working_dir,
            tool_registry,
            permission_store,
            ctx_renderer,
            event_tx,
            raw_blob_store: RwLock::new(LruCache::new(NonZeroUsize::new(256).unwrap())),
        }
    }

    /// 测试 / Task 1 兼容用最小构造器。生产路径走 [`Self::new`]。
    #[cfg(test)]
    pub fn new_minimal(working_dir: PathBuf) -> Self {
        use crate::config::provider::ProviderConfig;
        let ephemeral_provider = ProviderConfig {
            provider_type: String::new(),
            api_key: None,
            model: String::new(),
            base_url: None,
            system_prompt: None,
            user_agent: None,
            context_window: 128_000,
            max_tokens: None,
            thinking_type: None,
            thinking_keep: None,
            reasoning_history: None,
            thinking_enabled: None,
            thinking_budget: None,
            skip_tls_verify: false,
            ephemeral: true,
        };
        // 测试场景的 dummy sender；接收端立即 drop，send 会失败但不 panic。
        let (event_tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        Self::new(
            Arc::new(RwLock::new(working_dir)),
            Arc::new(ToolRegistry::new()),
            Arc::new(std::sync::RwLock::new(PermissionStore::new())),
            crate::ctx::for_provider(&ephemeral_provider),
            event_tx,
        )
    }

    /// 把 normalized 内容按 sha256 哈希存入 raw_blob_store，返回 hash。
    /// Task 6 才会有外部调用者；现在留下完整实现以便后续接入。
    pub async fn store_raw_blob(&self, normalized: &str) -> [u8; 32] {
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        hasher.update(normalized.as_bytes());
        let hash: [u8; 32] = hasher.finalize().into();
        self.raw_blob_store.write().await.put(hash, Arc::from(normalized));
        hash
    }

    /// 取回 raw blob（命中即提到 LRU 头部）。
    pub async fn get_raw_blob(&self, sha: &[u8; 32]) -> Option<Arc<str>> {
        self.raw_blob_store.write().await.get(sha).cloned()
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

    #[tokio::test]
    async fn session_ctx_store_and_get_raw_blob_round_trips() {
        let ctx = SessionCtx::new_minimal(PathBuf::from("/"));
        let hash = ctx.store_raw_blob("hello").await;
        let got = ctx.get_raw_blob(&hash).await.expect("blob present");
        assert_eq!(got.as_ref(), "hello");
    }
}
