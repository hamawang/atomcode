//! OS-level sandbox for bash command execution.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use tokio::process::Command;

pub mod config;
pub mod noop;

#[cfg(target_os = "macos")]
pub mod macos;

#[cfg(target_os = "linux")]
pub mod linux;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SandboxMode {
    ReadOnly,
    WorkspaceWrite,
    DangerFullAccess,
}

impl Default for SandboxMode {
    fn default() -> Self { Self::WorkspaceWrite }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ApprovalPolicy {
    Untrusted,
    OnFailure,
    OnRequest,
    Never,
}

impl Default for ApprovalPolicy {
    fn default() -> Self { Self::OnRequest }
}

#[derive(Debug, Clone)]
pub struct Profile {
    pub read_paths: Vec<PathBuf>,
    pub write_paths: Vec<PathBuf>,
    pub network: bool,
    pub exec: bool,
}

impl Profile {
    pub fn from_mode(mode: SandboxMode, cwd: &Path) -> Self {
        match mode {
            SandboxMode::ReadOnly => Self {
                read_paths: standard_read_paths(),
                write_paths: vec![],
                network: false,
                exec: true,
            },
            SandboxMode::WorkspaceWrite => Self {
                read_paths: standard_read_paths(),
                write_paths: workspace_write_paths(cwd),
                network: false,
                exec: true,
            },
            SandboxMode::DangerFullAccess => Self {
                read_paths: vec![PathBuf::from("/")],
                write_paths: vec![PathBuf::from("/")],
                network: true,
                exec: true,
            },
        }
    }
}

fn standard_read_paths() -> Vec<PathBuf> {
    let mut paths = vec![
        PathBuf::from("/usr"),
        PathBuf::from("/bin"),
        PathBuf::from("/sbin"),
        PathBuf::from("/lib"),
        PathBuf::from("/lib64"),
        PathBuf::from("/etc"),
        PathBuf::from("/opt"),
        PathBuf::from("/private/etc"),
        PathBuf::from("/Library/Developer"),
        PathBuf::from("/System/Library"),
        PathBuf::from("/Applications"),
    ];
    if let Some(home) = dirs::home_dir() {
        paths.push(home);
    }
    paths
}

fn workspace_write_paths(cwd: &Path) -> Vec<PathBuf> {
    // macOS has /tmp -> /private/tmp and /var/folders -> /private/var/folders
    // symlinks. sandbox-exec checks against canonical paths, so we must add
    // both the user-visible and canonical forms (or canonicalize). We use
    // canonicalize() with a fallback to the original path.
    let canonical_cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
    let canonical_tmp = std::env::temp_dir()
        .canonicalize()
        .unwrap_or_else(|_| std::env::temp_dir());

    let mut paths = vec![
        canonical_cwd,
        canonical_tmp,
        PathBuf::from("/private/var/folders"),
        PathBuf::from("/private/tmp"),
        PathBuf::from("/tmp"),
    ];
    if let Some(home) = dirs::home_dir() {
        paths.push(home.join(".atomcode"));
    }
    paths
}

pub trait Sandbox: Send + Sync {
    fn wrap(&self, cmd: Command, profile: &Profile) -> Result<Command>;
    fn name(&self) -> &'static str;
}

pub fn build(mode: SandboxMode) -> Box<dyn Sandbox> {
    if mode == SandboxMode::DangerFullAccess {
        return Box::new(noop::NoopSandbox);
    }
    #[cfg(target_os = "macos")]
    return Box::new(macos::MacosSandbox::new());
    #[cfg(target_os = "linux")]
    return Box::new(linux::LinuxSandbox::new());
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    return Box::new(noop::NoopSandbox);
}

pub fn is_sandbox_denial(stderr: &str, exit_code: Option<i32>) -> bool {
    if stderr.contains("Sandbox: deny") || exit_code == Some(153) {
        return true;
    }
    if stderr.contains("Operation not permitted") {
        return true;
    }
    false
}
