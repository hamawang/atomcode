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

/// Same orchestration as `atomcode codingplan` and TUI `/codingplan`: load
/// config (or defaults if the file is missing), run [`run`], persist on
/// success, stamp the sync marker, and return the rendered report string.
pub fn run_cli_sync_flow() -> anyhow::Result<String> {
    let path = Config::default_path();
    let mut config = Config::load(&path).unwrap_or_else(|_| Config {
        default_provider: String::new(),
        default_workdir: None,
        providers: std::collections::HashMap::new(),
        datalog: Default::default(),
        auto_update: true,
        reflection_cadence: 7,
        notifications: Default::default(),
    });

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
