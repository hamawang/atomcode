//! Builtin dangerous registry — 28 patterns。详见 spec 附录 B。

use crate::ctx_pipeline::dangerous::*;
use std::collections::HashMap;

pub fn builtin_registry() -> DangerousRegistry {
    use DangerousBehavior::*;

    let mut by_tool: HashMap<&'static str, ToolDangerousRules> = HashMap::new();

    // ── Grep / FileDependencies: always dangerous ──
    by_tool.insert(
        "Grep",
        ToolDangerousRules {
            always_dangerous: true,
            ..Default::default()
        },
    );
    by_tool.insert(
        "FileDependencies",
        ToolDangerousRules {
            always_dangerous: true,
            ..Default::default()
        },
    );

    // ── Read: path-based predicates ──
    by_tool.insert(
        "Read",
        ToolDangerousRules {
            always_dangerous: false,
            sub_patterns: vec![],
            content_predicates: vec![
                cp("**/*.{toml,yaml,yml,json}", FullRaw, "config-file"),
                cp("**/.env*", FullRaw, "env-file"),
                cp("**/Cargo.lock", FullRaw, "lockfile"),
                cp("**/package-lock.json", FullRaw, "lockfile"),
                cp("**/yarn.lock", FullRaw, "lockfile"),
                cp("**/Pipfile.lock", FullRaw, "lockfile"),
                cp("**/{LICENSE,NOTICE,COPYING}*", FullRaw, "legal-file"),
            ],
        },
    );

    // ── Bash: sub-command patterns ──
    static KW_TEST: &[&str] = &[
        "FAILED",
        "panicked",
        "assertion failed",
        "error:",
        "running ",
        "test result",
    ];
    static KW_COMPILE: &[&str] = &["error:", "warning:", "^^^", "help:"];
    static KW_TSC: &[&str] = &["error TS", "^^^"];
    static KW_PYTEST: &[&str] = &["FAILED", "ERROR", "AssertionError", "Traceback"];
    static KW_JS_TEST: &[&str] = &["FAIL", "failed", "Error:", "AssertionError", "Test Suites:"];
    static KW_GO_TEST: &[&str] = &["FAIL", "--- FAIL:", "panic:", "Error Trace:"];
    static KW_MVN_TEST: &[&str] = &["[ERROR]", "FAILURE", "Tests run:", "Failed tests:"];
    static KW_RUFF: &[&str] = &["error", "warning", "-->"];

    by_tool.insert(
        "Bash",
        ToolDangerousRules {
            always_dangerous: false,
            sub_patterns: vec![
                // Git 决策类
                sp("git diff*", FullRaw, "git-decision"),
                sp("git log -p*", FullRaw, "git-decision"),
                sp("git show*", FullRaw, "git-decision"),
                sp("git blame*", FullRaw, "git-decision"),
                sp("git stash list*", FullRaw, "git-decision"),
                // 系统态
                sp("df *", FullRaw, "system-state"),
                sp("du *", FullRaw, "system-state"),
                sp("lsof*", FullRaw, "system-state"),
                sp("ps aux*", FullRaw, "system-state"),
                sp("mount*", FullRaw, "system-state"),
                sp("netstat*", FullRaw, "system-state"),
                // 安全审计
                sp("pip list*", FullRaw, "security-audit"),
                sp("npm ls*", FullRaw, "security-audit"),
                sp("cargo audit*", FullRaw, "security-audit"),
                sp("cargo tree*", FullRaw, "security-audit"),
                sp("apt list --installed*", FullRaw, "security-audit"),
                sp("brew list*", FullRaw, "security-audit"),
                // 权限/合规
                sp("ls -la*", FullRaw, "permission"),
                sp("stat *", FullRaw, "permission"),
                sp("getfacl *", FullRaw, "permission"),
                // 测试/编译 preserve
                sp(
                    "cargo test*",
                    PreserveLines {
                        keywords: KW_TEST,
                        context_lines: 2,
                    },
                    "test-failure-preserved",
                ),
                sp(
                    "cargo check*",
                    PreserveLines {
                        keywords: KW_COMPILE,
                        context_lines: 3,
                    },
                    "compile-error",
                ),
                sp(
                    "cargo build*",
                    PreserveLines {
                        keywords: KW_COMPILE,
                        context_lines: 3,
                    },
                    "compile-error",
                ),
                sp(
                    "cargo clippy*",
                    PreserveLines {
                        keywords: KW_COMPILE,
                        context_lines: 3,
                    },
                    "compile-error",
                ),
                sp(
                    "tsc*",
                    PreserveLines {
                        keywords: KW_TSC,
                        context_lines: 3,
                    },
                    "compile-error",
                ),
                sp(
                    "pytest*",
                    PreserveLines {
                        keywords: KW_PYTEST,
                        context_lines: 3,
                    },
                    "test-failure-preserved",
                ),
                sp(
                    "npm test*",
                    PreserveLines {
                        keywords: KW_JS_TEST,
                        context_lines: 3,
                    },
                    "test-failure-preserved",
                ),
                sp(
                    "pnpm test*",
                    PreserveLines {
                        keywords: KW_JS_TEST,
                        context_lines: 3,
                    },
                    "test-failure-preserved",
                ),
                sp(
                    "yarn test*",
                    PreserveLines {
                        keywords: KW_JS_TEST,
                        context_lines: 3,
                    },
                    "test-failure-preserved",
                ),
                sp(
                    "go test*",
                    PreserveLines {
                        keywords: KW_GO_TEST,
                        context_lines: 3,
                    },
                    "test-failure-preserved",
                ),
                sp(
                    "mvn test*",
                    PreserveLines {
                        keywords: KW_MVN_TEST,
                        context_lines: 3,
                    },
                    "test-failure-preserved",
                ),
                sp(
                    "ruff*",
                    PreserveLines {
                        keywords: KW_RUFF,
                        context_lines: 3,
                    },
                    "compile-error",
                ),
            ],
            content_predicates: vec![],
        },
    );

    DangerousRegistry { by_tool }
}

fn sp(glob: &'static str, behavior: DangerousBehavior, reason: &'static str) -> SubPattern {
    SubPattern {
        glob_raw: glob,
        matcher: compile_glob(glob).expect("builtin dangerous glob must compile"),
        behavior,
        reason,
    }
}

fn cp(glob: &'static str, behavior: DangerousBehavior, reason: &'static str) -> ContentPredicate {
    ContentPredicate {
        path_glob_raw: glob,
        matcher: compile_glob(glob).expect("builtin dangerous glob must compile"),
        behavior,
        reason,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_registry_compiles() {
        let r = builtin_registry();
        // Validate counts: 32 Bash sub-patterns (5 git + 6 system + 6 audit + 3 permission + 12 test/compile)
        // + 7 Read content predicates + 2 always-dangerous tool entries (Grep, FileDependencies)
        let bash_count = r.by_tool.get("Bash").unwrap().sub_patterns.len();
        let read_count = r.by_tool.get("Read").unwrap().content_predicates.len();
        assert_eq!(bash_count, 32);
        assert_eq!(read_count, 7);
    }

    #[test]
    fn builtin_registry_grep_always_dangerous() {
        let r = builtin_registry();
        assert!(r.by_tool.get("Grep").unwrap().always_dangerous);
    }
}
