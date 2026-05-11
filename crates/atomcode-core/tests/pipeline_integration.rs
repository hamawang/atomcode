//! Task 9 integration: 验证 pipeline 在装配后真的处理工具输出。
//!
//! 不通过完整的 LLM turn 调度（那需要装真实 provider）—— 直接复用 SessionCtx
//! 里挂的 `tool_output_pipeline`，模拟 TurnRunner 在 tool execute 之后的
//! 调用路径。覆盖 3 个核心场景：
//!
//! 1. 大 Bash 输出被压缩（非 dangerous，走 BashPolicy tail-truncate）
//! 2. dangerous command（`git diff`）触发 FullRaw passthrough（不压缩）
//! 3. ATOMCODE_DISABLE_TOOL_COMPRESSION=1 时 pipeline 整体跳过
//!
//! 注：第 3 项不在这里做（env var 在 ToolOutputPipeline::new 时读，跨测试
//! 共享进程会污染 — 单独的 unit test 在 pipeline.rs 已覆盖 disabled 分支）。

use atomcode_core::ctx_pipeline::{
    BashPolicy, CompressionMeta, CompressionPolicy, ContentKind, DefaultPolicy, ReadPolicy,
    ToolOutputPipeline,
};
use atomcode_core::session_ctx::SessionCtx;
use atomcode_core::turn_ctx::TurnCtx;
use std::path::PathBuf;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// Task 12：integration test 用 disabled telemetry —— 与 SessionCtx::new_minimal
/// 内部一致，避免在 test runtime 起真实 mpsc / sender task。
fn test_telemetry() -> Arc<atomcode_telemetry::Telemetry> {
    let cfg = atomcode_telemetry::ResolvedConfig {
        state: atomcode_telemetry::TelemetryState::Disabled("test"),
        endpoint: "http://localhost/v1/events".into(),
        atomcode_dir: PathBuf::from("/tmp"),
    };
    atomcode_telemetry::Telemetry::init(cfg, env!("CARGO_PKG_VERSION").into())
}

fn build_pipeline() -> Arc<ToolOutputPipeline> {
    Arc::new(
        ToolOutputPipeline::new(
            vec![
                ("Bash", Arc::new(BashPolicy) as Arc<dyn CompressionPolicy>),
                ("Read", Arc::new(ReadPolicy)),
                ("__default__", Arc::new(DefaultPolicy)),
            ],
            test_telemetry(),
        )
        .expect("policies must register"),
    )
}

#[tokio::test]
async fn pipeline_compresses_large_bash_output() {
    let pipeline = build_pipeline();
    let session = Arc::new(SessionCtx::new_minimal(PathBuf::from("/")));
    let turn = Arc::new(TurnCtx::new(1, CancellationToken::new(), 200_000, 50_000, 80_000));

    // 10k 行输出 — 一定大于 BashPolicy 的预算（ctx_window/10 = 20k chars 左右），
    // 走 tail-truncate 应得到一个被压缩的 marker（dropped > 0）。
    let big_output: String = (0..10_000).map(|i| format!("line{}\n", i)).collect();
    let meta = CompressionMeta {
        tool_name: "Bash",
        // 不是 dangerous（"echo loop" 不在 dangerous_rules 注册）
        command_pattern: Some("echo loop".to_string()),
        target_path: None,
        ctx_window: 200_000,
        turn_budget_remaining: 5_000,
        content_kind: ContentKind::Text,
        exit_code: Some(0),
        is_pre_edit_read: false,
    };

    let big_len = big_output.len();
    let out = pipeline.process(big_output, meta, &turn, &session).await;
    let text = out.into_text();
    assert!(
        text.len() < big_len,
        "compressed output ({}) should be smaller than raw ({})",
        text.len(),
        big_len
    );
    // 压缩输出必须包含 marker
    assert!(
        text.contains("<atomcode-ctx dropped="),
        "compressed marker missing: {}",
        text.lines().last().unwrap_or("")
    );
}

#[tokio::test]
async fn pipeline_passthrough_for_dangerous_git_diff() {
    let pipeline = build_pipeline();
    let session = Arc::new(SessionCtx::new_minimal(PathBuf::from("/")));
    let turn = Arc::new(TurnCtx::new(2, CancellationToken::new(), 200_000, 50_000, 80_000));

    // git diff 是 dangerous FullRaw — 即使大输出也不能压缩
    let big_diff: String = (0..2_000)
        .map(|i| format!("+ added line {}\n", i))
        .collect();
    let meta = CompressionMeta {
        tool_name: "Bash",
        command_pattern: Some("git diff src/foo.rs".to_string()),
        target_path: None,
        ctx_window: 200_000,
        turn_budget_remaining: 5_000,
        content_kind: ContentKind::Text,
        exit_code: Some(0),
        is_pre_edit_read: false,
    };

    let big_len = big_diff.len();
    let out = pipeline.process(big_diff, meta, &turn, &session).await;
    let text = out.into_text();
    // FullRaw 走 passthrough（normalized 输出，不带 marker）；
    // 长度可能因 normalize 略变（trailing newline / ANSI 等），但量级一致。
    assert!(
        text.len() >= big_len / 2,
        "FullRaw passthrough should keep most content: got {} from {}",
        text.len(),
        big_len
    );
    assert!(
        !text.contains("<atomcode-ctx dropped="),
        "dangerous git diff must not be marked: {}",
        &text[..text.len().min(200)]
    );
}

#[tokio::test]
async fn pipeline_default_policy_skips_small_output() {
    // 未注册的 tool name → 走 __default__ → DefaultPolicy
    // 小输出走 Skipped → Passthrough（normalized）。
    let pipeline = build_pipeline();
    let session = Arc::new(SessionCtx::new_minimal(PathBuf::from("/")));
    let turn = Arc::new(TurnCtx::new(3, CancellationToken::new(), 200_000, 50_000, 80_000));

    let small = "hello world".to_string();
    let meta = CompressionMeta {
        tool_name: "Unknown",
        command_pattern: None,
        target_path: None,
        ctx_window: 200_000,
        turn_budget_remaining: 5_000,
        content_kind: ContentKind::Text,
        exit_code: None,
        is_pre_edit_read: false,
    };

    let out = pipeline.process(small.clone(), meta, &turn, &session).await;
    let text = out.into_text();
    // 输出体小 → Skipped → 返 normalized 原文本，无 marker。
    assert!(text.contains("hello world"));
    assert!(!text.contains("<atomcode-ctx dropped="));
}

#[tokio::test]
async fn session_ctx_carries_pipeline() {
    // 验证 SessionCtx 真持有 pipeline（接入位点 sanity check）。
    let session = Arc::new(SessionCtx::new_minimal(PathBuf::from("/")));
    let turn = Arc::new(TurnCtx::new(4, CancellationToken::new(), 200_000, 50_000, 80_000));

    // new_minimal 给的是空 policies pipeline，但 dangerous registry 仍是
    // builtin，所以 git diff 仍能识别为 FullRaw。
    let meta = CompressionMeta {
        tool_name: "Bash",
        command_pattern: Some("git diff".to_string()),
        target_path: None,
        ctx_window: 200_000,
        turn_budget_remaining: 5_000,
        content_kind: ContentKind::Text,
        exit_code: Some(0),
        is_pre_edit_read: false,
    };

    let out = session
        .tool_output_pipeline
        .process("diff content".to_string(), meta, &turn, &session)
        .await;
    let text = out.into_text();
    assert!(text.contains("diff content"));
    assert!(!text.contains("<atomcode-ctx dropped="));
}
