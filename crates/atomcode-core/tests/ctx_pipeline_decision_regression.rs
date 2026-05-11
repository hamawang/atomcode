//! Decision regression — 跑每个 fixture 两次（raw / compressed），比对 first N tool_calls。
//! 详见 spec § 7.2。
//!
//! P1 范围内只验证 fixture YAML 能正确反序列化、个数 ≥ 10；
//! 真正用 mock provider 跑 raw vs compressed 比对的 main test 标 `#[ignore]`，
//! 留待后续 PR 接入 mock provider 时手动开。

use serde::Deserialize;
use std::fs;
use std::path::PathBuf;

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
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/decision_regression");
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
            out.push((
                path.file_stem().unwrap().to_string_lossy().to_string(),
                fx,
            ));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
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
