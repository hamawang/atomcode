// crates/atomcode-core/src/config/instructions.rs
//
// Three-tier layered instruction system: global → project → user.
// Plus per-topic rules files from .atomcode/rules/*.md and .claude/rules/*.md.
//
// 1. Global:  ~/.atomcode/ATOMCODE.md — personal preferences across all projects
// 2. Project: <project>/.atomcode.md or ATOMCODE.md — team-shared, committed to git
// 3. User:    <project>/.atomcode.user.md — personal per-project, in .gitignore
// 4. Rules:   ~/.atomcode/rules/*.md, <project>/.atomcode/rules/*.md,
//             <project>/.claude/rules/*.md — per-topic instructions with optional
//             `paths` frontmatter for file-type scoping.

use std::path::{Path, PathBuf};

/// Maximum size for a single instruction file (1 MB).
const MAX_INSTRUCTION_SIZE: usize = 1_048_576;

#[derive(Debug)]
pub struct InstructionFile {
    pub path: PathBuf,
    pub content: String,
    pub level: InstructionLevel,
}

/// A per-topic rule file loaded from a `rules/` directory.
#[derive(Debug)]
pub struct RuleFile {
    /// Filesystem path of the rule file.
    pub path: PathBuf,
    /// Stem of the file name, e.g. `rust-style` for `rust-style.md`.
    pub name: String,
    /// Body content (frontmatter stripped).
    pub content: String,
    /// Optional glob patterns from `paths` frontmatter — when non-empty, the
    /// rule only applies to files matching at least one pattern.
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum InstructionLevel {
    Global,
    Project,
    User,
    Rules,
}

impl InstructionLevel {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Global => "GLOBAL",
            Self::Project => "PROJECT",
            Self::User => "USER",
            Self::Rules => "RULES",
        }
    }
}

impl std::fmt::Display for InstructionLevel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

pub struct LayeredInstructions {
    pub global: Option<InstructionFile>,
    pub project: Option<InstructionFile>,
    pub user: Option<InstructionFile>,
    pub rules: Vec<RuleFile>,
}

impl LayeredInstructions {
    /// Load all three instruction tiers **and** rule files from disk.
    ///
    /// - Global:  `~/.atomcode/ATOMCODE.md`
    /// - Project: `<project_root>/.atomcode.md` (preferred) or `ATOMCODE.md`
    /// - User:    `<project_root>/.atomcode.user.md`
    /// - Rules:   `~/.atomcode/rules/*.md`, `<project>/.atomcode/rules/*.md`,
    ///            `<project>/.claude/rules/*.md`
    pub fn load(project_root: &Path) -> Self {
        let config_dir = crate::config::Config::config_dir();
        let global = Self::try_load(&config_dir.join("ATOMCODE.md"), InstructionLevel::Global);

        // .atomcode.md takes precedence over ATOMCODE.md at the project level.
        let project = [".atomcode.md", "ATOMCODE.md"]
            .iter()
            .find_map(|name| Self::try_load(&project_root.join(name), InstructionLevel::Project));

        let user =
            Self::try_load(&project_root.join(".atomcode.user.md"), InstructionLevel::User);

        // Scan rules directories (order: global → project .atomcode → project .claude).
        let mut rules = Vec::new();
        for dir in &[
            config_dir.join("rules"),
            project_root.join(".atomcode").join("rules"),
            project_root.join(".claude").join("rules"),
        ] {
            rules.extend(Self::scan_rules_dir(dir));
        }

        Self {
            global,
            project,
            user,
            rules,
        }
    }

    fn try_load(path: &Path, level: InstructionLevel) -> Option<InstructionFile> {
        let content = std::fs::read_to_string(path).ok()?;
        if content.trim().is_empty() {
            return None;
        }
        let content = if content.len() > MAX_INSTRUCTION_SIZE {
            let truncated: String = content.chars().take(MAX_INSTRUCTION_SIZE).collect();
            format!("{}\n\n[Truncated — file exceeds 1MB]", truncated)
        } else {
            content
        };
        Some(InstructionFile {
            path: path.to_path_buf(),
            content,
            level,
        })
    }

    /// Scan a `rules/` directory for `.md` files, returning them sorted by
    /// filename. Empty / whitespace-only files are skipped.
    fn scan_rules_dir(dir: &Path) -> Vec<RuleFile> {
        let entries = match std::fs::read_dir(dir) {
            Ok(rd) => rd,
            Err(_) => return Vec::new(),
        };

        let mut files: Vec<RuleFile> = entries
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.path()
                    .extension()
                    .map(|ext| ext == "md")
                    .unwrap_or(false)
            })
            .filter_map(|e| {
                let path = e.path();
                let raw = std::fs::read_to_string(&path).ok()?;
                let (paths, body) = parse_frontmatter(&raw);
                if body.trim().is_empty() {
                    return None;
                }
                let name = path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let content = if body.len() > MAX_INSTRUCTION_SIZE {
                    let truncated: String =
                        body.chars().take(MAX_INSTRUCTION_SIZE).collect();
                    format!("{}\n\n[Truncated — file exceeds 1MB]", truncated)
                } else {
                    body
                };
                Some(RuleFile {
                    path,
                    name,
                    content,
                    paths,
                })
            })
            .collect();

        files.sort_by(|a, b| a.name.cmp(&b.name));
        files
    }

    /// Merge all levels into prompt text. Low priority first, high last
    /// (recency effect: user > project > global).
    /// Rules are appended after the three standard tiers.
    pub fn merged(&self) -> String {
        let mut parts = Vec::new();
        if let Some(ref g) = self.global {
            parts.push(format!(
                "=== {} INSTRUCTIONS ({}) ===\n{}",
                g.level.label(),
                g.path.display(),
                g.content.trim()
            ));
        }
        if let Some(ref p) = self.project {
            parts.push(format!(
                "=== {} INSTRUCTIONS ({}) ===\n{}",
                p.level.label(),
                p.path.display(),
                p.content.trim()
            ));
        }
        if let Some(ref u) = self.user {
            parts.push(format!(
                "=== {} INSTRUCTIONS ({}) ===\n{}",
                u.level.label(),
                u.path.display(),
                u.content.trim()
            ));
        }
        for rule in &self.rules {
            parts.push(format!(
                "=== RULE: {} ({}) ===\n{}",
                rule.name,
                rule.path.display(),
                rule.content.trim()
            ));
        }
        parts.join("\n\n")
    }

    /// Return status for all tiers including rules entries.
    pub fn status_lines(&self) -> Vec<(InstructionLevel, Option<&Path>)> {
        let mut lines = vec![
            (
                InstructionLevel::Global,
                self.global.as_ref().map(|f| f.path.as_path()),
            ),
            (
                InstructionLevel::Project,
                self.project.as_ref().map(|f| f.path.as_path()),
            ),
            (
                InstructionLevel::User,
                self.user.as_ref().map(|f| f.path.as_path()),
            ),
        ];
        for rule in &self.rules {
            lines.push((InstructionLevel::Rules, Some(rule.path.as_path())));
        }
        lines
    }

    pub fn has_any(&self) -> bool {
        self.global.is_some()
            || self.project.is_some()
            || self.user.is_some()
            || !self.rules.is_empty()
    }

    /// Return only the rules whose `paths` globs match `file_path`.
    /// Rules with no `paths` frontmatter (empty vec) match everything.
    pub fn rules_for_path(&self, file_path: &str) -> Vec<&RuleFile> {
        self.rules
            .iter()
            .filter(|r| {
                if r.paths.is_empty() {
                    return true;
                }
                r.paths.iter().any(|pat| simple_glob_match(pat, file_path))
            })
            .collect()
    }
}

// ---------------------------------------------------------------------------
// Frontmatter parsing
// ---------------------------------------------------------------------------

/// Parse optional YAML frontmatter delimited by `---`.
/// Returns `(paths_vec, body_without_frontmatter)`.
fn parse_frontmatter(raw: &str) -> (Vec<String>, String) {
    let trimmed = raw.trim_start();
    if !trimmed.starts_with("---") {
        return (Vec::new(), raw.to_string());
    }
    // Find the closing `---` (skip the opening line).
    let after_open = match trimmed[3..].find('\n') {
        Some(i) => 3 + i + 1,
        None => return (Vec::new(), raw.to_string()),
    };
    let rest = &trimmed[after_open..];
    let close_pos = match rest.find("\n---") {
        Some(i) => i,
        None => return (Vec::new(), raw.to_string()),
    };
    let yaml_block = &rest[..close_pos];
    let body = &rest[close_pos + 4..]; // skip "\n---"
    // Skip optional newline right after closing ---
    let body = body.strip_prefix('\n').unwrap_or(body);

    let paths = extract_paths_from_yaml(yaml_block);
    (paths, body.to_string())
}

/// Minimal extraction of `paths:` from a YAML block.
/// Supports:
///   paths: ["*.rs", "*.ts"]        — inline JSON-ish array
///   paths: *.rs, *.ts              — comma-separated values
///   paths:
///     - "*.rs"
///     - "*.ts"                     — YAML list
fn extract_paths_from_yaml(yaml: &str) -> Vec<String> {
    for line in yaml.lines() {
        let stripped = line.trim();
        if let Some(value) = stripped
            .strip_prefix("paths:")
            .or_else(|| stripped.strip_prefix("paths :"))
        {
            let value = value.trim();
            if value.is_empty() {
                // Multi-line YAML list follows — collect `- item` lines.
                return collect_yaml_list_items(yaml, stripped);
            }
            return parse_inline_paths(value);
        }
    }
    Vec::new()
}

/// Collect `- item` lines that follow the `paths:` key in a YAML block.
fn collect_yaml_list_items(yaml: &str, paths_line: &str) -> Vec<String> {
    let mut found_key = false;
    let mut items = Vec::new();
    for line in yaml.lines() {
        if !found_key {
            if line.trim() == paths_line {
                found_key = true;
            }
            continue;
        }
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix('-') {
            let item = rest.trim().trim_matches('"').trim_matches('\'').to_string();
            if !item.is_empty() {
                items.push(item);
            }
        } else if !trimmed.is_empty() {
            break; // next key or unexpected content
        }
    }
    items
}

/// Parse inline `["*.rs", "*.ts"]` or `*.rs, *.ts`.
fn parse_inline_paths(value: &str) -> Vec<String> {
    // Strip surrounding brackets if present.
    let inner = value
        .trim_start_matches('[')
        .trim_end_matches(']');
    inner
        .split(',')
        .map(|s| s.trim().trim_matches('"').trim_matches('\'').to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

// ---------------------------------------------------------------------------
// Simple glob matching
// ---------------------------------------------------------------------------

/// Match `pattern` against `file_path` (just the filename or full path).
///
/// Supported patterns:
/// - `*.ext`          — matches any file ending with `.ext`
/// - `prefix*`        — matches any file starting with `prefix`
/// - `prefix*suffix`  — matches files starting with `prefix` and ending with `suffix`
/// - anything else    — plain substring match
fn simple_glob_match(pattern: &str, file_path: &str) -> bool {
    // Use only the filename portion for matching.
    let filename = Path::new(file_path)
        .file_name()
        .map(|n| n.to_string_lossy())
        .unwrap_or_default();
    let filename = filename.as_ref();

    if let Some(star_pos) = pattern.find('*') {
        let prefix = &pattern[..star_pos];
        let suffix = &pattern[star_pos + 1..];
        if prefix.is_empty() && suffix.is_empty() {
            // "*" matches everything
            return true;
        }
        let prefix_ok = prefix.is_empty() || filename.starts_with(prefix);
        let suffix_ok = suffix.is_empty() || filename.ends_with(suffix);
        // Ensure filename is long enough to contain both prefix and suffix
        prefix_ok && suffix_ok && filename.len() >= prefix.len() + suffix.len()
    } else {
        // No wildcard — plain substring match
        filename.contains(pattern)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn empty_dir_produces_no_instructions() {
        let tmp = tempfile::tempdir().unwrap();
        let instructions = LayeredInstructions {
            global: None,
            project: LayeredInstructions::try_load(
                &tmp.path().join(".atomcode.md"),
                InstructionLevel::Project,
            ),
            user: LayeredInstructions::try_load(
                &tmp.path().join(".atomcode.user.md"),
                InstructionLevel::User,
            ),
            rules: Vec::new(),
        };
        assert!(!instructions.has_any());
        assert!(instructions.merged().is_empty());
    }

    #[test]
    fn project_atomcode_md_is_found() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join(".atomcode.md"), "Use tabs.").unwrap();
        let instructions = LayeredInstructions::try_load(
            &tmp.path().join(".atomcode.md"),
            InstructionLevel::Project,
        );
        assert!(instructions.is_some());
        let f = instructions.unwrap();
        assert_eq!(f.level, InstructionLevel::Project);
        assert!(f.content.contains("Use tabs."));
    }

    #[test]
    fn lowercase_preferred_over_uppercase() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join(".atomcode.md"), "lowercase wins").unwrap();
        fs::write(tmp.path().join("ATOMCODE.md"), "uppercase loses").unwrap();

        // Simulate the load logic: .atomcode.md is checked first.
        let project = [".atomcode.md", "ATOMCODE.md"]
            .iter()
            .find_map(|name| {
                LayeredInstructions::try_load(
                    &tmp.path().join(name),
                    InstructionLevel::Project,
                )
            });
        assert!(project.is_some());
        assert!(project.unwrap().content.contains("lowercase wins"));
    }

    #[test]
    fn user_instructions_loaded() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join(".atomcode.user.md"), "my prefs").unwrap();
        let user = LayeredInstructions::try_load(
            &tmp.path().join(".atomcode.user.md"),
            InstructionLevel::User,
        );
        assert!(user.is_some());
        let f = user.unwrap();
        assert_eq!(f.level, InstructionLevel::User);
        assert!(f.content.contains("my prefs"));
    }

    #[test]
    fn empty_file_is_skipped() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join(".atomcode.md"), "   \n  \n").unwrap();
        let project = LayeredInstructions::try_load(
            &tmp.path().join(".atomcode.md"),
            InstructionLevel::Project,
        );
        assert!(project.is_none());
    }

    #[test]
    fn merged_output_order_is_global_project_user() {
        let tmp = tempfile::tempdir().unwrap();
        let instructions = LayeredInstructions {
            global: Some(InstructionFile {
                path: tmp.path().join("global.md"),
                content: "GLOBAL_CONTENT".to_string(),
                level: InstructionLevel::Global,
            }),
            project: Some(InstructionFile {
                path: tmp.path().join("project.md"),
                content: "PROJECT_CONTENT".to_string(),
                level: InstructionLevel::Project,
            }),
            user: Some(InstructionFile {
                path: tmp.path().join("user.md"),
                content: "USER_CONTENT".to_string(),
                level: InstructionLevel::User,
            }),
            rules: Vec::new(),
        };
        let merged = instructions.merged();
        let global_pos = merged.find("GLOBAL_CONTENT").unwrap();
        let project_pos = merged.find("PROJECT_CONTENT").unwrap();
        let user_pos = merged.find("USER_CONTENT").unwrap();
        assert!(
            global_pos < project_pos,
            "global must come before project"
        );
        assert!(
            project_pos < user_pos,
            "project must come before user"
        );
    }

    #[test]
    fn status_lines_show_all_three_levels() {
        let tmp = tempfile::tempdir().unwrap();
        let instructions = LayeredInstructions {
            global: Some(InstructionFile {
                path: tmp.path().join("g.md"),
                content: "g".to_string(),
                level: InstructionLevel::Global,
            }),
            project: None,
            user: Some(InstructionFile {
                path: tmp.path().join("u.md"),
                content: "u".to_string(),
                level: InstructionLevel::User,
            }),
            rules: Vec::new(),
        };
        let lines = instructions.status_lines();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].0, InstructionLevel::Global);
        assert!(lines[0].1.is_some());
        assert_eq!(lines[1].0, InstructionLevel::Project);
        assert!(lines[1].1.is_none());
        assert_eq!(lines[2].0, InstructionLevel::User);
        assert!(lines[2].1.is_some());
    }

    #[test]
    fn large_file_is_truncated() {
        let tmp = tempfile::tempdir().unwrap();
        let big = "x".repeat(MAX_INSTRUCTION_SIZE + 100);
        fs::write(tmp.path().join("big.md"), &big).unwrap();
        let loaded = LayeredInstructions::try_load(
            &tmp.path().join("big.md"),
            InstructionLevel::Global,
        );
        assert!(loaded.is_some());
        let f = loaded.unwrap();
        assert!(f.content.ends_with("[Truncated — file exceeds 1MB]"));
        // Content should be capped around MAX_INSTRUCTION_SIZE + the suffix.
        assert!(f.content.len() < big.len());
    }

    #[test]
    fn has_any_returns_true_when_any_level_loaded() {
        let instructions = LayeredInstructions {
            global: None,
            project: Some(InstructionFile {
                path: PathBuf::from("/tmp/p.md"),
                content: "p".to_string(),
                level: InstructionLevel::Project,
            }),
            user: None,
            rules: Vec::new(),
        };
        assert!(instructions.has_any());
    }

    #[test]
    fn has_any_returns_false_when_all_none() {
        let instructions = LayeredInstructions {
            global: None,
            project: None,
            user: None,
            rules: Vec::new(),
        };
        assert!(!instructions.has_any());
    }

    #[test]
    fn level_labels_are_correct() {
        assert_eq!(InstructionLevel::Global.label(), "GLOBAL");
        assert_eq!(InstructionLevel::Project.label(), "PROJECT");
        assert_eq!(InstructionLevel::User.label(), "USER");
        assert_eq!(InstructionLevel::Rules.label(), "RULES");
    }

    #[test]
    fn merged_with_only_project_produces_single_section() {
        let instructions = LayeredInstructions {
            global: None,
            project: Some(InstructionFile {
                path: PathBuf::from("/project/.atomcode.md"),
                content: "Only project rules".to_string(),
                level: InstructionLevel::Project,
            }),
            user: None,
            rules: Vec::new(),
        };
        let merged = instructions.merged();
        assert!(merged.contains("=== PROJECT INSTRUCTIONS"));
        assert!(merged.contains("Only project rules"));
        assert!(!merged.contains("GLOBAL"));
        assert!(!merged.contains("USER"));
    }

    // -----------------------------------------------------------------------
    // Rules file system tests
    // -----------------------------------------------------------------------

    #[test]
    fn rules_files_loaded_from_project_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let rules_dir = tmp.path().join(".atomcode").join("rules");
        fs::create_dir_all(&rules_dir).unwrap();
        fs::write(rules_dir.join("beta-style.md"), "Beta style guide").unwrap();
        fs::write(rules_dir.join("alpha-lint.md"), "Alpha lint rules").unwrap();

        let rules = LayeredInstructions::scan_rules_dir(&rules_dir);
        assert_eq!(rules.len(), 2);
        // Sorted by name — alpha before beta.
        assert_eq!(rules[0].name, "alpha-lint");
        assert_eq!(rules[1].name, "beta-style");
        assert!(rules[0].content.contains("Alpha lint rules"));
        assert!(rules[1].content.contains("Beta style guide"));
    }

    #[test]
    fn rules_with_paths_frontmatter() {
        let raw = "---\npaths: [\"*.rs\"]\n---\nRust only rule";
        let (paths, body) = parse_frontmatter(raw);
        assert_eq!(paths, vec!["*.rs"]);
        assert_eq!(body.trim(), "Rust only rule");

        // Build a RuleFile and test matching.
        let rule = RuleFile {
            path: PathBuf::from("/rules/rust.md"),
            name: "rust".to_string(),
            content: body,
            paths,
        };
        let instructions = LayeredInstructions {
            global: None,
            project: None,
            user: None,
            rules: vec![rule],
        };
        assert_eq!(instructions.rules_for_path("src/main.rs").len(), 1);
        assert_eq!(instructions.rules_for_path("app.py").len(), 0);
    }

    #[test]
    fn empty_rules_file_skipped() {
        let tmp = tempfile::tempdir().unwrap();
        let rules_dir = tmp.path().join(".atomcode").join("rules");
        fs::create_dir_all(&rules_dir).unwrap();
        fs::write(rules_dir.join("empty.md"), "   \n  \n").unwrap();
        fs::write(rules_dir.join("valid.md"), "A real rule").unwrap();

        let rules = LayeredInstructions::scan_rules_dir(&rules_dir);
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].name, "valid");
    }

    #[test]
    fn rules_in_merged_output() {
        let instructions = LayeredInstructions {
            global: None,
            project: None,
            user: None,
            rules: vec![RuleFile {
                path: PathBuf::from("/rules/style.md"),
                name: "style".to_string(),
                content: "Use 4-space indent".to_string(),
                paths: Vec::new(),
            }],
        };
        let merged = instructions.merged();
        assert!(merged.contains("=== RULE: style (/rules/style.md) ==="));
        assert!(merged.contains("Use 4-space indent"));
    }

    #[test]
    fn rules_for_path_filters_correctly() {
        let rules = vec![
            RuleFile {
                path: PathBuf::from("/rules/rust.md"),
                name: "rust".to_string(),
                content: "Rust rules".to_string(),
                paths: vec!["*.rs".to_string()],
            },
            RuleFile {
                path: PathBuf::from("/rules/typescript.md"),
                name: "typescript".to_string(),
                content: "TS rules".to_string(),
                paths: vec!["*.ts".to_string(), "*.tsx".to_string()],
            },
            RuleFile {
                path: PathBuf::from("/rules/general.md"),
                name: "general".to_string(),
                content: "General rules".to_string(),
                paths: Vec::new(), // no paths = matches everything
            },
        ];
        let instructions = LayeredInstructions {
            global: None,
            project: None,
            user: None,
            rules,
        };

        // .rs matches rust + general
        let rs_rules = instructions.rules_for_path("src/lib.rs");
        assert_eq!(rs_rules.len(), 2);
        assert_eq!(rs_rules[0].name, "rust");
        assert_eq!(rs_rules[1].name, "general");

        // .ts matches typescript + general
        let ts_rules = instructions.rules_for_path("src/index.ts");
        assert_eq!(ts_rules.len(), 2);
        assert_eq!(ts_rules[0].name, "typescript");
        assert_eq!(ts_rules[1].name, "general");

        // .py matches only general
        let py_rules = instructions.rules_for_path("app.py");
        assert_eq!(py_rules.len(), 1);
        assert_eq!(py_rules[0].name, "general");
    }
}
