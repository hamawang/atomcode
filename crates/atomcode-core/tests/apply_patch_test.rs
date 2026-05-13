use atomcode_core::tool::apply_patch::ApplyPatchTool;
use atomcode_core::tool::{ApprovalRequirement, Tool, ToolContext};
use serde_json::json;

fn make_ctx(dir: &std::path::Path) -> ToolContext {
    ToolContext::with_session(dir.to_path_buf(), "test")
}

#[tokio::test]
async fn apply_patch_updates_existing_file_with_context() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = make_ctx(dir.path());
    let tool = ApplyPatchTool;
    let file_path = dir.path().join("src/lib.rs");
    std::fs::create_dir_all(file_path.parent().unwrap()).unwrap();
    std::fs::write(
        &file_path,
        "pub fn greet() -> &'static str {\n    \"hello\"\n}\n",
    )
    .unwrap();

    let patch = format!(
        "\
*** Begin Patch
*** Update File: {}
@@
 pub fn greet() -> &'static str {{
-    \"hello\"
+    \"hello, atomcode\"
 }}
*** End Patch
",
        file_path.display()
    );

    let result = tool
        .execute(&json!({ "patch": patch }).to_string(), &ctx)
        .await
        .unwrap();

    assert!(result.success, "patch should apply: {}", result.output);
    assert!(
        result.output.contains("Updated 1 file"),
        "summary should mention updated file count: {}",
        result.output
    );
    let new_content = std::fs::read_to_string(file_path).unwrap();
    assert!(new_content.contains("\"hello, atomcode\""));
}

#[tokio::test]
async fn apply_patch_is_atomic_when_a_later_file_fails() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = make_ctx(dir.path());
    let tool = ApplyPatchTool;
    let first = dir.path().join("first.txt");
    let second = dir.path().join("second.txt");
    std::fs::write(&first, "alpha\n").unwrap();
    std::fs::write(&second, "beta\n").unwrap();

    let patch = format!(
        "\
*** Begin Patch
*** Update File: {}
@@
-alpha
+alpha changed
*** Update File: {}
@@
-missing beta
+beta changed
*** End Patch
",
        first.display(),
        second.display()
    );

    let result = tool
        .execute(&json!({ "patch": patch }).to_string(), &ctx)
        .await
        .unwrap();

    assert!(!result.success, "second hunk should fail");
    assert_eq!(std::fs::read_to_string(first).unwrap(), "alpha\n");
    assert_eq!(std::fs::read_to_string(second).unwrap(), "beta\n");
}

#[tokio::test]
async fn apply_patch_updates_multiple_hunks_in_one_file() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = make_ctx(dir.path());
    let tool = ApplyPatchTool;
    let file = dir.path().join("multi.txt");
    std::fs::write(&file, "one\nkeep a\ntwo\nkeep b\nthree\n").unwrap();

    let patch = format!(
        "\
*** Begin Patch
*** Update File: {}
@@
-one
+ONE
 keep a
@@
 keep b
-three
+THREE
*** End Patch
",
        file.display()
    );

    let result = tool
        .execute(&json!({ "patch": patch }).to_string(), &ctx)
        .await
        .unwrap();

    assert!(result.success, "patch should apply: {}", result.output);
    assert_eq!(
        std::fs::read_to_string(file).unwrap(),
        "ONE\nkeep a\ntwo\nkeep b\nTHREE\n"
    );
}

#[tokio::test]
async fn apply_patch_adds_and_deletes_files() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = make_ctx(dir.path());
    let tool = ApplyPatchTool;
    let added = dir.path().join("src/new.rs");
    let deleted = dir.path().join("old.txt");
    std::fs::write(&deleted, "remove me\n").unwrap();

    let patch = format!(
        "\
*** Begin Patch
*** Add File: {}
+pub fn new_file() -> bool {{
+    true
+}}
*** Delete File: {}
*** End Patch
",
        added.display(),
        deleted.display()
    );

    let result = tool
        .execute(&json!({ "patch": patch }).to_string(), &ctx)
        .await
        .unwrap();

    assert!(result.success, "patch should apply: {}", result.output);
    assert!(added.exists());
    assert_eq!(
        std::fs::read_to_string(added).unwrap(),
        "pub fn new_file() -> bool {\n    true\n}\n"
    );
    assert!(!deleted.exists());
}

#[tokio::test]
async fn apply_patch_moves_and_updates_file() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = make_ctx(dir.path());
    let tool = ApplyPatchTool;
    let source = dir.path().join("src/old.rs");
    let target = dir.path().join("src/new.rs");
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(&source, "pub fn name() -> &'static str {\n    \"old\"\n}\n").unwrap();

    let patch = format!(
        "\
*** Begin Patch
*** Update File: {}
*** Move to: {}
@@
 pub fn name() -> &'static str {{
-    \"old\"
+    \"new\"
 }}
*** End Patch
",
        source.display(),
        target.display()
    );

    let result = tool
        .execute(&json!({ "patch": patch }).to_string(), &ctx)
        .await
        .unwrap();

    assert!(result.success, "patch should apply: {}", result.output);
    assert!(!source.exists());
    assert_eq!(
        std::fs::read_to_string(target).unwrap(),
        "pub fn name() -> &'static str {\n    \"new\"\n}\n"
    );
}

#[tokio::test]
async fn apply_patch_moves_file_without_hunks() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = make_ctx(dir.path());
    let tool = ApplyPatchTool;
    let source = dir.path().join("old.txt");
    let target = dir.path().join("nested/new.txt");
    std::fs::write(&source, "same content\n").unwrap();

    let patch = format!(
        "\
*** Begin Patch
*** Update File: {}
*** Move to: {}
*** End Patch
",
        source.display(),
        target.display()
    );

    let result = tool
        .execute(&json!({ "patch": patch }).to_string(), &ctx)
        .await
        .unwrap();

    assert!(result.success, "patch should apply: {}", result.output);
    assert!(!source.exists());
    assert_eq!(std::fs::read_to_string(target).unwrap(), "same content\n");
}

#[tokio::test]
async fn apply_patch_accepts_end_of_file_marker() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = make_ctx(dir.path());
    let tool = ApplyPatchTool;
    let file = dir.path().join("eof.txt");
    std::fs::write(&file, "before\n").unwrap();

    let patch = format!(
        "\
*** Begin Patch
*** Update File: {}
@@
-before
+after
*** End of File
*** End Patch
",
        file.display()
    );

    let result = tool
        .execute(&json!({ "patch": patch }).to_string(), &ctx)
        .await
        .unwrap();

    assert!(result.success, "patch should apply: {}", result.output);
    assert_eq!(std::fs::read_to_string(file).unwrap(), "after\n");
}

#[test]
fn apply_patch_requires_strong_approval_for_workspace_escape_write() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = make_ctx(dir.path());
    let tool = ApplyPatchTool;
    let outside = dir.path().parent().unwrap().join("outside.txt");
    let patch = format!(
        "\
*** Begin Patch
*** Add File: {}
+outside
*** End Patch
",
        outside.display()
    );

    let approval = tool.approval_with_context(&json!({ "patch": patch }).to_string(), &ctx);

    assert!(
        matches!(approval, ApprovalRequirement::RequireApprovalAlways(_)),
        "workspace escape writes should require strongest approval"
    );
}

#[test]
fn apply_patch_requires_strong_approval_for_workspace_escape_move_target() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = make_ctx(dir.path());
    let tool = ApplyPatchTool;
    let source = dir.path().join("inside.txt");
    let outside = dir.path().parent().unwrap().join("outside.txt");
    let patch = format!(
        "\
*** Begin Patch
*** Update File: {}
*** Move to: {}
*** End Patch
",
        source.display(),
        outside.display()
    );

    let approval = tool.approval_with_context(&json!({ "patch": patch }).to_string(), &ctx);

    assert!(
        matches!(approval, ApprovalRequirement::RequireApprovalAlways(_)),
        "workspace escape move target should require strongest approval"
    );
}
