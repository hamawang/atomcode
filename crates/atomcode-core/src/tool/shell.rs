/// Cross-platform shell execution abstraction.
///
/// Provides a unified interface for executing shell commands across
/// different platforms (Unix/bash, Windows/cmd.exe).

use tokio::process::Command;

/// Represents a shell executor for a specific platform.
pub trait ShellExecutor: Send + Sync {
    /// Returns the shell program name (e.g., "bash", "cmd.exe").
    fn program(&self) -> &str;

    /// Returns the arguments to pass to the shell to execute a command.
    fn args(&self, command: &str) -> Vec<String>;

    /// Creates a `Command` ready to execute the given command string.
    fn create_command(&self, command: &str) -> Command {
        let mut cmd = Command::new(self.program());
        cmd.args(self.args(command));
        cmd
    }
}

/// Unix shell executor using bash.
pub struct BashShell;

impl ShellExecutor for BashShell {
    fn program(&self) -> &str {
        "bash"
    }

    fn args(&self, command: &str) -> Vec<String> {
        vec!["-lc".to_string(), command.to_string()]
    }
}

/// Windows shell executor using cmd.exe.
pub struct CmdShell;

impl ShellExecutor for CmdShell {
    fn program(&self) -> &str {
        "cmd.exe"
    }

    fn args(&self, command: &str) -> Vec<String> {
        vec!["/C".to_string(), command.to_string()]
    }
}

/// Creates the appropriate shell executor for the current platform.
pub fn create_shell() -> Box<dyn ShellExecutor> {
    if cfg!(windows) {
        Box::new(CmdShell)
    } else {
        Box::new(BashShell)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_shell_returns_platform_specific() {
        let shell = create_shell();
        if cfg!(windows) {
            assert_eq!(shell.program(), "cmd.exe");
        } else {
            assert_eq!(shell.program(), "bash");
        }
    }

    #[test]
    fn bash_shell_args() {
        let shell = BashShell;
        assert_eq!(shell.program(), "bash");
        let args = shell.args("echo hello");
        assert_eq!(args, vec!["-lc".to_string(), "echo hello".to_string()]);
    }

    #[test]
    fn cmd_shell_args() {
        let shell = CmdShell;
        assert_eq!(shell.program(), "cmd.exe");
        let args = shell.args("echo hello");
        assert_eq!(args, vec!["/C".to_string(), "echo hello".to_string()]);
    }
}
