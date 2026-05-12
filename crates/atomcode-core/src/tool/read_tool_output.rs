use anyhow::Result;
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::json;

use super::{ApprovalRequirement, Tool, ToolContext, ToolDef, ToolResult};

pub struct ReadToolOutputTool;

const MAX_READ_TOOL_OUTPUT_CHARS: usize = 20_000;

#[derive(Debug, Deserialize)]
struct Args {
    raw_ref: String,
    #[serde(default)]
    offset: Option<usize>,
    #[serde(default)]
    limit: Option<usize>,
}

#[async_trait]
impl Tool for ReadToolOutputTool {
    fn definition(&self) -> ToolDef {
        ToolDef {
            name: "read_tool_output",
            description: "Recover full raw output for a prior compressed tool result by raw_ref. Use this when an atomcode-ctx marker says output is partial.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "raw_ref": {
                        "type": "string",
                        "description": "The raw_ref from an atomcode-ctx marker, e.g. sha256:<64 hex chars>."
                    },
                    "offset": {
                        "type": "integer",
                        "minimum": 0,
                        "description": "Character offset to start reading from. Defaults to 0."
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 20000,
                        "description": "Maximum characters to return. Defaults to 20000 and is capped at 20000."
                    }
                },
                "required": ["raw_ref"],
                "additionalProperties": false
            }),
        }
    }

    fn approval(&self, _args: &str) -> ApprovalRequirement {
        ApprovalRequirement::AutoApprove
    }

    async fn execute(&self, args: &str, ctx: &ToolContext) -> Result<ToolResult> {
        let call_id = if ctx.call.call_id.is_empty() {
            "read_tool_output".to_string()
        } else {
            ctx.call.call_id.clone()
        };

        let parsed: Args = match serde_json::from_str(args) {
            Ok(parsed) => parsed,
            Err(err) => {
                return Ok(ToolResult {
                    call_id,
                    output: format!("invalid read_tool_output arguments: {err}"),
                    success: false,
                });
            }
        };

        let Some(raw) = ctx.session.get_raw_blob_ref(&parsed.raw_ref).await else {
            return Ok(ToolResult {
                call_id,
                output: format!("raw_ref not found or expired: {}", parsed.raw_ref),
                success: false,
            });
        };

        let offset = parsed.offset.unwrap_or(0);
        let limit = parsed
            .limit
            .unwrap_or(MAX_READ_TOOL_OUTPUT_CHARS)
            .clamp(1, MAX_READ_TOOL_OUTPUT_CHARS);
        let total_chars = raw.chars().count();
        if offset >= total_chars {
            return Ok(ToolResult {
                call_id,
                output: format!(
                    "raw_ref={} offset={} limit={} total_chars={}\n",
                    parsed.raw_ref, offset, limit, total_chars
                ),
                success: true,
            });
        }

        let chunk: String = raw.chars().skip(offset).take(limit).collect();
        let returned_chars = chunk.chars().count();
        let next_offset = offset + returned_chars;
        let more = next_offset < total_chars;
        Ok(ToolResult {
            call_id,
            output: format!(
                "raw_ref={} offset={} limit={} returned_chars={} total_chars={} more={} next_offset={}\n{}",
                parsed.raw_ref,
                offset,
                limit,
                returned_chars,
                total_chars,
                more,
                next_offset,
                chunk,
            ),
            success: true,
        })
    }
}
