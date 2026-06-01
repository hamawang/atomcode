//! Tool registry construction for the Main phase.
//!
//! atomcode-review intentionally exposes only a **read-only subset** of
//! atomcode-core's tools — review should never let the model edit, write,
//! or run shell on the host. The caller picks the subset via
//! `allowed_tools` on the request and on each skill; this module:
//!
//! 1. Merges those whitelists (request ∪ ∪ skill.allowed_tools), deduped.
//! 2. Filters the merged list against the closed read-only set this crate
//!    knows how to build (`SUPPORTED_TOOLS`).
//! 3. Returns a populated `ToolRegistry` ready to hand to the LLM provider.
//!
//! Anything outside `SUPPORTED_TOOLS` is silently dropped — adding a new
//! review-safe tool is one line here, and it stays a closed list so a
//! typo (`read_files` vs `read_file`) or a skill borrowed from agent
//! contexts (`bash`, `edit_file`) cannot suddenly arm a destructive tool
//! on the review path.

use std::collections::BTreeSet;

use atomcode_core::tool::{
    glob::GlobTool, grep::GrepTool, list_dir::ListDirTool, read::ReadFileTool, ToolRegistry,
};

use crate::skill_loader::LoadedSkill;

/// Names of every tool this crate is willing to register. Adding to this
/// set is the *only* way to expose a new tool to review — request /
/// skill `allowed_tools` cannot override.
const SUPPORTED_TOOLS: &[&str] = &["read_file", "grep", "glob", "list_directory"];

/// Compute the effective tool whitelist for the Main phase. Request
/// values come first (caller intent), skill values follow (project rule
/// metadata). Order is preserved by insertion into a `BTreeSet` then
/// drained — duplicates collapse and the registry comes out
/// deterministic.
pub fn merge_allowed_tools(request: &[String], skills: &[LoadedSkill]) -> Vec<String> {
    let mut set: BTreeSet<String> = BTreeSet::new();
    for t in request {
        if !t.is_empty() {
            set.insert(t.clone());
        }
    }
    for s in skills {
        for t in &s.allowed_tools {
            if !t.is_empty() {
                set.insert(t.clone());
            }
        }
    }
    set.into_iter().collect()
}

/// Filter a merged whitelist down to names this crate knows how to
/// register. The result is the sole input to `build_review_registry`;
/// callers also use it to decide whether to skip the tool loop entirely
/// when the intersection is empty.
pub fn supported_subset(allowed: &[String]) -> Vec<String> {
    let allowed_set: BTreeSet<&str> = allowed.iter().map(|s| s.as_str()).collect();
    SUPPORTED_TOOLS
        .iter()
        .filter(|n| allowed_set.contains(**n))
        .map(|s| s.to_string())
        .collect()
}

/// Build a `ToolRegistry` populated with the supported intersection of
/// `allowed`. An empty `allowed` returns an empty registry; callers
/// treat that as "skip the tool loop entirely, go back to the
/// single-shot Main phase".
pub fn build_review_registry(allowed: &[String]) -> ToolRegistry {
    let mut registry = ToolRegistry::new();
    for name in supported_subset(allowed) {
        match name.as_str() {
            "read_file" => registry.register_sync(Box::new(ReadFileTool)),
            "grep" => registry.register_sync(Box::new(GrepTool)),
            "glob" => registry.register_sync(Box::new(GlobTool)),
            "list_directory" => registry.register_sync(Box::new(ListDirTool)),
            _ => unreachable!("supported_subset filtered to known names"),
        }
    }
    registry
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skill(tools: &[&str]) -> LoadedSkill {
        LoadedSkill {
            name: "test".into(),
            template: String::new(),
            allowed_tools: tools.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn merge_dedupes_and_unions() {
        let req = vec!["read_file".into(), "grep".into()];
        let skills = vec![skill(&["grep", "list_directory"])];
        let got = merge_allowed_tools(&req, &skills);
        assert_eq!(got, vec!["grep", "list_directory", "read_file"]);
    }

    #[test]
    fn merge_skips_empty_entries() {
        let req = vec!["".into(), "read_file".into()];
        let got = merge_allowed_tools(&req, &[]);
        assert_eq!(got, vec!["read_file"]);
    }

    #[tokio::test]
    async fn build_drops_unsupported_names() {
        // bash / edit_file would be RCE-equivalent on a shared review
        // box. Pass them in anyway and verify the registry stays empty.
        let allowed = vec!["bash".into(), "edit_file".into(), "write_file".into()];
        let reg = build_review_registry(&allowed);
        let defs = reg.get_definitions().await;
        assert!(defs.is_empty(), "unsupported tools must be dropped: {:?}", defs);
    }

    #[tokio::test]
    async fn build_registers_supported_names() {
        let allowed = vec!["read_file".into(), "grep".into()];
        let reg = build_review_registry(&allowed);
        let defs = reg.get_definitions().await;
        let names: Vec<&str> = defs.iter().map(|d| d.name).collect();
        assert!(names.contains(&"read_file"), "read_file missing: {:?}", names);
        assert!(names.contains(&"grep"), "grep missing: {:?}", names);
        assert_eq!(defs.len(), 2, "unexpected extras: {:?}", names);
    }
}
