//! SessionCtx — per-session 共享状态。详见 spec § 4.1。
//!
//! Task 4 起，SessionCtx 收下了原本错位挂在 `ToolContext` 上的 7 个 session
//! 级字段（semantic / file_history / graph / read_cache / telemetry / lsp /
//! 以及 working_dir 的 canonical 副本）。`ToolContext` 自此降级为三引用聚
//! 合体 `{session, turn, call}`，不再 derive `Clone`（G2）。
//!
//! Task 2 阶段挂入的字段：
//! - `working_dir`：与 `ToolContext.session.working_dir` 共享同一个 Arc。
//! - `tool_registry`：`Arc<ToolRegistry>`。
//! - `permission_store`：`Arc<std::sync::RwLock<PermissionStore>>`。
//! - `ctx_renderer`：`Arc<dyn ContextRenderer>`（Task 5 改名 `ContextRenderer`）。
//! - `event_tx`：`UnboundedSender<AgentEvent>`（送给 UI 的会话总线，clone
//!   廉价）。**注意**这条总线是 session 维度（AgentEvent），跟 `CallMeta`
//!   里那个 per-tool-call 的 `UnboundedSender<TurnEvent>` 不是同一个。
//! - `raw_blob_store`：`RwLock<LruCache>`（Task 1 引入；Task 6 后正式启用）。
//!
//! Task 4 新挂入的 7 个 session 字段：semantic / file_history / graph /
//! read_cache / first_error_signatures 之外的 first-class 数据源 — 详见
//! 各字段 doc。

use std::sync::Arc;
use tokio::sync::{Mutex, RwLock};
use std::path::PathBuf;
use lru::LruCache;
use std::num::NonZeroUsize;

use crate::ctx::ContextRenderer;
use crate::ctx_pipeline::ToolOutputPipeline;
use crate::tool::{file_history, PermissionStore, ReadCacheEntry, ReadCacheKey, ToolRegistry};

/// Per-session 共享状态。AgentLoop 持 `Arc<SessionCtx>`。
pub struct SessionCtx {
    /// Working directory snapshot — 与 `ToolContext.session.working_dir`
    /// 通过同一个 `Arc` 共享 storage。任何 `/cd` 写入都会反映在双方。
    pub working_dir: Arc<RwLock<PathBuf>>,

    /// 工具注册表。原 AgentLoop 用 `Arc<ToolRegistry>`，原 Arc 共享进来。
    pub tool_registry: Arc<ToolRegistry>,

    /// 权限决策仓库。原 AgentLoop 是 `Arc<std::sync::RwLock<PermissionStore>>`，
    /// 原 Arc 共享进来。保留 `std::sync::RwLock`（非 tokio）是因为多处
    /// `try_read` / `try_write` 是同步路径，behavior 一致。
    pub permission_store: Arc<std::sync::RwLock<PermissionStore>>,

    /// 上下文构造策略。原 AgentLoop 是 `Arc<dyn ContextRenderer>`，原 Arc 共享。
    /// 字段名先用 `ctx_renderer`（plan 过渡名）；Task 5 一并改 trait 名。
    pub ctx_renderer: Arc<dyn ContextRenderer>,

    /// 事件 tx → UI。原 AgentLoop 是 `mpsc::UnboundedSender<AgentEvent>`，
    /// clone 廉价（内部 Arc）。
    pub event_tx: tokio::sync::mpsc::UnboundedSender<crate::agent::AgentEvent>,

    /// Raw blob LRU — 工具输出归档（Task 1 引入；Task 6 后才正式使用）。
    pub raw_blob_store: RwLock<LruCache<[u8; 32], Arc<str>>>,

    /// 语义搜索器。原 `ToolContext.semantic`，Task 4 迁入。
    pub semantic: Arc<Mutex<crate::semantic::SemanticSearcher>>,

    /// 文件读写历史，用于诊断 / 防回放。原 `ToolContext.file_history`，
    /// Task 4 迁入。
    pub file_history: Arc<Mutex<file_history::FileHistory>>,

    /// 代码图（symbol / 调用关系）。原 `ToolContext.graph`，Task 4 迁入。
    pub graph: Arc<RwLock<crate::graph::CodeGraph>>,

    /// read_file 输出缓存。原 `ToolContext.read_cache`，Task 4 迁入。
    pub read_cache: Arc<RwLock<std::collections::HashMap<ReadCacheKey, ReadCacheEntry>>>,

    /// 共享 telemetry 句柄（disabled 时也是 Some，不会 None）。原
    /// `ToolContext.telemetry`，Task 4 迁入。
    pub telemetry: Arc<atomcode_telemetry::Telemetry>,

    /// LSP 管理器。`None` 时表示禁用 LSP。原 `ToolContext.lsp`，Task 4 迁入。
    pub lsp: Option<Arc<crate::lsp::manager::LspManager>>,

    /// Tool 输出压缩 pipeline。Task 9 引入：每次 tool execute 之后由
    /// `TurnRunner` 调 `pipeline.process` 处理工具输出，再写入 conversation。
    /// 构造期一次性装配（policies 注册），所有 turn 共享同一个 Arc。
    pub tool_output_pipeline: Arc<ToolOutputPipeline>,
}

impl SessionCtx {
    /// 完整构造器。`AgentLoop::new` 在装配 agent struct 之前调用。
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        working_dir: Arc<RwLock<PathBuf>>,
        tool_registry: Arc<ToolRegistry>,
        permission_store: Arc<std::sync::RwLock<PermissionStore>>,
        ctx_renderer: Arc<dyn ContextRenderer>,
        event_tx: tokio::sync::mpsc::UnboundedSender<crate::agent::AgentEvent>,
        semantic: Arc<Mutex<crate::semantic::SemanticSearcher>>,
        file_history: Arc<Mutex<file_history::FileHistory>>,
        graph: Arc<RwLock<crate::graph::CodeGraph>>,
        read_cache: Arc<RwLock<std::collections::HashMap<ReadCacheKey, ReadCacheEntry>>>,
        telemetry: Arc<atomcode_telemetry::Telemetry>,
        lsp: Option<Arc<crate::lsp::manager::LspManager>>,
        tool_output_pipeline: Arc<ToolOutputPipeline>,
    ) -> Self {
        Self {
            working_dir,
            tool_registry,
            permission_store,
            ctx_renderer,
            event_tx,
            raw_blob_store: RwLock::new(LruCache::new(NonZeroUsize::new(256).unwrap())),
            semantic,
            file_history,
            graph,
            read_cache,
            telemetry,
            lsp,
            tool_output_pipeline,
        }
    }

    /// 通知 LSP 文件已变更（write/edit/search_replace 工具的便捷封装）。
    /// 原 `ToolContext::notify_lsp_file_changed`，随 `lsp` 字段一起迁入。
    pub async fn notify_lsp_file_changed(&self, path: &std::path::Path, content: &str) {
        if let Some(ref lsp) = self.lsp {
            if let Err(e) = lsp.notify_file_changed(path, content).await {
                eprintln!(
                    "[lsp] Failed to refresh diagnostics for {}: {}",
                    path.display(),
                    e
                );
            }
        }
    }

    /// 测试 / Task 1 兼容用最小构造器。生产路径走 [`Self::new`]。
    ///
    /// Task 9：从 `#[cfg(test)]` 改为公开，让 integration tests
    /// (`tests/pipeline_integration.rs` 等) 也能复用。生产代码仍应走
    /// [`Self::new`] —— `new_minimal` 默认装配的是空 pipeline / 临时
    /// telemetry / 临时 session_id，没有真实 LLM / hook / lsp 资源。
    pub fn new_minimal(working_dir: PathBuf) -> Self {
        Self::new_minimal_with_session_id(working_dir, "default")
    }

    /// 测试用最小构造器（指定 session_id，用于 file_history 命名）。
    /// Task 9 起也对外暴露，理由同 [`Self::new_minimal`]。
    pub fn new_minimal_with_session_id(working_dir: PathBuf, session_id: &str) -> Self {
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
        // Task 9：测试 pipeline 默认空（无 policies / dangerous 仅 builtin）；
        // 走 `__default__` miss → FallbackRaw passthrough。如测试需要真实压缩
        // 行为，自行构造 `ToolOutputPipeline::new(...)` 然后用 `Self::new`。
        // Task 12：pipeline 现持有 telemetry 句柄，测试场景共享同一个
        // disabled_telemetry（no-op），不写 mpsc / 不分配 device_id。
        let telemetry = disabled_telemetry();
        let pipeline = Arc::new(
            ToolOutputPipeline::new(Vec::new(), telemetry.clone())
                .expect("empty pipeline must construct"),
        );
        Self::new(
            Arc::new(RwLock::new(working_dir)),
            Arc::new(ToolRegistry::new()),
            Arc::new(std::sync::RwLock::new(PermissionStore::new())),
            crate::ctx::for_provider(&ephemeral_provider),
            event_tx,
            Arc::new(Mutex::new(crate::semantic::SemanticSearcher::new())),
            Arc::new(Mutex::new(file_history::FileHistory::new(session_id))),
            Arc::new(RwLock::new(crate::graph::CodeGraph::new())),
            Arc::new(RwLock::new(std::collections::HashMap::new())),
            telemetry,
            None,
            pipeline,
        )
    }

    /// 把原始工具输出按 sha256 哈希存入 raw_blob_store，返回 hash。
    /// Task 6 起带 5MB 软上限：累加 store 内所有 value 字节，超 cap 即 pop_lru
    /// 直到低于上限，再 put 新 blob。
    pub async fn store_raw_blob(&self, raw: &str) -> [u8; 32] {
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        hasher.update(raw.as_bytes());
        let hash: [u8; 32] = hasher.finalize().into();
        let mut store = self.raw_blob_store.write().await;

        // 软上限：累加 store 内所有 value 字节，超 5MB 时 pop_lru 直到低于上限
        let new_blob_len = raw.len();
        let mut current_size: usize = store.iter().map(|(_, v)| v.len()).sum();
        while current_size + new_blob_len > RAW_BLOB_SIZE_CAP_BYTES && !store.is_empty() {
            if let Some((_, v)) = store.pop_lru() {
                current_size = current_size.saturating_sub(v.len());
            }
        }

        store.put(hash, Arc::from(raw));
        hash
    }

    pub fn raw_blob_ref(&self, sha: &[u8; 32]) -> String {
        format!("sha256:{}", hex_full(sha))
    }

    /// 显式收缩：把 store 缩到 `keep_recent` 条以内（保留 LRU 头部）。
    /// Compactor / 主动驱逐路径使用。
    pub async fn drop_old_blobs(&self, keep_recent: usize) {
        let mut store = self.raw_blob_store.write().await;
        while store.len() > keep_recent {
            store.pop_lru();
        }
    }

    /// 取回 raw blob（命中即提到 LRU 头部）。
    pub async fn get_raw_blob(&self, sha: &[u8; 32]) -> Option<Arc<str>> {
        self.raw_blob_store.write().await.get(sha).cloned()
    }

    pub async fn get_raw_blob_ref(&self, raw_ref: &str) -> Option<Arc<str>> {
        let hex = raw_ref.strip_prefix("sha256:")?;
        let sha = parse_sha256_hex(hex)?;
        self.get_raw_blob(&sha).await
    }
}

/// raw_blob_store 软上限（字节）。超过即按 LRU 顺序淘汰旧 blob。
const RAW_BLOB_SIZE_CAP_BYTES: usize = 5 * 1024 * 1024;

fn hex_full(sha: &[u8; 32]) -> String {
    sha.iter().map(|b| format!("{:02x}", b)).collect()
}

fn parse_sha256_hex(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (idx, chunk) in hex.as_bytes().chunks_exact(2).enumerate() {
        let s = std::str::from_utf8(chunk).ok()?;
        out[idx] = u8::from_str_radix(s, 16).ok()?;
    }
    Some(out)
}

/// 构造一个 disabled (no-op) telemetry 句柄。测试与 `ToolContext::new`
/// 这种没真实 telemetry 配置的场景使用。`crate::tool::disabled_telemetry`
/// 是同源实现，两边等价（暂时双份留着，等 ToolContext 完全脱钩后再合并）。
pub(crate) fn disabled_telemetry() -> Arc<atomcode_telemetry::Telemetry> {
    let cfg = atomcode_telemetry::ResolvedConfig {
        state: atomcode_telemetry::TelemetryState::Disabled("default"),
        endpoint: "http://localhost/v1/events".into(),
        atomcode_dir: std::path::PathBuf::from("/tmp"),
    };
    atomcode_telemetry::Telemetry::init(cfg, env!("CARGO_PKG_VERSION").into())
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

    #[tokio::test]
    async fn raw_blob_size_cap_evicts_oldest() {
        let ctx = SessionCtx::new_minimal(PathBuf::from("/"));
        // 三个 2MB+1 的 blob，内容仅末位字节不同 → hash 互异；
        // 累加 6MB+3 > 5MB 上限，触发 LRU 淘汰。
        let big1 = format!("{}A", "x".repeat(2 * 1024 * 1024));
        let big2 = format!("{}B", "x".repeat(2 * 1024 * 1024));
        let big3 = format!("{}C", "x".repeat(2 * 1024 * 1024));

        let h1 = ctx.store_raw_blob(&big1).await;
        let h2 = ctx.store_raw_blob(&big2).await;
        let h3 = ctx.store_raw_blob(&big3).await;

        assert_ne!(h1, h2);
        assert_ne!(h2, h3);

        let store = ctx.raw_blob_store.read().await;
        let total: usize = store.iter().map(|(_, v)| v.len()).sum();
        assert!(total <= 5 * 1024 * 1024, "size {} exceeds cap", total);
    }

    #[tokio::test]
    async fn drop_old_blobs_keeps_recent() {
        let ctx = SessionCtx::new_minimal(PathBuf::from("/"));
        for i in 0..10 {
            ctx.store_raw_blob(&format!("blob-{}", i)).await;
        }
        ctx.drop_old_blobs(3).await;
        assert_eq!(ctx.raw_blob_store.read().await.len(), 3);
    }
}
