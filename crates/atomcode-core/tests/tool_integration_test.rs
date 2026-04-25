//! 工具调用集成测试 — 端到端验证核心工具的工作流

use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::RwLock;

use atomcode_core::tool::{Tool, ToolContext, ToolRegistry};
use atomcode_core::tool::read::ReadFileTool;
use atomcode_core::tool::write::WriteFileTool;
use atomcode_core::tool::edit::EditFileTool;
use atomcode_core::tool::list_dir::ListDirTool;
use atomcode_core::tool::cd::CdTool;
use atomcode_core::config::ProjectConfig;

/// 创建集成测试上下文
async fn test_ctx() -> (tempfile::TempDir, ToolContext) {
    let dir = tempfile::TempDir::new().unwrap();
    let config = Arc::new(ProjectConfig::default());
    let working_dir = Arc::new(RwLock::new(dir.path().to_path_buf()));
    let ctx = ToolContext {
        config,
        working_dir,
        session_id: Arc::new("test-session".to_string()),
        approval_tx: None,
        event_tx: None,
        tool_call_counter: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
    };
    (dir, ctx)
}

// ═══════════════════════════════════════════════════════════════
// 1. Read → Edit → Write 工作流测试
// ═══════════════════════════════════════════════════════════════

#[tokio::test]
async fn read_edit_write_workflow() {
    let (_dir, ctx) = test_ctx().await;

    // 1. 创建测试文件
    let file_path = _dir.path().join("test.txt");
    std::fs::write(&file_path, "Hello, World!\nLine 2\nLine 3").unwrap();

    // 2. 读取文件
    let read_tool = ReadFileTool;
    let json_input = format!(r#"{{"file_path":"{}"}}"#, file_path.to_string_lossy().replace('\\', "/"));
    let read_result = read_tool.execute(&json_input, &ctx).await.unwrap();
    assert!(read_result.output.contains("Hello, World!"));

    // 3. 编辑文件（text-match 模式）
    let edit_tool = EditFileTool;
    let edit_json = format!(
        r#"{{"file_path":"{}","old_string":"Line 2","new_string":"Modified Line 2"}}"#,
        file_path.to_string_lossy().replace('\\', "/")
    );
    let edit_result = edit_tool.execute(&edit_json, &ctx).await.unwrap();
    assert!(edit_result.success);

    // 4. 验证编辑结果
    let content = std::fs::read_to_string(&file_path).unwrap();
    assert!(content.contains("Modified Line 2"));
    assert!(!content.contains("Line 2\n"));
}

#[tokio::test]
async fn write_new_file_and_read_back() {
    let (_dir, ctx) = test_ctx().await;

    // 1. 写入新文件
    let write_tool = WriteFileTool;
    let file_path = _dir.path().join("new_file.txt");
    let write_json = format!(
        r#"{{"file_path":"{}","content":"New file content\nLine 2"}}"#,
        file_path.to_string_lossy().replace('\\', "/")
    );
    let write_result = write_tool.execute(&write_json, &ctx).await.unwrap();
    assert!(write_result.success);

    // 2. 读回验证
    let read_tool = ReadFileTool;
    let read_json = format!(r#"{{"file_path":"{}"}}"#, file_path.to_string_lossy().replace('\\', "/"));
    let read_result = read_tool.execute(&read_json, &ctx).await.unwrap();
    assert!(read_result.output.contains("New file content"));
}

// ═══════════════════════════════════════════════════════════════
// 2. 目录操作工作流测试
// ═══════════════════════════════════════════════════════════════

#[tokio::test]
async fn cd_and_list_dir_workflow() {
    let (_dir, ctx) = test_ctx().await;

    // 1. 创建子目录和文件
    let subdir = _dir.path().join("subdir");
    std::fs::create_dir(&subdir).unwrap();
    std::fs::write(subdir.join("file1.txt"), "content1").unwrap();
    std::fs::write(subdir.join("file2.rs"), "content2").unwrap();

    // 2. 切换目录
    let cd_tool = CdTool;
    let cd_json = format!(r#"{{"path":"{}"}}"#, subdir.to_string_lossy().replace('\\', "/"));
    let cd_result = cd_tool.execute(&cd_json, &ctx).await.unwrap();
    assert!(cd_result.success);

    // 3. 列出目录内容
    let list_tool = ListDirTool;
    let list_json = format!(r#"{{"path":"{}"}}"#, subdir.to_string_lossy().replace('\\', "/"));
    let list_result = list_tool.execute(&list_json, &ctx).await.unwrap();
    assert!(list_result.output.contains("file1.txt"));
    assert!(list_result.output.contains("file2.rs"));
}

// ═══════════════════════════════════════════════════════════════
// 3. 工具注册表测试
// ═══════════════════════════════════════════════════════════════

#[test]
fn tool_registry_has_all_core_tools() {
    let registry = ToolRegistry::new();
    
    // 验证核心工具已注册
    assert!(registry.get_tool("read_file").is_some());
    assert!(registry.get_tool("write_file").is_some());
    assert!(registry.get_tool("edit_file").is_some());
    assert!(registry.get_tool("bash").is_some());
    assert!(registry.get_tool("grep").is_some());
    assert!(registry.get_tool("glob").is_some());
    assert!(registry.get_tool("list_dir").is_some());
    assert!(registry.get_tool("cd").is_some());
}

#[test]
fn tool_registry_approval_requirements() {
    let registry = ToolRegistry::new();
    
    // 读取工具不需要审批
    let read_tool = registry.get_tool("read_file").unwrap();
    assert!(!read_tool.requires_approval());
    
    // 编辑工具需要审批
    let edit_tool = registry.get_tool("edit_file").unwrap();
    assert!(edit_tool.requires_approval());
    
    let write_tool = registry.get_tool("write_file").unwrap();
    assert!(write_tool.requires_approval());
    
    // bash 工具需要审批
    let bash_tool = registry.get_tool("bash").unwrap();
    assert!(bash_tool.requires_approval());
}

// ═══════════════════════════════════════════════════════════════
// 4. 文件历史集成测试
// ═══════════════════════════════════════════════════════════════

#[tokio::test]
async fn file_history_creates_backup() {
    let (_dir, ctx) = test_ctx().await;

    // 1. 创建原始文件
    let file_path = _dir.path().join("tracked.txt");
    std::fs::write(&file_path, "Version 1").unwrap();

    // 2. 编辑文件（应创建备份）
    let edit_tool = EditFileTool;
    let edit_json = format!(
        r#"{{"file_path":"{}","old_string":"Version 1","new_string":"Version 2"}}"#,
        file_path.to_string_lossy().replace('\\', "/")
    );
    let _ = edit_tool.execute(&edit_json, &ctx).await;

    // 3. 验证备份存在
    let history_dir = _dir.path().join(".atomcode").join("file_history");
    assert!(history_dir.exists(), "file_history 目录应存在");
    
    let backup_files: Vec<_> = std::fs::read_dir(&history_dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with("tracked"))
        .collect();
    assert!(!backup_files.is_empty(), "应有备份文件");
}
