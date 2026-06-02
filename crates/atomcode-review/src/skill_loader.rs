//! Load review skills from caller-trusted directories and filter them by
//! category + applies_to. Designed for `/review` only — generic chat keeps
//! using `SkillRegistry::reload`. See plan.md §4 for the trust model.

use std::path::PathBuf;

use atomcode_core::skill::{Skill, SkillRegistry};
use glob::Pattern;

/// A review skill ready to be injected into the Main-phase system prompt.
/// The `template` is already expanded via [`Skill::expand_safe`] (no shell
/// preprocessing). `allowed_tools` is whatever the skill declared — the
/// caller is responsible for merging these into the per-request tool
/// whitelist.
#[derive(Debug, Clone)]
pub struct LoadedSkill {
    pub name: String,
    pub template: String,
    pub allowed_tools: Vec<String>,
}

/// Outcome of `load_review_skills`. Warnings cover every reason a
/// candidate skill was rejected (missing description, oversize body,
/// frontmatter parse failure surfaced by core, etc.); they ship as
/// `ReviewEvent::Warning` events so caller services can pipe them into
/// their own log stream.
pub struct LoadOutcome {
    pub skills: Vec<LoadedSkill>,
    pub warnings: Vec<SkillWarning>,
}

#[derive(Debug, Clone)]
pub struct SkillWarning {
    /// Stable machine code so log analysis can pivot without parsing
    /// the human message. Codes used today:
    /// - `frontmatter_parse_error` (from core's reload)
    /// - `missing_description`
    /// - `skill_body_too_large`
    /// - `skill_dir_too_large`
    pub code: String,
    /// Which skill / file triggered the warning. May be a path,
    /// a registered name, or any other identifier obvious from
    /// the context.
    pub source: String,
    pub message: String,
}

/// Hard ceiling per-skill body size. AscendC-class skills run 30+ KB
/// today (8 rule categories × ~4 KB each); 200 KB leaves headroom for
/// 5× growth before requiring an explicit override. Catches the DoS
/// shape where a malicious skill ships a 100 MB SKILL.md to blow up
/// either parsing memory or token usage downstream. Mirrors the
/// boundary documented in plan.md §S2.
pub const MAX_SKILL_BODY_BYTES: usize = 200 * 1024;

/// Load the review skills that should participate in this review.
///
/// Three-layer filter, applied in order:
/// 1. **Source** — only skills found under one of `skill_search_dirs`.
///    Home / workspace / plugin paths are deliberately ignored.
/// 2. **Selection** — if `selected_names` is non-empty, only skills whose
///    bare name (no namespace) is in the list survive. Empty means
///    "load all review skills found".
/// 3. **Category & applies_to** — `category == "review"` is required;
///    `applies_to` globs (if any) must match at least one of `changed_files`.
///    A skill with no `applies_to` is treated as "applies to every diff".
///
/// `session_id` is passed through to `expand_safe` so skill templates can
/// substitute `${CLAUDE_SESSION_ID}` if they want.
pub fn load_review_skills(
    skill_search_dirs: &[PathBuf],
    selected_names: &[String],
    changed_files: &[String],
    session_id: &str,
) -> LoadOutcome {
    if skill_search_dirs.is_empty() {
        return LoadOutcome {
            skills: Vec::new(),
            warnings: Vec::new(),
        };
    }

    let mut registry = SkillRegistry::new();
    let core_warnings = registry.reload_from_dirs_only(skill_search_dirs);

    // Reshape core's free-form warning strings into structured records.
    // The strings come back as `[skill] skipping <path>: <reason>` —
    // see `SkillRegistry::load_skills_dir`. We can't introspect further
    // without coupling to the message format, so the entire string
    // doubles as the source-locator and the message rolls into `message`.
    let mut warnings: Vec<SkillWarning> = core_warnings
        .into_iter()
        .map(|line| SkillWarning {
            code: "frontmatter_parse_error".into(),
            source: line.clone(),
            message: line,
        })
        .collect();

    let name_filter: Option<std::collections::HashSet<&str>> = if selected_names.is_empty() {
        None
    } else {
        Some(selected_names.iter().map(|s| s.as_str()).collect())
    };

    let mut skills = Vec::new();
    for s in registry.all() {
        // Category filter: accept either no `category` field (the
        // requirement spec doesn't mark it as required, and the search
        // path already implies "review") or an explicit
        // `category: review`. Any other explicit value — e.g. a chat
        // skill that landed here by mistake — is skipped, so an
        // operator can still use the field to exclude a skill without
        // moving the file.
        match s.category.as_deref() {
            None | Some("review") => {}
            Some(_) => continue,
        }
        if let Some(set) = &name_filter {
            if !set.contains(bare_name(&s.name)) {
                continue;
            }
        }
        if !applies_to_matches(s, changed_files) {
            continue;
        }

        // Requirement §4.2: `description` is a required frontmatter
        // field. Core's parser falls back to the first paragraph of the
        // template body if absent, so we re-check here and drop skills
        // that ended up with nothing useful in either place.
        if s.description.trim().is_empty() {
            warnings.push(SkillWarning {
                code: "missing_description".into(),
                source: s.name.clone(),
                message: format!(
                    "skill {} missing required `description` frontmatter field — skipping",
                    s.name
                ),
            });
            continue;
        }

        let template = s.expand_safe("", session_id);

        // G4 + security: inline every internal file in the skill dir
        // (e.g. AscendC's `references/01_*.md`) directly into the
        // template. Without this, a community skill's prose like
        // "see references/foo.md for details" would force the model
        // to call read_file across the workspace boundary — which
        // the S1 sandbox correctly blocks for security. Inlining
        // delivers the same content with zero sandbox erosion.
        let template = match inline_skill_bundle(&s.skill_dir, &s.name, template) {
            Ok(t) => t,
            Err(w) => {
                warnings.push(w);
                continue;
            }
        };

        // S2 size guard: large skills (even after inlining) threaten
        // both token budget and prompt-injection surface. Drop the
        // skill (rather than truncate) so an oversize skill can't
        // silently degrade — operators see the warning and either
        // trim or split the skill.
        if template.len() > MAX_SKILL_BODY_BYTES {
            warnings.push(SkillWarning {
                code: "skill_body_too_large".into(),
                source: s.name.clone(),
                message: format!(
                    "skill {} bundle is {} bytes, exceeds {} limit — skipping",
                    s.name,
                    template.len(),
                    MAX_SKILL_BODY_BYTES
                ),
            });
            continue;
        }

        skills.push(LoadedSkill {
            name: s.name.clone(),
            template,
            allowed_tools: s.allowed_tools.clone(),
        });
    }

    LoadOutcome { skills, warnings }
}

/// Walk every file under `skill_dir` (except `SKILL.md`, which is
/// already in `body`, and dotfiles like `.DS_Store`), then concatenate
/// their contents into the skill body with labelled section headers.
/// Output looks like:
///
/// ```text
/// <body of SKILL.md>
///
/// === references/01_numeric_operations.md ===
/// <contents>
///
/// === references/02_overflow_patterns.md ===
/// <contents>
/// ```
///
/// The model then has everything in the system prompt and never needs
/// to call read_file across the workspace boundary — which is the
/// secure shape that lets the sandbox stay strict (see
/// `lib::run_review` doc on the ToolContext construction).
///
/// Failure modes:
/// - A file failed to read (permissions, non-UTF-8, etc.): emit
///   warning, skip that file, keep loading.
/// - Cumulative bundle exceeds `MAX_SKILL_BODY_BYTES`: emit warning
///   and reject the whole skill (returned as `Err`). Truncating
///   half-way would leave the model with partial references and a
///   reviewing posture that thinks it saw the full spec.
fn inline_skill_bundle(
    skill_dir: &std::path::Path,
    skill_name: &str,
    body: String,
) -> Result<String, SkillWarning> {
    let mut files: Vec<std::path::PathBuf> = Vec::new();
    let _ = collect_files_recursive(skill_dir, skill_dir, &mut files, 256);
    files.sort();

    let mut out = String::with_capacity(body.len() + 4 * 1024);
    out.push_str(&body);

    let skill_md_name: &std::ffi::OsStr = std::ffi::OsStr::new("SKILL.md");
    for path in &files {
        if path.file_name() == Some(skill_md_name) {
            continue; // already in body
        }
        // Skip hidden files / metadata noise (.DS_Store, .git, etc.).
        if path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with('.'))
        {
            continue;
        }
        let content = match std::fs::read_to_string(path) {
            Ok(c) => c,
            Err(e) => {
                // Per requirement §4.5: a missing / unreadable internal
                // file does NOT invalidate the whole skill. We log and
                // keep going so the bulk of the skill still applies.
                tracing::warn!(
                    "skill {} reference {} unreadable: {}",
                    skill_name,
                    path.display(),
                    e
                );
                continue;
            }
        };

        let rel_display = path
            .strip_prefix(skill_dir)
            .unwrap_or(path)
            .display()
            .to_string();

        // Pre-budget check: if appending this file would push the
        // bundle past the cap, surface a structured failure rather
        // than silently truncating. The skill author gets a clean
        // signal that the bundle is too big.
        let added_len = rel_display.len() + content.len() + 16;
        if out.len() + added_len > MAX_SKILL_BODY_BYTES {
            return Err(SkillWarning {
                code: "skill_body_too_large".into(),
                source: skill_name.to_string(),
                message: format!(
                    "skill {} bundle would exceed {} bytes after including {} — skipping the whole skill",
                    skill_name,
                    MAX_SKILL_BODY_BYTES,
                    rel_display
                ),
            });
        }

        out.push_str("\n\n=== ");
        out.push_str(&rel_display);
        out.push_str(" ===\n");
        out.push_str(&content);
    }
    Ok(out)
}

fn collect_files_recursive(
    base: &std::path::Path,
    dir: &std::path::Path,
    out: &mut Vec<std::path::PathBuf>,
    cap: usize,
) -> std::io::Result<()> {
    if out.len() >= cap {
        return Ok(());
    }
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_files_recursive(base, &path, out, cap)?;
        } else if path.strip_prefix(base).is_ok() {
            if out.len() < cap {
                out.push(path);
            }
        }
        if out.len() >= cap {
            return Ok(());
        }
    }
    Ok(())
}

/// Skill names are loaded with no namespace (we pass `None` to
/// `load_skills_dir`), so `bare_name` is currently a no-op. Kept as a
/// seam in case a future caller starts namespacing review skills.
fn bare_name(full: &str) -> &str {
    match full.rsplit_once(':') {
        Some((_, bare)) => bare,
        None => full,
    }
}

fn applies_to_matches(skill: &Skill, changed_files: &[String]) -> bool {
    if skill.applies_to.is_empty() {
        return true;
    }
    let patterns: Vec<Pattern> = skill
        .applies_to
        .iter()
        .filter_map(|p| Pattern::new(p).ok())
        .collect();
    if patterns.is_empty() {
        // All patterns failed to compile — fail-closed so a typo doesn't
        // silently turn the skill into "always applies".
        return false;
    }
    changed_files
        .iter()
        .any(|f| patterns.iter().any(|p| p.matches(f)))
}

/// Extract the new-side file paths from a unified diff (the `+++ b/<path>`
/// lines). Returns paths in original order with no deduplication beyond
/// what the diff itself provides. `--- a/<path>` (delete side) is ignored
/// because review rules generally target post-change content.
pub fn extract_changed_files(diff: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in diff.lines() {
        if let Some(rest) = line.strip_prefix("+++ b/") {
            // Some diff producers add a tab + timestamp after the path;
            // cut at the first whitespace.
            let path = rest.split_whitespace().next().unwrap_or(rest);
            if !path.is_empty() && path != "/dev/null" {
                out.push(path.to_string());
            }
        } else if let Some(rest) = line.strip_prefix("+++ ") {
            // Fallback for diffs without the b/ prefix (e.g. `diff -u`).
            let path = rest.split_whitespace().next().unwrap_or(rest);
            if !path.is_empty() && path != "/dev/null" {
                out.push(path.to_string());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEMPDIR_COUNTER: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn extract_changed_files_handles_b_prefix() {
        let diff = "--- a/foo.go\n+++ b/foo.go\n@@ -1 +1 @@\n-a\n+b\n";
        assert_eq!(extract_changed_files(diff), vec!["foo.go"]);
    }

    #[test]
    fn extract_changed_files_skips_dev_null() {
        let diff = "--- a/foo.go\n+++ /dev/null\n";
        assert!(extract_changed_files(diff).is_empty());
    }

    #[test]
    fn extract_changed_files_multi() {
        let diff = "+++ b/a.go\n@@\n+++ b/dir/b.rs\n@@\n";
        assert_eq!(extract_changed_files(diff), vec!["a.go", "dir/b.rs"]);
    }

    fn write_skill(dir: &std::path::Path, name: &str, body: &str) {
        std::fs::write(dir.join(name), body).unwrap();
    }

    #[test]
    fn load_filters_category_and_applies_to() {
        let tmp = tempdir();

        // Should load: category=review, applies_to matches .go file.
        write_skill(
            &tmp,
            "go-strict.md",
            "---\nname: go-strict\ndescription: x\ncategory: review\napplies_to: [\"**/*.go\"]\n---\nGO RULES\n",
        );
        // Should load: no category field — the AscendC-style community
        // SKILL.md leaves it out, and the search path already implies
        // "review", so we accept it.
        write_skill(
            &tmp,
            "no-category.md",
            "---\nname: no-category\ndescription: x\n---\nNC\n",
        );
        // Should skip: explicit non-review category.
        write_skill(
            &tmp,
            "chat-skill.md",
            "---\nname: chat-skill\ndescription: x\ncategory: chat\n---\nCHAT\n",
        );
        // Should skip: applies_to doesn't match.
        write_skill(
            &tmp,
            "ts-rules.md",
            "---\nname: ts-rules\ndescription: x\ncategory: review\napplies_to: [\"**/*.ts\"]\n---\nTS\n",
        );
        // Should load: category=review, applies_to omitted (= always applies).
        write_skill(
            &tmp,
            "always.md",
            "---\nname: always\ndescription: x\ncategory: review\n---\nALWAYS\n",
        );

        let dirs = vec![tmp.clone()];
        let changed = vec!["src/svc.go".to_string()];
        let outcome = load_review_skills(&dirs, &[], &changed, "sess-1");

        let names: Vec<&str> = outcome.skills.iter().map(|s| s.name.as_str()).collect();
        assert!(names.contains(&"go-strict"), "go-strict must load: {:?}", names);
        assert!(names.contains(&"always"), "always must load: {:?}", names);
        assert!(names.contains(&"no-category"), "no-category must load (category optional): {:?}", names);
        assert!(!names.contains(&"chat-skill"), "explicit non-review category must skip");
        assert!(!names.contains(&"ts-rules"), "ts-rules must be skipped (applies_to miss)");
    }

    #[test]
    fn explicit_name_filter_overrides() {
        let tmp = tempdir();
        write_skill(
            &tmp,
            "a.md",
            "---\nname: a\ndescription: x\ncategory: review\n---\nA\n",
        );
        write_skill(
            &tmp,
            "b.md",
            "---\nname: b\ndescription: x\ncategory: review\n---\nB\n",
        );

        let dirs = vec![tmp.clone()];
        let outcome = load_review_skills(&dirs, &["a".into()], &[], "");
        let names: Vec<&str> = outcome.skills.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["a"], "explicit name list must exclude others");
    }

    #[test]
    fn allowed_tools_propagate() {
        let tmp = tempdir();
        write_skill(
            &tmp,
            "tooled.md",
            "---\nname: tooled\ndescription: x\ncategory: review\nallowed-tools: read_file grep\n---\n",
        );

        let dirs = vec![tmp.clone()];
        let outcome = load_review_skills(&dirs, &[], &[], "");
        assert_eq!(outcome.skills.len(), 1);
        assert_eq!(outcome.skills[0].allowed_tools, vec!["read_file", "grep"]);
    }

    #[test]
    fn missing_description_emits_warning_and_skips() {
        let tmp = tempdir();
        // No description in frontmatter and a blank body — core's
        // first-paragraph fallback yields "", so we must reject.
        write_skill(
            &tmp,
            "incomplete.md",
            "---\nname: incomplete\ncategory: review\n---\n",
        );
        // Sanity: a sibling with description still loads.
        write_skill(
            &tmp,
            "complete.md",
            "---\nname: complete\ndescription: ok\ncategory: review\n---\nBODY\n",
        );

        let outcome = load_review_skills(&vec![tmp.clone()], &[], &[], "");

        let names: Vec<&str> = outcome.skills.iter().map(|s| s.name.as_str()).collect();
        assert!(names.contains(&"complete"));
        assert!(!names.contains(&"incomplete"), "missing description must skip");

        let codes: Vec<&str> = outcome.warnings.iter().map(|w| w.code.as_str()).collect();
        assert!(
            codes.contains(&"missing_description"),
            "expected missing_description warning, got {:?}",
            codes
        );
    }

    #[test]
    fn oversize_skill_emits_warning_and_skips() {
        let tmp = tempdir();
        // 1 KB of body × N until we cross MAX_SKILL_BODY_BYTES.
        let body = "x".repeat(MAX_SKILL_BODY_BYTES + 64);
        let content = format!(
            "---\nname: bloated\ndescription: too big\ncategory: review\n---\n{}",
            body
        );
        write_skill(&tmp, "bloated.md", &content);

        let outcome = load_review_skills(&vec![tmp.clone()], &[], &[], "");

        assert!(outcome.skills.is_empty(), "oversize skill must be skipped");
        let codes: Vec<&str> = outcome.warnings.iter().map(|w| w.code.as_str()).collect();
        assert!(codes.contains(&"skill_body_too_large"));
    }

    #[test]
    fn skill_bundle_inlines_internal_references() {
        let tmp = tempdir();
        // Directory-style skill: tmp/<skill-name>/SKILL.md + extras.
        let skill_dir = tmp.join("ascendc");
        std::fs::create_dir_all(skill_dir.join("references")).unwrap();
        std::fs::write(
            skill_dir.join("SKILL.md"),
            "---\nname: ascendc\ndescription: AscendC rules\ncategory: review\n---\nMain body — see references/foo.md\n",
        )
        .unwrap();
        std::fs::write(skill_dir.join("references/foo.md"), "FOO REF BODY HERE").unwrap();
        std::fs::write(skill_dir.join("references/bar.md"), "BAR REF BODY HERE").unwrap();
        // Hidden file should be skipped — macOS adds .DS_Store everywhere.
        std::fs::write(skill_dir.join(".DS_Store"), "binary junk").unwrap();

        let outcome = load_review_skills(&vec![tmp.clone()], &[], &[], "");
        assert_eq!(outcome.skills.len(), 1, "got warnings: {:?}", outcome.warnings);
        let tpl = &outcome.skills[0].template;

        // The Main body content + every reference file body must be
        // present in the inlined template so the LLM never needs to
        // call read_file.
        assert!(tpl.contains("Main body — see references/foo.md"), "main body must survive: {}", tpl);
        assert!(tpl.contains("FOO REF BODY HERE"), "foo.md must be inlined: {}", tpl);
        assert!(tpl.contains("BAR REF BODY HERE"), "bar.md must be inlined: {}", tpl);
        assert!(
            tpl.contains("references/foo.md ===") || tpl.contains("references\\foo.md ==="),
            "expected labelled section header for foo.md: {}",
            tpl
        );
        assert!(!tpl.contains("binary junk"), "hidden file .DS_Store must be skipped: {}", tpl);
    }

    #[test]
    fn skill_bundle_rejects_when_total_exceeds_cap() {
        let tmp = tempdir();
        let skill_dir = tmp.join("bloated");
        std::fs::create_dir_all(&skill_dir).unwrap();
        std::fs::write(
            skill_dir.join("SKILL.md"),
            "---\nname: bloated\ndescription: x\ncategory: review\n---\nsmall body\n",
        )
        .unwrap();
        // Single oversize reference pushes the bundle past the cap.
        std::fs::write(
            skill_dir.join("huge.md"),
            "x".repeat(MAX_SKILL_BODY_BYTES + 1),
        )
        .unwrap();

        let outcome = load_review_skills(&vec![tmp.clone()], &[], &[], "");
        assert!(outcome.skills.is_empty(), "oversize bundle must skip skill");
        let codes: Vec<&str> = outcome.warnings.iter().map(|w| w.code.as_str()).collect();
        assert!(
            codes.contains(&"skill_body_too_large"),
            "expected skill_body_too_large warning, got: {:?}",
            codes
        );
    }

    /// Create a unique temp dir under TMPDIR; tests don't bother cleaning up
    /// because Cargo wipes target/ across test sessions anyway and the dirs
    /// are small.
    fn tempdir() -> PathBuf {
        let base = std::env::temp_dir();
        let unique = format!(
            "atomcode-review-skill-loader-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            TEMPDIR_COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let p = base.join(unique);
        std::fs::create_dir_all(&p).unwrap();
        p
    }
}
