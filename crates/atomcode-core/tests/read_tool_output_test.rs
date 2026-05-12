use atomcode_core::session_ctx::SessionCtx;
use atomcode_core::tool::{read_tool_output::ReadToolOutputTool, CallMeta, Tool};
use std::path::PathBuf;

#[tokio::test]
async fn read_tool_output_reads_raw_blob_by_ref() {
    let session = std::sync::Arc::new(SessionCtx::new_minimal(PathBuf::from("/")));
    let sha = session
        .store_raw_blob("0123456789abcdefghijklmnopqrstuvwxyz")
        .await;
    let raw_ref = session.raw_blob_ref(&sha);
    let ctx = atomcode_core::tool::ToolContext::new_with_session(
        session,
        std::sync::Arc::new(atomcode_core::turn_ctx::TurnCtx::placeholder()),
        CallMeta::placeholder(),
    );
    let tool = ReadToolOutputTool;

    let result = tool
        .execute(
            &serde_json::json!({
                "raw_ref": raw_ref,
                "offset": 10,
                "limit": 5
            })
            .to_string(),
            &ctx,
        )
        .await
        .expect("tool executes");

    assert!(result.success);
    assert!(result.output.contains("abcde"));
    assert!(result.output.contains("offset=10"));
}

#[tokio::test]
async fn read_tool_output_reports_missing_ref_without_panic() {
    let session = std::sync::Arc::new(SessionCtx::new_minimal(PathBuf::from("/")));
    let ctx = atomcode_core::tool::ToolContext::new_with_session(
        session,
        std::sync::Arc::new(atomcode_core::turn_ctx::TurnCtx::placeholder()),
        CallMeta::placeholder(),
    );
    let tool = ReadToolOutputTool;

    let result = tool
        .execute(
            r#"{"raw_ref":"sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}"#,
            &ctx,
        )
        .await
        .expect("tool returns ToolResult errors");

    assert!(!result.success);
    assert!(result.output.contains("raw_ref not found"));
}

#[tokio::test]
async fn read_tool_output_caps_requested_limit() {
    let session = std::sync::Arc::new(SessionCtx::new_minimal(PathBuf::from("/")));
    let raw = "x".repeat(30_000);
    let sha = session.store_raw_blob(&raw).await;
    let raw_ref = session.raw_blob_ref(&sha);
    let ctx = atomcode_core::tool::ToolContext::new_with_session(
        session,
        std::sync::Arc::new(atomcode_core::turn_ctx::TurnCtx::placeholder()),
        CallMeta::placeholder(),
    );
    let tool = ReadToolOutputTool;

    let result = tool
        .execute(
            &serde_json::json!({
                "raw_ref": raw_ref,
                "offset": 0,
                "limit": 50_000
            })
            .to_string(),
            &ctx,
        )
        .await
        .expect("tool executes");

    assert!(result.success);
    assert!(result.output.contains("limit=20000"));
    assert!(result.output.contains("returned_chars=20000"));
    assert!(result.output.contains("more=true"));
}
