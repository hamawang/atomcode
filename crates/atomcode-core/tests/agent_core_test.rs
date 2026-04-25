//! Agent 核心逻辑集成测试 — 覆盖 task_classifier、discipline、tool_dispatch

use atomcode_core::agent::task_classifier::{TaskType, classify_task};
use atomcode_core::agent::subtask_driver::SubtaskDriver;
use atomcode_core::agent::discipline::{DisciplineState, is_scouting_pattern};

// ═══════════════════════════════════════════════════════════════
// 1. Task Classifier 集成测试
// ═══════════════════════════════════════════════════════════════

#[test]
fn classify_implementation_task() {
    // 实现任务应该检测到需要文件操作
    let task = "帮我实现用户登录功能，修改 UserService.java";
    let classification = classify_task(task, false, false);
    assert_eq!(classification.task_type, TaskType::Implementation);
    assert!(classification.needs_file_context);
}

#[test]
fn classify_question_task() {
    // 问答任务不需要文件上下文
    let task = "Rust 中的 lifetime 是什么？";
    let classification = classify_task(task, false, false);
    assert_eq!(classification.task_type, TaskType::Question);
    assert!(!classification.needs_file_context);
}

#[test]
fn classify_build_error_task() {
    // 构建错误任务需要诊断
    let task = "编译失败了，帮我看看这个错误：error[E0308]";
    let classification = classify_task(task, false, false);
    assert_eq!(classification.task_type, TaskType::BuildError);
}

#[test]
fn classify_negative_feedback_task() {
    // 负面反馈检测
    let task = "不对，你改错了，恢复回去";
    let classification = classify_task(task, false, true);
    assert!(classification.is_negative_feedback);
}

#[test]
fn classify_task_with_file_context() {
    // 有文件上下文时分类应该改变
    let task = "继续修改这个文件";
    let without_ctx = classify_task(task, false, false);
    let with_ctx = classify_task(task, true, false);
    
    // 有文件上下文时，任务类型可能不同
    assert!(with_ctx.has_file_context);
    assert!(!without_ctx.has_file_context);
}

// ═══════════════════════════════════════════════════════════════
// 2. Subtask Driver 集成测试
// ═══════════════════════════════════════════════════════════════

#[test]
fn subtask_driver_extracts_multi_language_files() {
    let mut driver = SubtaskDriver::new();
    
    // 多语言文件混合
    driver.extract_from_plan("修改 UserService.java, AuthController.java, login.vue 和 styles.css");
    
    assert!(driver.active);
    assert_eq!(driver.subtasks.len(), 4);
    
    // 后端文件优先
    assert!(driver.subtasks[0].file.ends_with(".java"));
    assert!(driver.subtasks[1].file.ends_with(".java"));
    
    // 前端文件在后
    assert!(driver.subtasks[2].file.ends_with(".vue"));
    assert!(driver.subtasks[3].file.ends_with(".css"));
}

#[test]
fn subtask_driver_formats_instruction_correctly() {
    let mut driver = SubtaskDriver::new();
    driver.extract_from_plan("修改 A.java, B.java, C.vue");
    
    // 第一个指令
    let instr1 = driver.current_instruction().unwrap();
    assert!(instr1.contains("Subtask 1/3"));
    assert!(instr1.contains("A.java"));
    
    // 前进到第二个
    driver.advance();
    let instr2 = driver.current_instruction().unwrap();
    assert!(instr2.contains("Subtask 2/3"));
    assert!(instr2.contains("B.java"));
    
    // 前进到第三个
    driver.advance();
    let instr3 = driver.current_instruction().unwrap();
    assert!(instr3.contains("Subtask 3/3"));
}

#[test]
fn subtask_driver_detects_completion() {
    let mut driver = SubtaskDriver::new();
    driver.extract_from_plan("修改 A.java");
    
    assert!(driver.active);
    assert_eq!(driver.subtasks.len(), 1);
    
    // 完成唯一子任务
    driver.advance();
    
    assert!(!driver.active);
    assert!(driver.all_done());
}

#[test]
fn subtask_driver_handles_empty_input() {
    let mut driver = SubtaskDriver::new();
    driver.extract_from_plan("我觉得需要优化一下");
    
    assert!(!driver.active);
    assert!(driver.subtasks.is_empty());
    assert!(driver.all_done());
}

// ═══════════════════════════════════════════════════════════════
// 3. Discipline State 集成测试
// ═══════════════════════════════════════════════════════════════

#[test]
fn discipline_state_initializes_correctly() {
    let state = DisciplineState::default();
    
    assert_eq!(state.consecutive_reads, 0);
    assert_eq!(state.consecutive_edits_count, 0);
    assert_eq!(state.silent_tool_rounds, 0);
    assert!(!state.verify_injected);
    assert!(!state.model_produced_text);
}

#[test]
fn detect_scouting_pattern() {
    // 连续读取过多文件是 scouting 模式
    assert!(is_scouting_pattern(10, 0));  // 10 次连续读取
    assert!(is_scouting_pattern(15, 2));  // 15 次读取，2 次编辑
    
    // 编辑后不算 scouting
    assert!(!is_scouting_pattern(5, 5));  // 5 读 5 编辑，平衡
}

#[test]
fn discipline_state_tracks_recent_errors() {
    let mut state = DisciplineState::default();
    
    state.recent_errors.push("error: cannot find `foo`".to_string());
    state.recent_errors.push("error: unused import".to_string());
    
    assert_eq!(state.recent_errors.len(), 2);
    assert!(state.recent_errors[0].contains("cannot find"));
}

#[test]
fn discipline_state_tracks_file_read_counts() {
    let mut state = DisciplineState::default();
    
    state.file_read_counts.insert("file1.rs".to_string(), 3);
    state.file_read_counts.insert("file2.rs".to_string(), 1);
    
    assert_eq!(state.file_read_counts.get("file1.rs"), Some(&3));
    assert_eq!(state.file_read_counts.get("file2.rs"), Some(&1));
}

// ═══════════════════════════════════════════════════════════════
// 4. Tool Dispatch 集成测试
// ═══════════════════════════════════════════════════════════════

#[tokio::test]
async fn tool_dispatch_parallel_calls() {
    use atomcode_core::tool::{Tool, ToolContext};
    use atomcode_core::tool::read::ReadFileTool;
    use atomcode_core::config::ProjectConfig;
    use std::sync::Arc;
    use tokio::sync::RwLock;

    let dir = tempfile::TempDir::new().unwrap();
    
    // 创建多个测试文件
    for i in 1..=3 {
        let path = dir.path().join(format!("file{}.txt", i));
        std::fs::write(&path, format!("Content {}", i)).unwrap();
    }

    let config = Arc::new(ProjectConfig::default());
    let working_dir = Arc::new(RwLock::new(dir.path().to_path_buf()));
    let ctx = ToolContext {
        config,
        working_dir,
        session_id: Arc::new("test".to_string()),
        approval_tx: None,
        event_tx: None,
        tool_call_counter: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
    };

    // 并发读取多个文件
    let read_tool = ReadFileTool;
    let mut handles = vec![];
    
    for i in 1..=3 {
        let ctx_clone = ctx.clone();
        let path = dir.path().join(format!("file{}.txt", i));
        let handle = tokio::spawn(async move {
            let json = format!(r#"{{"file_path":"{}"}}"#, path.to_string_lossy().replace('\\', "/"));
            read_tool.execute(&json, &ctx_clone).await.unwrap()
        });
        handles.push(handle);
    }

    // 验证所有并发调用都成功
    for (i, handle) in handles.into_iter().enumerate() {
        let result = handle.await.unwrap();
        assert!(result.output.contains(&format!("Content {}", i + 1)));
    }
}
