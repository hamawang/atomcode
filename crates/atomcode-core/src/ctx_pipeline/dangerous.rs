//! Dangerous 命令白名单。详见 spec § 4.8。

use globset::{Glob, GlobMatcher};
use std::collections::HashMap;
use crate::ctx_pipeline::policy::CompressionMeta;

pub struct DangerousRegistry {
    pub by_tool: HashMap<&'static str, ToolDangerousRules>,
}

pub struct ToolDangerousRules {
    pub always_dangerous: bool,
    pub sub_patterns: Vec<SubPattern>,
    pub content_predicates: Vec<ContentPredicate>,
}

impl Default for ToolDangerousRules {
    fn default() -> Self {
        Self { always_dangerous: false, sub_patterns: vec![], content_predicates: vec![] }
    }
}

pub struct SubPattern {
    pub glob_raw: &'static str,
    pub matcher: GlobMatcher,
    pub behavior: DangerousBehavior,
    pub reason: &'static str,
}

pub struct ContentPredicate {
    pub path_glob_raw: &'static str,
    pub matcher: GlobMatcher,
    pub behavior: DangerousBehavior,
    pub reason: &'static str,
}

#[derive(Clone)]
pub enum DangerousBehavior {
    FullRaw,
    PreserveLines { keywords: &'static [&'static str], context_lines: usize },
}

pub enum DangerousMatch {
    None,
    FullRaw(&'static str),
    Partial(PreserveSpec, &'static str),
}

#[derive(Clone)]
pub struct PreserveSpec {
    pub keywords: &'static [&'static str],
    pub context_lines: usize,
}

pub struct DangerousMatcher {
    registry: DangerousRegistry,
}

impl DangerousMatcher {
    pub fn new(registry: DangerousRegistry) -> Self {
        Self { registry }
    }

    pub fn matches(&self, meta: &CompressionMeta) -> DangerousMatch {
        let Some(rules) = self.registry.by_tool.get(meta.tool_name) else {
            return DangerousMatch::None;
        };

        if rules.always_dangerous {
            return DangerousMatch::FullRaw("tool-always-dangerous");
        }

        if let Some(cmd) = meta.command_pattern.as_deref() {
            for p in &rules.sub_patterns {
                if p.matcher.is_match(cmd) {
                    return match &p.behavior {
                        DangerousBehavior::FullRaw => DangerousMatch::FullRaw(p.reason),
                        DangerousBehavior::PreserveLines { keywords, context_lines } => {
                            DangerousMatch::Partial(
                                PreserveSpec { keywords, context_lines: *context_lines },
                                p.reason,
                            )
                        }
                    };
                }
            }
        }

        if let Some(path) = &meta.target_path {
            if let Some(s) = path.to_str() {
                for cp in &rules.content_predicates {
                    if cp.matcher.is_match(s) {
                        return match &cp.behavior {
                            DangerousBehavior::FullRaw => DangerousMatch::FullRaw(cp.reason),
                            DangerousBehavior::PreserveLines { keywords, context_lines } => {
                                DangerousMatch::Partial(
                                    PreserveSpec { keywords, context_lines: *context_lines },
                                    cp.reason,
                                )
                            }
                        };
                    }
                }
            }
        }

        DangerousMatch::None
    }
}

pub fn compile_glob(raw: &'static str) -> Result<GlobMatcher, globset::Error> {
    Ok(Glob::new(raw)?.compile_matcher())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta_bash(cmd: &str) -> CompressionMeta {
        CompressionMeta {
            tool_name: "Bash",
            command_pattern: Some(cmd.to_string()),
            target_path: None,
            ctx_window: 200_000,
            turn_budget_remaining: 50_000,
            content_kind: crate::ctx_pipeline::policy::ContentKind::Text,
            exit_code: Some(0),
            is_pre_edit_read: false,
        }
    }

    #[test]
    fn matcher_returns_full_raw_for_git_diff() {
        let mut by_tool = HashMap::new();
        by_tool.insert("Bash", ToolDangerousRules {
            always_dangerous: false,
            sub_patterns: vec![SubPattern {
                glob_raw: "git diff*",
                matcher: compile_glob("git diff*").unwrap(),
                behavior: DangerousBehavior::FullRaw,
                reason: "git-decision",
            }],
            content_predicates: vec![],
        });
        let m = DangerousMatcher::new(DangerousRegistry { by_tool });
        match m.matches(&meta_bash("git diff src/foo.rs")) {
            DangerousMatch::FullRaw(r) => assert_eq!(r, "git-decision"),
            _ => panic!("expected FullRaw"),
        }
    }

    #[test]
    fn matcher_returns_partial_for_cargo_test() {
        let mut by_tool = HashMap::new();
        static KW: &[&str] = &["FAILED", "panicked"];
        by_tool.insert("Bash", ToolDangerousRules {
            always_dangerous: false,
            sub_patterns: vec![SubPattern {
                glob_raw: "cargo test*",
                matcher: compile_glob("cargo test*").unwrap(),
                behavior: DangerousBehavior::PreserveLines { keywords: KW, context_lines: 2 },
                reason: "test-failure-preserved",
            }],
            content_predicates: vec![],
        });
        let m = DangerousMatcher::new(DangerousRegistry { by_tool });
        match m.matches(&meta_bash("cargo test --workspace")) {
            DangerousMatch::Partial(spec, r) => {
                assert_eq!(r, "test-failure-preserved");
                assert_eq!(spec.context_lines, 2);
            }
            _ => panic!("expected Partial"),
        }
    }

    #[test]
    fn matcher_returns_none_for_unknown_tool() {
        let m = DangerousMatcher::new(DangerousRegistry { by_tool: HashMap::new() });
        assert!(matches!(m.matches(&meta_bash("anything")), DangerousMatch::None));
    }

    #[test]
    fn matcher_always_dangerous_for_grep() {
        let mut by_tool = HashMap::new();
        by_tool.insert("Grep", ToolDangerousRules {
            always_dangerous: true,
            sub_patterns: vec![],
            content_predicates: vec![],
        });
        let m = DangerousMatcher::new(DangerousRegistry { by_tool });
        let meta = CompressionMeta {
            tool_name: "Grep",
            command_pattern: None,
            target_path: None,
            ctx_window: 200_000,
            turn_budget_remaining: 50_000,
            content_kind: crate::ctx_pipeline::policy::ContentKind::Text,
            exit_code: None,
            is_pre_edit_read: false,
        };
        match m.matches(&meta) {
            DangerousMatch::FullRaw(r) => assert_eq!(r, "tool-always-dangerous"),
            _ => panic!("expected FullRaw"),
        }
    }
}
