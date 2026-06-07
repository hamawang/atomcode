//! Pass-through sandbox.

use anyhow::Result;
use tokio::process::Command;

use super::{Profile, Sandbox};

pub struct NoopSandbox;

impl Sandbox for NoopSandbox {
    fn wrap(&self, cmd: Command, _profile: &Profile) -> Result<Command> {
        Ok(cmd)
    }
    fn name(&self) -> &'static str { "noop" }
}
