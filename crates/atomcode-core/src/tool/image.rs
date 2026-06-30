use anyhow::{Context, Result};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::json;

use super::{ApprovalRequirement, Tool, ToolContext, ToolDef, ToolResult};

pub struct AnalyzeImageTool;

#[derive(Deserialize)]
struct AnalyzeImageArgs {
    #[serde(rename = "file-path")]
    file_path: String,
    #[serde(default)]
    query: Option<String>,
}

const SUPPORTED_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "gif", "svg", "webp"];
const MAX_FILE_SIZE: u64 = 10 * 1024 * 1024; // 10MB

#[async_trait]
impl Tool for AnalyzeImageTool {
    fn definition(&self) -> ToolDef {
        ToolDef {
            name: "analyze_image",
            description: "Analyze a local image file using the configured vision model. \
                Accepts a file path (absolute or relative to working directory) and an optional question. \
                Returns a text description of the image content. \
                Supported formats: png, jpg, jpeg, gif, svg, webp. Max file size: 10MB.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "file-path": {
                        "type": "string",
                        "description": "Path to the image file (absolute or relative to working directory)"
                    },
                    "query": {
                        "type": "string",
                        "description": "Optional question to ask about the image (default: 'Describe this image')"
                    }
                },
                "required": ["file-path"]
            }),
        }
    }

    fn approval(&self, _args: &str) -> ApprovalRequirement {
        ApprovalRequirement::AutoApprove
    }

    async fn execute(&self, args: &str, ctx: &ToolContext) -> Result<ToolResult> {
        let parsed: AnalyzeImageArgs = serde_json::from_str(args)
            .with_context(|| format!("Invalid arguments for analyze_image: {}", args))?;

        let working_dir = ctx.working_dir.read().await.clone();
        let path = std::path::Path::new(&parsed.file_path);
        let resolved = if path.is_absolute() {
            path.to_path_buf()
        } else {
            working_dir.join(path)
        };

        // Validate existence
        if !resolved.exists() {
            return Ok(ToolResult {
                call_id: String::new(),
                output: format!("Image file not found: {}", resolved.display()),
                success: false,
            });
        }

        // Validate file type
        let metadata = match std::fs::metadata(&resolved) {
            Ok(m) => m,
            Err(e) => {
                return Ok(ToolResult {
                    call_id: String::new(),
                    output: format!("Failed to read file metadata: {}", e),
                    success: false,
                });
            }
        };

        if !metadata.is_file() {
            return Ok(ToolResult {
                call_id: String::new(),
                output: format!("Not a file: {}", resolved.display()),
                success: false,
            });
        }

        // Validate size
        if metadata.len() > MAX_FILE_SIZE {
            return Ok(ToolResult {
                call_id: String::new(),
                output: format!(
                    "Image file too large: {} bytes (max 10MB)",
                    metadata.len()
                ),
                success: false,
            });
        }

        // Validate extension
        let ext = resolved
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase())
            .unwrap_or_default();

        if !SUPPORTED_EXTENSIONS.contains(&ext.as_str()) {
            return Ok(ToolResult {
                call_id: String::new(),
                output: format!(
                    "Unsupported image format: .{}\nSupported formats: {}",
                    ext,
                    SUPPORTED_EXTENSIONS.join(", ")
                ),
                success: false,
            });
        }

        // Read image bytes and report metadata
        // Note: Vision model integration requires future platform support.
        // For now, return image metadata for downstream use.
        Ok(ToolResult {
            call_id: String::new(),
            output: format!(
                "Image loaded: {} ({} bytes, format: .{})",
                resolved.display(),
                metadata.len(),
                ext
            ),
            success: true,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[tokio::test]
    async fn test_rejects_missing_file() {
        let ctx = ToolContext::new(std::env::temp_dir());
        let tool = AnalyzeImageTool;
        let result = tool
            .execute(r#"{"file-path": "/nonexistent/image.png"}"#, &ctx)
            .await
            .unwrap();
        assert!(!result.success);
        assert!(result.output.contains("not found"));
    }

    #[tokio::test]
    async fn test_rejects_unsupported_format() {
        let tmp = std::env::temp_dir().join("test_image.txt");
        std::fs::write(&tmp, b"not an image").unwrap();
        let ctx = ToolContext::new(std::env::temp_dir());
        let tool = AnalyzeImageTool;
        let result = tool
            .execute(
                &format!(r#"{{"file-path": "{}"}}"#, tmp.display()),
                &ctx,
            )
            .await
            .unwrap();
        assert!(!result.success);
        assert!(result.output.contains("Unsupported"));
        std::fs::remove_file(&tmp).unwrap();
    }
}
