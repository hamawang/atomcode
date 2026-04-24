// crates/atomcode-core/src/coding_plan/mod.rs
//
// CodingPlan integration: claim the free plan, fetch the eligible model
// list, set up matching provider entries, and pull plan status. Drives
// `atomcode codingplan` (CLI), `/codingplan` (TUI), and ACP
// `session/set_mode` (modeId `codingplan`); they share the orchestrator in
// `setup` and differ only in how the returned `SetupReport` is rendered.
//
// All three REST endpoints live on `api.gitcode.com` (distinct host from
// `atomgit.com` where the OAuth flow runs; same backend — the token
// obtained from atomgit OAuth authenticates both). The shared UA
// (`ATOMCODE_USER_AGENT`) is honoured by every request so AtomGit's
// API gateway sees a consistent `atomcode/<ver>` identifier.

pub mod client;
pub mod setup;
pub mod sync_marker;
pub mod types;

pub use client::{Client, API_BASE};
pub use setup::{run, SetupReport, StepResult};
pub use sync_marker::{read_last_sync, write_last_sync_now};
pub use types::{ClaimResponse, ModelEntry, PlanInfo, StatusResponse, UsageInfo};

use crate::config::Config;

fn default_codingplan_config() -> Config {
    Config {
        default_provider: String::new(),
        default_workdir: None,
        providers: std::collections::HashMap::new(),
        datalog: Default::default(),
        auto_update: true,
        reflection_cadence: 7,
        notifications: Default::default(),
    }
}

fn is_not_found_error(err: &anyhow::Error) -> bool {
    err.chain().any(|cause| {
        cause
            .downcast_ref::<std::io::Error>()
            .is_some_and(|ioe| ioe.kind() == std::io::ErrorKind::NotFound)
    })
}

fn load_codingplan_config(path: &std::path::Path) -> anyhow::Result<Config> {
    match Config::load(path) {
        Ok(cfg) => Ok(cfg),
        Err(err) if is_not_found_error(&err) => Ok(default_codingplan_config()),
        Err(err) => Err(anyhow::anyhow!(
            "failed to load existing config {}: {err:#}",
            path.display()
        )),
    }
}

/// Same orchestration as `atomcode codingplan` and TUI `/codingplan`: load
/// config (or defaults if the file is missing), run [`run`], persist on
/// success, stamp the sync marker, and return the rendered report string.
pub fn run_cli_sync_flow() -> anyhow::Result<String> {
    let path = Config::default_path();
    let mut config = load_codingplan_config(&path)?;

    let report = run(&mut config)?;

    if report.should_persist_config() {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Err(e) = config.save(&path) {
            eprintln!("  ⚠ Failed to save config to {}: {:#}", path.display(), e);
        }
        if let Err(e) = write_last_sync_now() {
            eprintln!("  ⚠ Failed to write codingplan sync marker: {:#}", e);
        }
    }

    Ok(report.render())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_codingplan_config_uses_defaults_when_file_is_missing() {
        let base = std::env::temp_dir().join(format!(
            "atomcode_codingplan_missing_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock before unix epoch")
                .as_nanos()
        ));
        let path = base.join("config.toml");

        let cfg = load_codingplan_config(&path).expect("missing config should use defaults");
        assert!(cfg.default_provider.is_empty());
        assert!(cfg.providers.is_empty());
        assert!(cfg.auto_update);
        assert_eq!(cfg.reflection_cadence, 7);
    }

    #[test]
    fn load_codingplan_config_errors_on_invalid_existing_config() {
        let base = std::env::temp_dir().join(format!(
            "atomcode_codingplan_invalid_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock before unix epoch")
                .as_nanos()
        ));
        std::fs::create_dir_all(&base).expect("create temp dir");
        let path = base.join("config.toml");
        std::fs::write(&path, "default_provider = [").expect("write invalid toml");

        let err = load_codingplan_config(&path).expect_err("invalid config should fail");
        let msg = err.to_string();
        assert!(
            msg.contains("failed to load existing config"),
            "unexpected error: {msg}"
        );

        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir_all(&base);
    }
}

