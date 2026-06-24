//! Sub-agent roles for `dispatch_agent`.
//!
//! A [`Role`] bundles a system prompt with a tool whitelist (and a writable
//! flag). Four roles are built in — explorer/reviewer/planner (read-only) and
//! coder (read-write). Users can add or override roles with markdown files
//! under `{home,project}/.atomcode/agents/*.md` (frontmatter: name /
//! description / allowed-tools / writable; body = system prompt). Project-level
//! files override same-named globals and built-ins.

use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct Role {
    pub name: String,
    pub system_prompt: String,
    pub allowed_tools: Vec<String>,
    pub writable: bool,
}

fn names(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

impl Role {
    /// Return the built-in role of this name, or `None` if unknown.
    pub fn builtin(name: &str) -> Option<Role> {
        Some(match name {
            "explorer" => Role {
                name: name.into(),
                writable: false,
                allowed_tools: names(&[
                    "read_file",
                    "grep",
                    "glob",
                    "list_directory",
                    "list_symbols",
                    "find_references",
                    "trace_callers",
                    "trace_callees",
                    "trace_chain",
                ]),
                system_prompt: "You are an EXPLORER sub-agent. You are READ-ONLY. Locate and \
                    report code facts — files, symbols, call paths, where things are defined \
                    and used. Do NOT edit anything. Finish with a concise, structured \
                    conclusion the calling agent can act on."
                    .into(),
            },
            "reviewer" => Role {
                name: name.into(),
                writable: false,
                allowed_tools: names(&[
                    "read_file",
                    "grep",
                    "glob",
                    "diagnostics",
                    "blast_radius",
                    "file_dependencies",
                ]),
                system_prompt: "You are a REVIEWER sub-agent. You are READ-ONLY. Review the \
                    target for correctness, risks, and edge cases. Do NOT edit. Report \
                    findings with concrete file:line references and a clear verdict."
                    .into(),
            },
            "planner" => Role {
                name: name.into(),
                writable: false,
                allowed_tools: names(&["read_file", "grep", "glob", "list_symbols", "todo"]),
                system_prompt: "You are a PLANNER sub-agent. You are READ-ONLY. Produce a \
                    concrete, ordered step-by-step plan for the task. Do NOT edit code; \
                    output the plan only."
                    .into(),
            },
            "coder" => Role {
                name: name.into(),
                writable: true,
                allowed_tools: names(&[
                    "read_file",
                    "write_file",
                    "edit_file",
                    "search_replace",
                    "bash",
                    "grep",
                    "glob",
                ]),
                system_prompt: "You are a CODER sub-agent. Implement the task by editing files. \
                    Keep edits focused and minimal; when done, report exactly what you changed."
                    .into(),
            },
            _ => return None,
        })
    }

    pub fn builtin_names() -> &'static [&'static str] {
        &["explorer", "reviewer", "planner", "coder"]
    }
}

/// Parse a role markdown file: `---`-delimited frontmatter + body.
/// Recognized keys: `name`, `description` (unused at runtime), `allowed-tools`
/// (comma/space separated), `writable` (true/false). Body = system prompt.
fn parse_role_file(path: &Path) -> Option<Role> {
    let text = std::fs::read_to_string(path).ok()?;
    let rest = text.strip_prefix("---")?;
    let end = rest.find("\n---")?;
    let front = &rest[..end];
    let body = rest[end + 4..].trim_start_matches(['\n', '\r']).trim();

    let mut name = path.file_stem()?.to_string_lossy().to_string();
    let mut allowed_tools = Vec::new();
    let mut writable = false;
    for line in front.lines() {
        let line = line.trim();
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let (k, v) = (k.trim(), v.trim());
        match k {
            "name" if !v.is_empty() => name = v.to_string(),
            "allowed-tools" => {
                allowed_tools = v
                    .split([',', ' '])
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect();
            }
            "writable" => writable = v.eq_ignore_ascii_case("true"),
            _ => {}
        }
    }
    if body.is_empty() {
        return None;
    }
    Some(Role {
        name,
        system_prompt: body.to_string(),
        allowed_tools,
        writable,
    })
}

/// Load all roles: built-ins first, then `{home,project}/.atomcode/agents/*.md`
/// (project overrides global overrides built-in, by name).
pub fn load_roles(home: &Path, project: &Path) -> HashMap<String, Role> {
    let mut out: HashMap<String, Role> = HashMap::new();
    for n in Role::builtin_names() {
        if let Some(r) = Role::builtin(n) {
            out.insert(n.to_string(), r);
        }
    }
    for base in [home, project] {
        let dir = base.join(".atomcode").join("agents");
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        entries.sort(); // deterministic order within a directory
        for p in entries {
            if p.extension().and_then(|e| e.to_str()) != Some("md") {
                continue;
            }
            if let Some(role) = parse_role_file(&p) {
                out.insert(role.name.clone(), role);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_explorer_is_readonly() {
        let r = Role::builtin("explorer").unwrap();
        assert!(!r.writable);
        assert!(r.allowed_tools.contains(&"read_file".to_string()));
        assert!(!r.allowed_tools.contains(&"write_file".to_string()));
        assert!(!r.allowed_tools.contains(&"bash".to_string()));
    }

    #[test]
    fn builtin_coder_is_writable() {
        let r = Role::builtin("coder").unwrap();
        assert!(r.writable);
        assert!(r.allowed_tools.contains(&"edit_file".to_string()));
    }

    #[test]
    fn unknown_role_is_none() {
        assert!(Role::builtin("nope").is_none());
    }

    #[test]
    fn load_roles_includes_builtins() {
        let tmp = tempfile::tempdir().unwrap();
        let roles = load_roles(tmp.path(), tmp.path());
        assert!(roles.contains_key("explorer"));
        assert!(roles.contains_key("coder"));
        assert_eq!(roles.len(), 4);
    }

    #[test]
    fn project_agent_file_overrides_builtin() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let dir = project.path().join(".atomcode").join("agents");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("explorer.md"),
            "---\nname: explorer\nallowed-tools: read_file, grep\nwritable: false\n---\nCustom explorer prompt.",
        )
        .unwrap();

        let roles = load_roles(home.path(), project.path());
        let ex = roles.get("explorer").unwrap();
        assert_eq!(ex.system_prompt, "Custom explorer prompt.");
        assert_eq!(
            ex.allowed_tools,
            vec!["read_file".to_string(), "grep".to_string()]
        );
    }

    #[test]
    fn custom_role_loads() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let dir = home.path().join(".atomcode").join("agents");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("auditor.md"),
            "---\nname: auditor\nallowed-tools: read_file diagnostics\nwritable: false\n---\nYou audit security.",
        )
        .unwrap();

        let roles = load_roles(home.path(), project.path());
        assert!(roles.contains_key("auditor"));
        assert_eq!(roles.len(), 5);
    }
}
