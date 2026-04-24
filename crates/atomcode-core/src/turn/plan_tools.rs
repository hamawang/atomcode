//! Tool allowlist for read-only planning mode.
//!
//! Used by the interactive agent (`plan_mode` / diagnosis read-only) and by
//! the ACP `plan` session mode so the two paths stay aligned.

pub const READ_ONLY_PLAN_TOOL_NAMES: &[&str] = &[
    "read_file",
    "grep",
    "glob",
    "list_directory",
    "web_search",
    "web_fetch",
    "trace_callees",
    "trace_callers",
    "trace_chain",
    "file_dependencies",
    "blast_radius",
];
