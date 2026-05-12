//! PipelineMetrics — sharded counters。详见 spec § 4.4 + § 5.2。

use dashmap::DashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

pub struct PipelineMetrics {
    pub compressed: Arc<DashMap<&'static str, AtomicU64>>,
    pub skipped: Arc<DashMap<&'static str, AtomicU64>>,
    pub fallback: Arc<DashMap<&'static str, AtomicU64>>,
    pub dropped_lines_total: AtomicU64,
    pub total_tool_calls: AtomicU64,
    pub raw_bytes_total: AtomicU64,
    pub final_bytes_total: AtomicU64,
    pub complete_outputs: AtomicU64,
    pub partial_outputs: AtomicU64,
}

impl PipelineMetrics {
    pub fn new() -> Self {
        Self {
            compressed: Arc::new(DashMap::new()),
            skipped: Arc::new(DashMap::new()),
            fallback: Arc::new(DashMap::new()),
            dropped_lines_total: AtomicU64::new(0),
            total_tool_calls: AtomicU64::new(0),
            raw_bytes_total: AtomicU64::new(0),
            final_bytes_total: AtomicU64::new(0),
            complete_outputs: AtomicU64::new(0),
            partial_outputs: AtomicU64::new(0),
        }
    }

    pub fn inc_compressed(&self, policy: &'static str, dropped: u64) {
        self.compressed
            .entry(policy)
            .or_insert_with(|| AtomicU64::new(0))
            .fetch_add(1, Ordering::Relaxed);
        self.dropped_lines_total
            .fetch_add(dropped, Ordering::Relaxed);
    }
    pub fn inc_skipped(&self, policy: &'static str) {
        self.skipped
            .entry(policy)
            .or_insert_with(|| AtomicU64::new(0))
            .fetch_add(1, Ordering::Relaxed);
    }
    pub fn inc_fallback(&self, policy: &'static str) {
        self.fallback
            .entry(policy)
            .or_insert_with(|| AtomicU64::new(0))
            .fetch_add(1, Ordering::Relaxed);
    }
    pub fn inc_total(&self) {
        self.total_tool_calls.fetch_add(1, Ordering::Relaxed);
    }
    pub fn record_bytes(&self, raw_bytes: usize, final_bytes: usize) {
        self.raw_bytes_total
            .fetch_add(raw_bytes as u64, Ordering::Relaxed);
        self.final_bytes_total
            .fetch_add(final_bytes as u64, Ordering::Relaxed);
    }
    pub fn inc_complete(&self) {
        self.complete_outputs.fetch_add(1, Ordering::Relaxed);
    }
    pub fn inc_partial(&self) {
        self.partial_outputs.fetch_add(1, Ordering::Relaxed);
    }
}

impl Default for PipelineMetrics {
    fn default() -> Self {
        Self::new()
    }
}
