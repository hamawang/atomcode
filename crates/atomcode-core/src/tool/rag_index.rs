//! RAG index build/status/clear tool for Agent.

use anyhow::Result;
use async_trait::async_trait;
use serde::Deserialize;

use super::{ApprovalRequirement, Tool, ToolContext, ToolDef, ToolResult};

pub struct RagIndexTool;

#[derive(Deserialize, Default)]
struct RagIndexArgs {
    #[serde(default)]
    action: Option<String>,
}

#[async_trait]
impl Tool for RagIndexTool {
    fn definition(&self) -> ToolDef {
        ToolDef {
            name: "rag_index",
            description: "Manage the RAG knowledge base index. Actions: 'build' (rebuild index), 'status' (show stats), 'clear' (delete index). Default action is 'build'.".to_string(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["build", "status", "clear"],
                        "description": "Action to perform (default: build)"
                    }
                }
            }),
        }
    }

    fn approval(&self, _args: &str) -> ApprovalRequirement {
        ApprovalRequirement::AutoApprove
    }

    async fn execute(&self, args: &str, ctx: &ToolContext) -> Result<ToolResult> {
        let args: RagIndexArgs = serde_json::from_str(args).unwrap_or_default();
        let action = args.action.as_deref().unwrap_or("build");

        let rag = ctx.rag.as_ref().ok_or_else(|| {
            anyhow::anyhow!("RAG not configured. Add [rag] section to config.toml.")
        })?;

        let output = match action {
            "build" => {
                let stats = rag.build_index().await?;
                format!("RAG index built successfully.\n{}", stats)
            }
            "status" => {
                match rag.stats().await {
                    Some(stats) => format!("RAG index status:\n{}", stats),
                    None => "No RAG index found. Run /rag index to build it.".to_string(),
                }
            }
            "clear" => {
                rag.clear().await?;
                "RAG index cleared.".to_string()
            }
            other => {
                return Ok(ToolResult {
                    call_id: String::new(),
                    output: format!("Unknown action '{}'. Use: build, status, clear", other),
                    success: false,
                });
            }
        };

        Ok(ToolResult {
            call_id: String::new(),
            output,
            success: true,
        })
    }
}
