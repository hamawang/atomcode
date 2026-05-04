//! 任务执行器 - 负责执行 prompt 任务并记录结果。

use super::task::{ScheduledTask, TaskExecutionRecord};
use crate::config::Config;
use crate::conversation::Conversation;
use crate::provider;
use crate::tool::{
    bash::BashTool, edit::EditFileTool, glob::GlobTool, grep::GrepTool, list_dir::ListDirTool,
    read::ReadFileTool, search_replace::SearchReplaceTool, web_fetch::WebFetchTool,
    web_search::WebSearchTool, write::WriteFileTool,
};
use crate::tool::{ToolContext, ToolRegistry};
use crate::turn::event::TurnEvent;
use crate::turn::permission::{AutoPermissionDecider, AutoPermissionMode};
use crate::turn::runner::TurnRunner;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::mpsc;

/// 危险命令黑名单前缀
const DANGEROUS_CMD_PREFIXES: &[&str] = &[
    "rm -rf /",
    "rm -rf /*",
    "mkfs",
    "dd if=",
    ":(){:|:&};:",
    "chmod -R 777 /",
    "> /dev/sd",
];

/// 检查 bash 命令是否安全（供 permission 模块调用）
pub(crate) fn is_safe_command(cmd: &str) -> bool {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return false;
    }
    for prefix in DANGEROUS_CMD_PREFIXES {
        if trimmed.starts_with(prefix) {
            return false;
        }
    }
    for part in trimmed.split('|') {
        let part = part.trim();
        for prefix in DANGEROUS_CMD_PREFIXES {
            if part.starts_with(prefix) {
                return false;
            }
        }
    }
    true
}

/// 执行任务的结果
#[derive(Debug)]
pub struct ExecutionResult {
    pub success: bool,
    pub output: String,
    pub error: Option<String>,
}

/// 执行一个定时任务
///
/// 1. 构建 provider 和 tool 环境
/// 2. 发送 prompt 到 LLM
/// 3. 处理工具调用循环
/// 4. 收集输出并返回
pub async fn execute_task(task: &ScheduledTask, config: &Config) -> ExecutionResult {
    let working_dir = PathBuf::from(&task.working_dir);

    // 确定 provider
    let provider_name = &config.default_provider;
    let provider_config = match config.providers.get(provider_name) {
        Some(p) => p,
        None => {
            return ExecutionResult {
                success: false,
                output: String::new(),
                error: Some(format!("Provider '{}' not found", provider_name)),
            };
        }
    };

    // 创建 provider 实例
    let provider = match provider::create_provider(provider_config) {
        Ok(p) => p,
        Err(e) => {
            return ExecutionResult {
                success: false,
                output: String::new(),
                error: Some(format!("创建 provider 失败: {}", e)),
            };
        }
    };

    // 创建 tool 环境
    let tool_context = ToolContext::new(working_dir.clone());
    let mut tool_registry = ToolRegistry::new();
    tool_registry.register_sync(Box::new(ReadFileTool));
    tool_registry.register_sync(Box::new(WriteFileTool));
    tool_registry.register_sync(Box::new(EditFileTool));
    tool_registry.register_sync(Box::new(BashTool));
    tool_registry.register_sync(Box::new(GrepTool));
    tool_registry.register_sync(Box::new(GlobTool));
    tool_registry.register_sync(Box::new(ListDirTool));
    tool_registry.register_sync(Box::new(WebSearchTool));
    tool_registry.register_sync(Box::new(WebFetchTool));
    tool_registry.register_sync(Box::new(SearchReplaceTool));
    let shared_tools = Arc::new(tool_registry);

    // 创建 conversation
    let mut conversation = Conversation::new();
    conversation.add_user_message(&task.prompt);

    // 创建 turn runner
    let permission = Box::new(AutoPermissionDecider::new(AutoPermissionMode::ScheduledTaskSafe));
    let ctx = crate::ctx::for_provider(provider_config);
    let mut turn_runner = TurnRunner {
        provider: provider.into(),
        tools: shared_tools,
        context: tool_context,
        config: config.clone(),
        ctx,
        permission,
        recently_edited_files: Vec::new(),
        recent_calls: Vec::new(),
        file_read_counts: std::collections::HashMap::new(),
    };

    // 构建系统提示
    let system_prompt = format!(
        "You are AtomCode scheduled task executor. Execute the following task in {}:\n\n{}",
        task.working_dir, task.prompt
    );

    // 创建事件通道
    let (tx, mut rx) = mpsc::unbounded_channel::<TurnEvent>();
    let cancel_token = tokio_util::sync::CancellationToken::new();

    // 在后台运行 turn
    let cancel = cancel_token.clone();
    let conv = Arc::new(tokio::sync::Mutex::new(conversation));
    let conv_clone = conv.clone();

    let runner_handle = tokio::spawn(async move {
        let mut conv = conv_clone.lock().await;
        loop {
            let result = turn_runner
                .run(&mut conv, &system_prompt, &tx, cancel.clone())
                .await;
            match result {
                crate::turn::event::TurnResult::Responded { .. } => break,
                crate::turn::event::TurnResult::UsedTools { .. } => continue,
                crate::turn::event::TurnResult::Failed(e) => {
                    let _ = tx.send(TurnEvent::Error(e));
                    break;
                }
                crate::turn::event::TurnResult::Cancelled => break,
            }
        }
    });

    // 收集输出
    let mut output_lines = Vec::new();
    let mut error_msg = None;

    while let Some(event) = rx.recv().await {
        match event {
            TurnEvent::TextDelta(text) => {
                output_lines.push(text);
            }
            TurnEvent::Error(e) => {
                error_msg = Some(e);
            }
            TurnEvent::ToolCallResult {
                name, output, success, ..
            } => {
                if !success {
                    output_lines.push(format!("[工具 {} 失败] {}", name, output));
                }
            }
            _ => {}
        }
    }

    let _ = runner_handle.await;

    // 汇总结果
    let output: String = output_lines.join("");
    let output = if output.chars().count() > 1000 {
        let truncated: String = output.chars().take(997).collect();
        format!("{}...", truncated)
    } else {
        output
    };

    ExecutionResult {
        success: error_msg.is_none(),
        output,
        error: error_msg,
    }
}

/// 创建执行记录
pub fn create_execution_record(result: &ExecutionResult) -> TaskExecutionRecord {
    let now = chrono::Utc::now().to_rfc3339();
    let output = if result.output.is_empty() {
        None
    } else if result.output.chars().count() > 1000 {
        let truncated: String = result.output.chars().take(997).collect();
        Some(format!("{}...", truncated))
    } else {
        Some(result.output.clone())
    };

    TaskExecutionRecord {
        id: uuid::Uuid::new_v4().to_string(),
        started_at: now.clone(),
        finished_at: Some(now),
        success: result.success,
        output,
        error: result.error.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_execution_record_success() {
        let result = ExecutionResult {
            success: true,
            output: "任务完成".to_string(),
            error: None,
        };
        let record = create_execution_record(&result);
        assert!(record.success);
        assert_eq!(record.output.as_deref(), Some("任务完成"));
        assert!(record.error.is_none());
        assert!(record.finished_at.is_some());
    }

    #[test]
    fn test_create_execution_record_failure() {
        let result = ExecutionResult {
            success: false,
            output: String::new(),
            error: Some("执行失败".to_string()),
        };
        let record = create_execution_record(&result);
        assert!(!record.success);
        assert!(record.output.is_none());
        assert_eq!(record.error.as_deref(), Some("执行失败"));
    }

    #[test]
    fn test_output_truncation() {
        let long_output = "a".repeat(2000);
        let result = ExecutionResult {
            success: true,
            output: long_output,
            error: None,
        };
        let record = create_execution_record(&result);
        let output = record.output.unwrap();
        assert!(output.chars().count() <= 1000);
        assert!(output.ends_with("..."));
    }
}
