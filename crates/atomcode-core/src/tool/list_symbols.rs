// Like Java: checked exception (or Result<T,E>)
use anyhow::Result;
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::json;

use super::{ApprovalRequirement, Tool, ToolContext, ToolDef, ToolResult};

// Like Java: class (unit struct — stateless singleton)
pub struct ListSymbolsTool;

// Like Java: @Annotation / Lombok
#[derive(Deserialize)]
// Like Java: class (DTO / record)
struct ListSymbolsArgs {
    file_path: String,
}

// Like Java: async proxy / @FunctionalInterface
#[async_trait]
// Like Java: implements Tool interface
impl Tool for ListSymbolsTool {
    fn definition(&self) -> ToolDef {
        ToolDef {
            name: "list_symbols",
            description: "List all functions, classes, structs, and other top-level symbols in a file.\n\
                Returns symbol names with line ranges. Use this to understand a file's structure before editing.\n\
                This is faster and more precise than read_file for understanding file structure.\n\
                Examples:\n\
                - {\"file_path\": \"/path/to/main.rs\"} → lists all functions, structs, impls with line numbers".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "file_path": { "type": "string", "description": "Absolute path to the source file" }
                },
                "required": ["file_path"]
            }),
        }
    }

    fn approval(&self, _args: &str) -> ApprovalRequirement {
        ApprovalRequirement::AutoApprove
    }

    fn approval_with_context(&self, args: &str, ctx: &ToolContext) -> ApprovalRequirement {
        let parsed = match serde_json::from_str::<ListSymbolsArgs>(args) {
            Ok(parsed) => parsed,
            Err(_) => return self.approval(args),
        };
        let working_dir = match ctx.working_dir.try_read() {
            Ok(wd) => wd.clone(),
            Err(_) => return self.approval(args),
        };
        match super::approval_for_path(
            &parsed.file_path,
            &working_dir,
            super::ExternalPathAction::Enumerate,
        ) {
            Ok(approval) => approval,
            Err(_) => self.approval(args),
        }
    }

    // Like Java: CompletableFuture<ToolResult> execute()
    async fn execute(&self, args: &str, ctx: &ToolContext) -> Result<ToolResult> {
        let parsed: ListSymbolsArgs = serde_json::from_str(args)?;
        // Like Java: readLock.lock(); future.get() — RwLock read + .await
        let working_dir = ctx.working_dir.read().await.clone();
        let path = match super::inspect_path_access(&parsed.file_path, &working_dir) {
            Ok(access) => access.path,
            Err(err) => {
                return Ok(ToolResult {
                    call_id: String::new(),
                    output: err.to_string(),
                    success: false,
                });
            }
        };

        if !path.exists() {
            return Ok(ToolResult {
                call_id: String::new(),
                output: format!("File not found: {}", parsed.file_path),
                success: false,
            });
        }

        // Like Java: synchronized (mutex) { ... }; future.get()
        let mut searcher = ctx.semantic.lock().await;
        // Like Java: switch expression (on Optional)
        match searcher.list_symbols(&path) {
            // Like Java: Optional with filter predicate
            Some(symbols) if symbols.is_empty() => Ok(ToolResult {
                call_id: String::new(),
                output: format!("No symbols found in {}", parsed.file_path),
                success: true,
            }),
            Some(symbols) => {
                let mut out = format!(
                    "Symbols in {} ({} total):\n\n",
                    parsed.file_path,
                    symbols.len()
                );
                for sym in &symbols {
                    out.push_str(&format!(
                        "  {:4}-{:4}  {}  ({})\n",
                        sym.start_line, sym.end_line, sym.name, sym.kind
                    ));
                }
                out.push_str("\n[Use read_symbol to read any symbol's full source code]");
                Ok(ToolResult {
                    call_id: String::new(),
                    output: out,
                    success: true,
                })
            }
            None => Ok(ToolResult {
                call_id: String::new(),
                output: format!("Failed to parse {}", parsed.file_path),
                success: false,
            }),
        }
    }
}
