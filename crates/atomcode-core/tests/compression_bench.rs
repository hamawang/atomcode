use atomcode_core::ctx_pipeline::{
    policies::{BashPolicy, DefaultPolicy, FindPolicy, GrepPolicy, ReadPolicy},
    policy::CompressionPolicy,
    CompressionMeta, ContentKind, ToolOutputPipeline,
};
use atomcode_core::session_ctx::SessionCtx;
use atomcode_core::turn_ctx::TurnCtx;
use atomcode_telemetry::Telemetry;
use std::path::PathBuf;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

fn meta(tool: &'static str, cmd: Option<&str>, budget: usize, exit_code: i32) -> CompressionMeta {
    meta_with_target(tool, cmd, None, budget, exit_code)
}

fn meta_with_target(
    tool: &'static str,
    cmd: Option<&str>,
    target_path: Option<&str>,
    budget: usize,
    exit_code: i32,
) -> CompressionMeta {
    CompressionMeta {
        tool_name: tool,
        command_pattern: cmd.map(|s| s.to_string()),
        target_path: target_path.map(PathBuf::from),
        ctx_window: 200_000,
        turn_budget_remaining: budget,
        content_kind: ContentKind::Text,
        exit_code: Some(exit_code),
        is_pre_edit_read: false,
    }
}

fn test_telemetry() -> Arc<Telemetry> {
    let cfg = atomcode_telemetry::ResolvedConfig {
        state: atomcode_telemetry::TelemetryState::Disabled("bench"),
        endpoint: "http://localhost/v1/events".into(),
        atomcode_dir: PathBuf::from("/tmp"),
    };
    Telemetry::init(cfg, env!("CARGO_PKG_VERSION").into())
}

// Claude tokenizer: ~3.5 chars per token (English/code mixed)
fn estimate_tokens(s: &str) -> usize {
    (s.len() as f64 / 3.5).ceil() as usize
}

#[tokio::test]
async fn main_vs_p1_token_comparison() {
    let telemetry = test_telemetry();
    let pipeline = Arc::new(
        ToolOutputPipeline::new(
            vec![
                ("Bash", Arc::new(BashPolicy) as Arc<dyn CompressionPolicy>),
                ("Read", Arc::new(ReadPolicy)),
                ("Grep", Arc::new(GrepPolicy)),
                ("Find", Arc::new(FindPolicy)),
                ("__default__", Arc::new(DefaultPolicy)),
            ],
            telemetry,
        )
        .unwrap(),
    );
    let session = Arc::new(SessionCtx::new_minimal(PathBuf::from("/")));
    let turn = Arc::new(TurnCtx::new(
        1,
        CancellationToken::new(),
        200_000,
        50_000,
        80_000,
    ));

    println!("\n╔══════════════════════════════════════════════════════════════╗");
    println!("║       main vs P1 · Token 消耗 A/B 对比                     ║");
    println!("╚══════════════════════════════════════════════════════════════╝\n");
    println!(
        "{:<40} {:>10} {:>10} {:>10} {:>8}",
        "场景", "main(raw)", "P1(压缩)", "节约token", "节约%"
    );
    println!("{}", "-".repeat(82));

    let mut total_main = 0usize;
    let mut total_p1 = 0usize;

    // 模拟典型 2 小时 coding session 的 tool 调用分布
    // 参考 RTK 数据: ~60 CLI commands per 2h session

    // 1. cargo test x5 (每次 ~300 行 pass + 2 FAILED)
    for _ in 0..5 {
        let output: String = (0..300)
            .map(|i| match i {
                100 => "test foo::bar ... FAILED\n".into(),
                200 => "test baz ... FAILED\n".into(),
                _ => format!("test mod_{}::t_{} ... ok\n", i / 30, i),
            })
            .collect();
        let raw_tokens = estimate_tokens(&output);
        let compressed = pipeline
            .process(
                output,
                meta("Bash", Some("cargo test"), 20_000, 0),
                &turn,
                &session,
            )
            .await;
        let p1_tokens = estimate_tokens(&compressed.into_text());
        total_main += raw_tokens;
        total_p1 += p1_tokens;
    }
    println!(
        "{:<40} {:>10} {:>10} {:>10} {:>7.1}%",
        "cargo test x5 (300行/次, 2 FAILED)",
        total_main,
        total_p1,
        saved_tokens(total_main, total_p1),
        pct(total_main, total_p1)
    );

    let mut sub_main = total_main;
    let mut sub_p1 = total_p1;

    // 2. Read 大文件 x10 (每次 ~400 行)
    for i in 0..10 {
        let output: String = (0..400)
            .map(|j| format!("    pub fn method_{}_{}: i32 {{ self.x + {} }}\n", i, j, j))
            .collect();
        let raw_tokens = estimate_tokens(&output);
        let compressed = pipeline
            .process(output, meta("Read", None, 30_000, 0), &turn, &session)
            .await;
        let p1_tokens = estimate_tokens(&compressed.into_text());
        total_main += raw_tokens;
        total_p1 += p1_tokens;
    }
    println!(
        "{:<40} {:>10} {:>10} {:>10} {:>7.1}%",
        "Read 大文件 x10 (400行/次)",
        total_main - sub_main,
        total_p1 - sub_p1,
        saved_tokens(total_main - sub_main, total_p1 - sub_p1),
        pct(total_main - sub_main, total_p1 - sub_p1)
    );
    sub_main = total_main;
    sub_p1 = total_p1;

    // 3. git diff x8 (dangerous, ~100 行) — 不压缩
    for _ in 0..8 {
        let output: String = (0..100).map(|i| format!("+  line {}\n", i)).collect();
        let raw_tokens = estimate_tokens(&output);
        let compressed = pipeline
            .process(
                output,
                meta("Bash", Some("git diff"), 50_000, 0),
                &turn,
                &session,
            )
            .await;
        let p1_tokens = estimate_tokens(&compressed.into_text());
        total_main += raw_tokens;
        total_p1 += p1_tokens;
    }
    println!(
        "{:<40} {:>10} {:>10} {:>10} {:>7.1}%",
        "git diff x8 (100行/次, dangerous)",
        total_main - sub_main,
        total_p1 - sub_p1,
        saved_tokens(total_main - sub_main, total_p1 - sub_p1),
        pct(total_main - sub_main, total_p1 - sub_p1)
    );
    sub_main = total_main;
    sub_p1 = total_p1;

    // 4. git status x10 (短输出, <50行)
    for _ in 0..10 {
        let output = " M src/foo.rs\n M src/bar.rs\nA  new_file.rs\n".repeat(5);
        let raw_tokens = estimate_tokens(&output);
        let compressed = pipeline
            .process(
                output,
                meta("Bash", Some("git status"), 50_000, 0),
                &turn,
                &session,
            )
            .await;
        let p1_tokens = estimate_tokens(&compressed.into_text());
        total_main += raw_tokens;
        total_p1 += p1_tokens;
    }
    println!(
        "{:<40} {:>10} {:>10} {:>10} {:>7.1}%",
        "git status x10 (短, Skipped)",
        total_main - sub_main,
        total_p1 - sub_p1,
        saved_tokens(total_main - sub_main, total_p1 - sub_p1),
        pct(total_main - sub_main, total_p1 - sub_p1)
    );
    sub_main = total_main;
    sub_p1 = total_p1;

    // 5. Find x3 (120 行 > 50)
    for _ in 0..3 {
        let output: String = (0..120)
            .map(|i| format!("./src/mod_{}/lib.rs\n", i))
            .collect();
        let raw_tokens = estimate_tokens(&output);
        let compressed = pipeline
            .process(output, meta("Find", None, 50_000, 0), &turn, &session)
            .await;
        let p1_tokens = estimate_tokens(&compressed.into_text());
        total_main += raw_tokens;
        total_p1 += p1_tokens;
    }
    println!(
        "{:<40} {:>10} {:>10} {:>10} {:>7.1}%",
        "Find x3 (120行/次, >50 truncate)",
        total_main - sub_main,
        total_p1 - sub_p1,
        saved_tokens(total_main - sub_main, total_p1 - sub_p1),
        pct(total_main - sub_main, total_p1 - sub_p1)
    );
    sub_main = total_main;
    sub_p1 = total_p1;

    // 6. Grep x5 (dangerous always, ~50 行)
    for _ in 0..5 {
        let output: String = (0..50)
            .map(|i| format!("src/x.rs:{}:  unwrap()\n", i))
            .collect();
        let raw_tokens = estimate_tokens(&output);
        let compressed = pipeline
            .process(output, meta("Grep", None, 50_000, 0), &turn, &session)
            .await;
        let p1_tokens = estimate_tokens(&compressed.into_text());
        total_main += raw_tokens;
        total_p1 += p1_tokens;
    }
    println!(
        "{:<40} {:>10} {:>10} {:>10} {:>7.1}%",
        "Grep x5 (50行/次, dangerous)",
        total_main - sub_main,
        total_p1 - sub_p1,
        saved_tokens(total_main - sub_main, total_p1 - sub_p1),
        pct(total_main - sub_main, total_p1 - sub_p1)
    );
    sub_main = total_main;
    sub_p1 = total_p1;

    // 7. Read 配置文件 x5 (dangerous, ~30 行)
    for _ in 0..5 {
        let output =
            "[package]\nname = \"foo\"\nversion = \"0.1\"\n[dependencies]\ntokio = \"1\"\n"
                .repeat(6);
        let raw_tokens = estimate_tokens(&output);
        let compressed = pipeline
            .process(
                output,
                meta_with_target("Read", None, Some("Cargo.toml"), 50_000, 0),
                &turn,
                &session,
            )
            .await;
        let p1_tokens = estimate_tokens(&compressed.into_text());
        total_main += raw_tokens;
        total_p1 += p1_tokens;
    }
    println!(
        "{:<40} {:>10} {:>10} {:>10} {:>7.1}%",
        "Read 配置 x5 (30行/次, dangerous)",
        total_main - sub_main,
        total_p1 - sub_p1,
        saved_tokens(total_main - sub_main, total_p1 - sub_p1),
        pct(total_main - sub_main, total_p1 - sub_p1)
    );
    sub_main = total_main;
    sub_p1 = total_p1;

    // 8. ls / echo 等杂项 x10 (短输出)
    for _ in 0..10 {
        let output = "file1.rs\nfile2.rs\nCargo.toml\nREADME.md\n".to_string();
        let raw_tokens = estimate_tokens(&output);
        let compressed = pipeline
            .process(output, meta("Bash", Some("ls"), 50_000, 0), &turn, &session)
            .await;
        let p1_tokens = estimate_tokens(&compressed.into_text());
        total_main += raw_tokens;
        total_p1 += p1_tokens;
    }
    println!(
        "{:<40} {:>10} {:>10} {:>10} {:>7.1}%",
        "ls/echo 杂项 x10 (短, Skipped)",
        total_main - sub_main,
        total_p1 - sub_p1,
        saved_tokens(total_main - sub_main, total_p1 - sub_p1),
        pct(total_main - sub_main, total_p1 - sub_p1)
    );

    println!("{}", "=".repeat(82));
    println!(
        "{:<40} {:>10} {:>10} {:>10} {:>7.1}%",
        "2h session 总计 (~56 次工具调用)",
        total_main,
        total_p1,
        saved_tokens(total_main, total_p1),
        pct(total_main, total_p1)
    );

    let ctx_window = 200_000;
    println!("\n--- Context Window 占用 (200K token window) ---");
    println!(
        "main: 工具输出占 ctx 的 {:.1}%",
        total_main as f64 / ctx_window as f64 * 100.0
    );
    println!(
        "P1:   工具输出占 ctx 的 {:.1}%",
        total_p1 as f64 / ctx_window as f64 * 100.0
    );
    println!(
        "节约: {:.1}% ctx 空间留给推理\n",
        saved_tokens(total_main, total_p1) as f64 / ctx_window as f64 * 100.0
    );
}

fn saved_tokens(main: usize, p1: usize) -> isize {
    main as isize - p1 as isize
}

fn pct(main: usize, p1: usize) -> f64 {
    if main == 0 {
        return 0.0;
    }
    100.0 * (1.0 - p1 as f64 / main as f64)
}
