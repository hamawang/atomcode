//! macOS Seatbelt (sandbox-exec) implementation.

use anyhow::Result;
use tokio::process::Command;

use super::{Profile, Sandbox};

const SBPL_BASE: &str = include_str!("macos_profile/base.sbpl");
const SBPL_WORKSPACE_WRITE: &str = include_str!("macos_profile/workspace_write.sbpl");

pub struct MacosSandbox;

impl MacosSandbox {
    pub fn new() -> Self { Self }

    fn build_sbpl(profile: &Profile) -> String {
        let mut sbpl = String::from(SBPL_BASE);
        sbpl.push('\n');

        // Note: read_paths are kept in the Profile API for cross-platform
        // parity (Linux landlock will enforce them in PR-2), but on macOS
        // the base.sbpl already grants all reads. macOS sandbox-exec on
        // 15.6+ aborts when given (subpath ...) filters on file-read*, and
        // restricting reads breaks legitimate tool startup (linker loading
        // dyld caches, locale lookup, etc.) anyway.
        let _ = &profile.read_paths;

        if !profile.write_paths.is_empty() {
            sbpl.push_str(SBPL_WORKSPACE_WRITE);
            sbpl.push('\n');
            for p in &profile.write_paths {
                sbpl.push_str(&format!(
                    "(allow file-write* (subpath {}))\n",
                    sbpl_escape_path(p),
                ));
            }
        }

        if profile.network {
            sbpl.push_str("(allow network*)\n");
        }

        sbpl
    }
}

impl Default for MacosSandbox {
    fn default() -> Self { Self::new() }
}

impl Sandbox for MacosSandbox {
    fn wrap(&self, cmd: Command, profile: &Profile) -> Result<Command> {
        let sbpl = Self::build_sbpl(profile);

        let std_cmd = cmd.as_std();
        let mut wrapped = Command::new("/usr/bin/sandbox-exec");
        wrapped.arg("-p").arg(&sbpl);
        wrapped.arg("--");
        wrapped.arg(std_cmd.get_program());
        for arg in std_cmd.get_args() {
            wrapped.arg(arg);
        }
        for (k, v) in std_cmd.get_envs() {
            match v {
                Some(v) => { wrapped.env(k, v); }
                None => { wrapped.env_remove(k); }
            }
        }
        if let Some(d) = std_cmd.get_current_dir() {
            wrapped.current_dir(d);
        }

        Ok(wrapped)
    }

    fn name(&self) -> &'static str { "macos-seatbelt" }
}

fn sbpl_escape_path(p: &std::path::Path) -> String {
    let s = p.to_string_lossy();
    let escaped: String = s
        .chars()
        .flat_map(|c| match c {
            '\\' => "\\\\".chars().collect::<Vec<_>>(),
            '"' => "\\\"".chars().collect::<Vec<_>>(),
            other => vec![other],
        })
        .collect();
    format!("\"{}\"", escaped)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn sbpl_escapes_quote_in_path() {
        let p = PathBuf::from("/tmp/has\"quote");
        let escaped = sbpl_escape_path(&p);
        assert_eq!(escaped, "\"/tmp/has\\\"quote\"");
    }

    #[test]
    fn build_sbpl_for_read_only_has_deny_network() {
        let profile = Profile {
            read_paths: vec![],
            write_paths: vec![],
            network: false,
            exec: true,
        };
        let sbpl = MacosSandbox::build_sbpl(&profile);
        assert!(sbpl.contains("(deny network*)"));
        assert!(!sbpl.contains("(allow network*)"));
    }

    #[test]
    fn build_sbpl_for_workspace_write_has_writes() {
        let profile = Profile {
            read_paths: vec![],
            write_paths: vec![PathBuf::from("/tmp/cwd")],
            network: false,
            exec: true,
        };
        let sbpl = MacosSandbox::build_sbpl(&profile);
        assert!(sbpl.contains("(allow file-write* (subpath \"/tmp/cwd\"))"));
    }

    #[test]
    fn build_sbpl_with_network_allows_network() {
        let profile = Profile {
            read_paths: vec![],
            write_paths: vec![],
            network: true,
            exec: true,
        };
        let sbpl = MacosSandbox::build_sbpl(&profile);
        assert!(sbpl.contains("(allow network*)"));
    }
}
