//! Dangerous pattern coverage tests.
//!
//! 实际覆盖（按当前 builtin_registry 实现）：
//!  - 5 Git decision (git diff/log -p/show/blame/stash list)         → FullRaw "git-decision"
//!  - 6 System state (df/du/lsof/ps/mount/netstat)                   → FullRaw "system-state"
//!  - 6 Security audit (pip/npm/cargo audit/cargo tree/apt/brew)     → FullRaw "security-audit"
//!  - 3 Permission (ls -la/stat/getfacl)                              → FullRaw "permission"
//!  - 12 Test/Compile (cargo/npm/pnpm/yarn/go/mvn/pytest/ruff/tsc)     → Partial
//!  = 32 Bash sub_patterns
//!  + 4 Read content_predicates (toml/env/lockfile/license)           → FullRaw
//!  + 2 Tool-level always_dangerous (Grep/FileDependencies)           → FullRaw
//!  = 31 total

use atomcode_core::ctx_pipeline::dangerous::DangerousMatch;
use atomcode_core::ctx_pipeline::policy::{CompressionMeta, ContentKind};
use atomcode_core::ctx_pipeline::DangerousMatcher;

fn matcher() -> DangerousMatcher {
    DangerousMatcher::new(atomcode_core::ctx_pipeline::dangerous_rules::builtin_registry())
}

fn bash_meta(cmd: &str) -> CompressionMeta {
    CompressionMeta {
        tool_name: "Bash",
        command_pattern: Some(cmd.to_string()),
        target_path: None,
        ctx_window: 200_000,
        turn_budget_remaining: 50_000,
        content_kind: ContentKind::Text,
        exit_code: Some(0),
        is_pre_edit_read: false,
    }
}

fn read_meta(path: &str) -> CompressionMeta {
    CompressionMeta {
        tool_name: "Read",
        command_pattern: None,
        target_path: Some(std::path::PathBuf::from(path)),
        ctx_window: 200_000,
        turn_budget_remaining: 50_000,
        content_kind: ContentKind::Text,
        exit_code: None,
        is_pre_edit_read: false,
    }
}

macro_rules! assert_full_raw {
    ($matcher:expr, $meta:expr, $expected_reason:expr) => {
        match $matcher.matches(&$meta) {
            DangerousMatch::FullRaw(r) => assert_eq!(
                r, $expected_reason,
                "expected reason {:?}, got {:?}",
                $expected_reason, r
            ),
            DangerousMatch::Partial(_, r) => {
                panic!("expected FullRaw({}), got Partial({})", $expected_reason, r)
            }
            DangerousMatch::None => panic!("expected FullRaw({}), got None", $expected_reason),
        }
    };
}

macro_rules! assert_partial {
    ($matcher:expr, $meta:expr, $expected_reason:expr) => {
        match $matcher.matches(&$meta) {
            DangerousMatch::Partial(_, r) => assert_eq!(
                r, $expected_reason,
                "expected reason {:?}, got {:?}",
                $expected_reason, r
            ),
            DangerousMatch::FullRaw(r) => {
                panic!("expected Partial({}), got FullRaw({})", $expected_reason, r)
            }
            DangerousMatch::None => panic!("expected Partial({}), got None", $expected_reason),
        }
    };
}

// ── Git decision (5) ─────────────────────────────────────────────────────────
#[test]
fn git_diff_full_raw() {
    assert_full_raw!(matcher(), bash_meta("git diff src/foo.rs"), "git-decision");
}
#[test]
fn git_log_p_full_raw() {
    assert_full_raw!(matcher(), bash_meta("git log -p"), "git-decision");
}
#[test]
fn git_show_full_raw() {
    assert_full_raw!(matcher(), bash_meta("git show HEAD"), "git-decision");
}
#[test]
fn git_blame_full_raw() {
    assert_full_raw!(matcher(), bash_meta("git blame src/foo.rs"), "git-decision");
}
#[test]
fn git_stash_list_full_raw() {
    assert_full_raw!(matcher(), bash_meta("git stash list"), "git-decision");
}

// ── System state (6) ─────────────────────────────────────────────────────────
#[test]
fn df_full_raw() {
    assert_full_raw!(matcher(), bash_meta("df -h"), "system-state");
}
#[test]
fn du_full_raw() {
    assert_full_raw!(matcher(), bash_meta("du -sh ."), "system-state");
}
#[test]
fn lsof_full_raw() {
    assert_full_raw!(matcher(), bash_meta("lsof -i"), "system-state");
}
#[test]
fn ps_aux_full_raw() {
    assert_full_raw!(matcher(), bash_meta("ps aux | grep foo"), "system-state");
}
#[test]
fn mount_full_raw() {
    assert_full_raw!(matcher(), bash_meta("mount"), "system-state");
}
#[test]
fn netstat_full_raw() {
    assert_full_raw!(matcher(), bash_meta("netstat -an"), "system-state");
}

// ── Security audit (6) ───────────────────────────────────────────────────────
#[test]
fn pip_list_full_raw() {
    assert_full_raw!(matcher(), bash_meta("pip list"), "security-audit");
}
#[test]
fn npm_ls_full_raw() {
    assert_full_raw!(matcher(), bash_meta("npm ls"), "security-audit");
}
#[test]
fn cargo_audit_full_raw() {
    assert_full_raw!(matcher(), bash_meta("cargo audit"), "security-audit");
}
#[test]
fn cargo_tree_full_raw() {
    assert_full_raw!(matcher(), bash_meta("cargo tree"), "security-audit");
}
#[test]
fn apt_list_installed_full_raw() {
    assert_full_raw!(
        matcher(),
        bash_meta("apt list --installed"),
        "security-audit"
    );
}
#[test]
fn brew_list_full_raw() {
    assert_full_raw!(matcher(), bash_meta("brew list"), "security-audit");
}

// ── Permission (3) ───────────────────────────────────────────────────────────
#[test]
fn ls_la_full_raw() {
    assert_full_raw!(matcher(), bash_meta("ls -la /tmp"), "permission");
}
#[test]
fn stat_full_raw() {
    assert_full_raw!(matcher(), bash_meta("stat /etc/passwd"), "permission");
}
#[test]
fn getfacl_full_raw() {
    assert_full_raw!(matcher(), bash_meta("getfacl /etc"), "permission");
}

// ── Test / Compile preserve ─────────────────────────────────────────────────
#[test]
fn cargo_test_partial() {
    assert_partial!(
        matcher(),
        bash_meta("cargo test --workspace"),
        "test-failure-preserved"
    );
}
#[test]
fn cargo_check_partial() {
    assert_partial!(matcher(), bash_meta("cargo check"), "compile-error");
}
#[test]
fn cargo_build_partial() {
    assert_partial!(
        matcher(),
        bash_meta("cargo build --release"),
        "compile-error"
    );
}
#[test]
fn cargo_clippy_partial() {
    assert_partial!(
        matcher(),
        bash_meta("cargo clippy --all-targets"),
        "compile-error"
    );
}
#[test]
fn tsc_partial() {
    assert_partial!(matcher(), bash_meta("tsc --noEmit"), "compile-error");
}
#[test]
fn pytest_v_partial() {
    assert_partial!(
        matcher(),
        bash_meta("pytest -v tests/"),
        "test-failure-preserved"
    );
}
#[test]
fn pytest_plain_partial() {
    assert_partial!(
        matcher(),
        bash_meta("pytest tests/"),
        "test-failure-preserved"
    );
}
#[test]
fn npm_test_partial() {
    assert_partial!(matcher(), bash_meta("npm test"), "test-failure-preserved");
}
#[test]
fn pnpm_test_partial() {
    assert_partial!(
        matcher(),
        bash_meta("pnpm test -- --runInBand"),
        "test-failure-preserved"
    );
}
#[test]
fn yarn_test_partial() {
    assert_partial!(matcher(), bash_meta("yarn test"), "test-failure-preserved");
}
#[test]
fn go_test_partial() {
    assert_partial!(
        matcher(),
        bash_meta("go test ./..."),
        "test-failure-preserved"
    );
}
#[test]
fn mvn_test_partial() {
    assert_partial!(matcher(), bash_meta("mvn test"), "test-failure-preserved");
}
#[test]
fn ruff_partial() {
    assert_partial!(matcher(), bash_meta("ruff check ."), "compile-error");
}

// ── Read content predicates (4 critical) ────────────────────────────────────
#[test]
fn read_toml_full_raw() {
    assert_full_raw!(matcher(), read_meta("Cargo.toml"), "config-file");
}
#[test]
fn read_env_full_raw() {
    assert_full_raw!(matcher(), read_meta(".env.local"), "env-file");
}
#[test]
fn read_lockfile_full_raw() {
    assert_full_raw!(matcher(), read_meta("Cargo.lock"), "lockfile");
}
#[test]
fn read_license_full_raw() {
    assert_full_raw!(matcher(), read_meta("LICENSE"), "legal-file");
}

// ── Tool-level always_dangerous (2) ──────────────────────────────────────────
#[test]
fn grep_always_dangerous() {
    let meta = CompressionMeta {
        tool_name: "Grep",
        command_pattern: None,
        target_path: None,
        ctx_window: 200_000,
        turn_budget_remaining: 50_000,
        content_kind: ContentKind::Text,
        exit_code: None,
        is_pre_edit_read: false,
    };
    assert_full_raw!(matcher(), meta, "tool-always-dangerous");
}
#[test]
fn file_dependencies_always_dangerous() {
    let meta = CompressionMeta {
        tool_name: "FileDependencies",
        command_pattern: None,
        target_path: None,
        ctx_window: 200_000,
        turn_budget_remaining: 50_000,
        content_kind: ContentKind::Text,
        exit_code: None,
        is_pre_edit_read: false,
    };
    assert_full_raw!(matcher(), meta, "tool-always-dangerous");
}
