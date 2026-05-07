//! Linux sandbox — PR-1 stub.

use anyhow::{bail, Result};
use tokio::process::Command;

use super::{Profile, Sandbox};

pub struct LinuxSandbox;

impl LinuxSandbox {
    pub fn new() -> Self { Self }
}

impl Default for LinuxSandbox {
    fn default() -> Self { Self::new() }
}

impl Sandbox for LinuxSandbox {
    fn wrap(&self, _cmd: Command, _profile: &Profile) -> Result<Command> {
        bail!(
            "Linux OS-level sandbox is not yet implemented (PR-2). \
             Re-run with `--sandbox-mode danger-full-access` to disable sandboxing."
        )
    }
    fn name(&self) -> &'static str { "linux-stub" }
}
