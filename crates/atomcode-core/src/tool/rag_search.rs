//! RAG semantic search tool for Agent.

use anyhow::Result;
use async_trait::async_trait;
use serde::Deserialize;

use super::{ApprovalRequirement, Tool, ToolContext, ToolDef, ToolResult};

pub struct RagSearchTool;

#[derive(Deserialize)]
struct RagSearchArgs {
    query: String,
    #[serde(default)]
    top_k: Option<usize>,
    #[serde(default)]
    file_filter: Option<String>,
    #[serde(default)]
    language: Option<String>,
}

#[async_trait]
impl Tool for RagSearchTool {
    fn definition(&self) -> ToolDef {
        ToolDef {
            name: "rag_search",
            description: "Semantic search across the codebase. Use when you need to find code by meaning rather than exact keywords. Returns the most relevant code snippets with file locations and similarity scores.".to_string(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "Natural language search query describing what you're looking for"
                    },
                    "top_k": {
                        "type": "integer",
                        "description": "Number of results to return (default: 10)"
                    },
                    "file_filter": {
                        "type": "string",
                        "description": "Glob pattern to filter results by file path (e.g. '*.rs', 'src/auth/**')"
                    },
                    "language": {
                        "type": "string",
                        "description": "Filter by programming language (e.g. 'rust', 'python', 'typescript')"
                    }
                },
                "required": ["query"]
            }),
        }
    }

    fn approval(&self, _args: &str) -> ApprovalRequirement {
        ApprovalRequirement::AutoApprove
    }

    async fn execute(&self, args: &str, ctx: &ToolContext) -> Result<ToolResult> {
        let args: RagSearchArgs = serde_json::from_str(args)?;

        let rag = ctx.rag.as_ref().ok_or_else(|| {
            anyhow::anyhow!("RAG not configured. Add [rag] section to config.toml and run /rag index.")
        })?;

        let results = rag
            .search(
                &args.query,
                args.top_k,
                args.file_filter.as_deref(),
                args.language.as_deref(),
            )
            .await?;

        if results.is_empty() {
            return Ok(ToolResult {
                call_id: String::new(),
                output: "No results found. The RAG index may be empty — run /rag index to build it.".to_string(),
                success: true,
            });
        }

        let mut output = format!(
            "[rag:search] query=\"{}\" ({} results)\n\n",
            args.query,
            results.len()
        );

        for result in &results {
            let path_display = result.chunk.file_path.display();
            output.push_str(&format!(
                "--- {} (score: {:.2}) ---\n",
                path_display,
                result.score
            ));
            if let Some(sym) = &result.chunk.symbol_name {
                output.push_str(&format!("[{}]\n", sym));
            }
            let content = if result.chunk.content.len() > 2000 {
                format!("{}...\n[truncated]", &result.chunk.content[..2000])
            } else {
                result.chunk.content.clone()
            };
            output.push_str(&content);
            output.push_str("\n\n");
        }

        Ok(ToolResult {
            call_id: String::new(),
            output,
            success: true,
        })
    }
}
