//! TurnCtx — per-turn 状态。详见 spec § 4.2。

use std::sync::atomic::AtomicUsize;
use std::sync::Arc;
use tokio::sync::RwLock;
use tokio_util::sync::CancellationToken;
use dashmap::DashMap;
use std::sync::atomic::AtomicU64;

pub type TurnId = u64;

pub struct TurnCtx {
    pub turn_id: TurnId,
    pub cancel: CancellationToken,
    pub ctx_budget_hint: AtomicUsize,
    pub read_budget_tokens: AtomicUsize,
    pub token_budget: AtomicUsize,
    pub first_error_signatures: RwLock<Vec<String>>,
    pub pipeline_metrics: Arc<DashMap<&'static str, AtomicU64>>,
}

impl TurnCtx {
    pub fn new(
        turn_id: TurnId,
        cancel: CancellationToken,
        ctx_budget_hint: usize,
        read_budget_tokens: usize,
        token_budget: usize,
    ) -> Self {
        Self {
            turn_id,
            cancel,
            ctx_budget_hint: AtomicUsize::new(ctx_budget_hint),
            read_budget_tokens: AtomicUsize::new(read_budget_tokens),
            token_budget: AtomicUsize::new(token_budget),
            first_error_signatures: RwLock::new(Vec::new()),
            pipeline_metrics: Arc::new(DashMap::new()),
        }
    }

    /// Cheap placeholder for struct construction. Production paths must
    /// replace with `TurnCtx::new(...)` via `TurnRunner::next_turn_id()`
    /// before any tool execution.
    ///
    /// `turn_id = 0` is reserved for this placeholder; real ids start at 1
    /// (see `TurnRunner::next_turn_id`). All atomics start at 0 so any
    /// accidental read before replacement is obviously wrong — vs
    /// `usize::MAX` which silently looks like "infinite budget" and would
    /// mask the missed replacement.
    pub fn placeholder() -> Self {
        Self::new(0, CancellationToken::new(), 0, 0, 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    #[tokio::test]
    async fn turn_ctx_new_initializes_atomics() {
        let cancel = CancellationToken::new();
        let ctx = TurnCtx::new(42, cancel, 1000, 2000, 3000);
        assert_eq!(ctx.turn_id, 42);
        assert_eq!(ctx.ctx_budget_hint.load(Ordering::SeqCst), 1000);
        assert_eq!(ctx.read_budget_tokens.load(Ordering::SeqCst), 2000);
        assert_eq!(ctx.token_budget.load(Ordering::SeqCst), 3000);
    }

    #[tokio::test]
    async fn turn_ctx_fetch_sub_budget() {
        let cancel = CancellationToken::new();
        let ctx = TurnCtx::new(1, cancel, 0, 100, 0);
        let prev = ctx.read_budget_tokens.fetch_sub(30, Ordering::SeqCst);
        assert_eq!(prev, 100);
        assert_eq!(ctx.read_budget_tokens.load(Ordering::SeqCst), 70);
    }
}
