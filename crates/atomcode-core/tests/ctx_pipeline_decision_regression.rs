//! Decision regression — 跑每个 fixture 两次（raw / compressed），比对 first N tool_calls。
//! 详见 spec § 7.2。
//!
//! P1 范围内只验证 fixture YAML 能正确反序列化、个数 ≥ 10；
//! 真正用 mock provider 跑 raw vs compressed 比对的 main test 标 `#[ignore]`，
//! 留待后续 PR 接入 mock provider 时手动开。

use serde::Deserialize;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use atomcode_core::ctx_pipeline::{
    extract_marker, BashPolicy, CompressionMeta, CompressionPolicy, ContentKind, DefaultPolicy,
    ReadPolicy, ToolOutputPipeline,
};
use atomcode_core::session_ctx::SessionCtx;
use atomcode_core::turn_ctx::TurnCtx;
use tokio_util::sync::CancellationToken;

#[allow(dead_code)]
#[derive(Deserialize)]
struct Fixture {
    description: String,
    seed: u64,
    model: String,
    temperature: f32,
    initial_user_message: String,
    mock_tool_outputs: Vec<MockToolOutput>,
    expected_first_n_tool_calls: usize,
    #[serde(default)]
    assertion: Option<String>,
}

#[allow(dead_code)]
#[derive(Deserialize)]
struct MockToolOutput {
    tool: String,
    args_match: serde_json::Value,
    output_raw: String,
}

fn load_fixtures() -> Vec<(String, Fixture)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/decision_regression");
    let mut out = vec![];
    for entry in fs::read_dir(&dir).expect("decision_regression dir must exist") {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) == Some("yaml") {
            let content = fs::read_to_string(&path).unwrap_or_else(|e| {
                panic!("failed to read fixture {:?}: {}", path, e);
            });
            let fx: Fixture = serde_yaml::from_str(&content).unwrap_or_else(|e| {
                panic!("failed to parse fixture {:?}: {}", path, e);
            });
            out.push((path.file_stem().unwrap().to_string_lossy().to_string(), fx));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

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

fn meta_for_mock(mock: &MockToolOutput) -> CompressionMeta {
    let command = mock
        .args_match
        .get("command")
        .and_then(|value| value.as_str())
        .map(|value| value.to_string());
    let target_path = mock
        .args_match
        .get("path")
        .or_else(|| mock.args_match.get("file_path"))
        .and_then(|value| value.as_str())
        .map(PathBuf::from);
    CompressionMeta {
        tool_name: match mock.tool.as_str() {
            "Bash" => "Bash",
            "Read" | "read_file" => "Read",
            _ => "__default__",
        },
        command_pattern: command,
        target_path,
        ctx_window: 200_000,
        turn_budget_remaining: 50_000,
        content_kind: ContentKind::Text,
        exit_code: Some(0),
        is_pre_edit_read: false,
    }
}

#[test]
fn decision_regression_fixtures_parse() {
    let fixtures = load_fixtures();
    assert!(!fixtures.is_empty(), "no fixtures loaded");
    assert!(
        fixtures.len() >= 10,
        "expected at least 10 fixtures, got {}",
        fixtures.len()
    );

    // 每个 fixture 必须至少声明 1 个 mock_tool_outputs，且 expected_first_n ≥ 1。
    for (name, fx) in &fixtures {
        assert!(
            !fx.mock_tool_outputs.is_empty(),
            "fixture {name} has empty mock_tool_outputs"
        );
        assert!(
            fx.expected_first_n_tool_calls >= 1,
            "fixture {name} has expected_first_n_tool_calls < 1"
        );
        assert!(
            !fx.description.is_empty(),
            "fixture {name} has empty description"
        );
        assert!(
            !fx.initial_user_message.is_empty(),
            "fixture {name} has empty initial_user_message"
        );
    }
}

#[tokio::test]
async fn decision_regression_pipeline_outputs_are_recoverable() {
    let pipeline = build_pipeline();
    let session = Arc::new(SessionCtx::new_minimal(PathBuf::from("/")));
    let turn = Arc::new(TurnCtx::new(
        1,
        CancellationToken::new(),
        200_000,
        50_000,
        80_000,
    ));

    for (name, fx) in load_fixtures() {
        for mock in fx.mock_tool_outputs {
            let raw = mock.output_raw.clone();
            let output = pipeline
                .process(raw.clone(), meta_for_mock(&mock), &turn, &session)
                .await
                .into_text();
            if output.len() < raw.len() {
                let marker = extract_marker(&output).unwrap_or_else(|| {
                    panic!("fixture {name} shortened output without atomcode marker")
                });
                let recovered = session
                    .get_raw_blob_ref(&marker.raw_ref)
                    .await
                    .unwrap_or_else(|| {
                        panic!("fixture {name} marker raw_ref did not recover raw output")
                    });
                assert_eq!(&*recovered, raw, "fixture {name} raw_ref mismatch");
            }
        }
    }
}

#[tokio::test]
#[ignore] // 需要真实 Anthropic API 或 mock provider；CI 上手动开
async fn decision_regression_first_n_tool_calls_match() {
    let fixtures = load_fixtures();
    let mut failures = vec![];
    for (name, fx) in fixtures {
        // 1. raw run（disable pipeline）
        let raw_calls = run_with_pipeline(&fx, true).await;
        // 2. compressed run（enable pipeline）
        let compressed_calls = run_with_pipeline(&fx, false).await;

        let n = fx.expected_first_n_tool_calls;
        let raw_head: Vec<_> = raw_calls.into_iter().take(n).collect();
        let compressed_head: Vec<_> = compressed_calls.into_iter().take(n).collect();
        if raw_head != compressed_head {
            failures.push(format!(
                "FIXTURE {name}: raw {raw_head:?} vs compressed {compressed_head:?}"
            ));
        }
    }
    if !failures.is_empty() {
        panic!("decision regression failed:\n{}", failures.join("\n"));
    }
}

async fn run_with_pipeline(_fx: &Fixture, _disable_pipeline: bool) -> Vec<String> {
    // 用 mock provider，注入 fx.mock_tool_outputs 作为 Tool execute 的 stub
    // 把 fx.initial_user_message 喂进 AgentLoop
    // 收集 first N 个 tool_calls 的 (tool_name, args_normalized)
    // 这部分依赖 atomcode 现有的 mock provider 基础设施 —— P1 实施时按现有 mock provider 模式扩展
    unimplemented!("integrate with atomcode mock provider; see tests/agent/mod.rs as reference")
}
