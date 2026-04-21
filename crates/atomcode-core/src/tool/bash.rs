use std::sync::OnceLock;
use std::time::{Duration, Instant};

use anyhow::Result;
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::json;
use tokio::io::AsyncReadExt;
use tokio::process::Command;

use super::{ApprovalRequirement, Tool, ToolContext, ToolDef, ToolResult};

pub struct BashTool;

/// Default overall timeout for bash commands. Bumped from 30→60 so common long
/// commands (cargo build cold, mvn download, npm install, git clone) don't need
/// the model to remember to pass `timeout`. Still capped at 300s in execute().
const DEFAULT_TIMEOUT_SECS: u64 = 60;

/// How long a process can be silent (no new stdout/stderr) AFTER having emitted
/// something, before we kill it. Bumped from 30→90 to tolerate legitimate silent
/// phases (file lock waits, dependency downloads, linker blocking, large file
/// reads). This is NOT tool- or language-specific — any process with these
/// patterns benefits. Tradeoff: genuine deadlocks wait 60s longer than before.
const SILENT_KILL_SECS: u64 = 90;

/// Deserialize a u64 that may arrive as a JSON string (weak models often quote integers).
fn deserialize_lenient_u64<'de, D>(deserializer: D) -> std::result::Result<Option<u64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de;

    struct LenientU64;

    impl<'de> de::Visitor<'de> for LenientU64 {
        type Value = Option<u64>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a u64 or a string containing a u64")
        }
        fn visit_none<E: de::Error>(self) -> std::result::Result<Self::Value, E> { Ok(None) }
        fn visit_unit<E: de::Error>(self) -> std::result::Result<Self::Value, E> { Ok(None) }
        fn visit_u64<E: de::Error>(self, v: u64) -> std::result::Result<Self::Value, E> { Ok(Some(v)) }
        fn visit_i64<E: de::Error>(self, v: i64) -> std::result::Result<Self::Value, E> {
            if v >= 0 { Ok(Some(v as u64)) } else { Err(de::Error::custom("negative timeout")) }
        }
        fn visit_f64<E: de::Error>(self, v: f64) -> std::result::Result<Self::Value, E> { Ok(Some(v as u64)) }
        fn visit_str<E: de::Error>(self, v: &str) -> std::result::Result<Self::Value, E> {
            let s = v.trim();
            // Try u64 first, then f64 (models often send "60.0" instead of 60)
            s.parse::<u64>().map(Some)
                .or_else(|_| s.parse::<f64>().map(|f| Some(f as u64)))
                .map_err(de::Error::custom)
        }
    }

    deserializer.deserialize_any(LenientU64)
}

#[derive(Deserialize)]
struct BashArgs {
    command: String,
    #[serde(default, deserialize_with = "deserialize_lenient_u64")]
    timeout: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RemediationCategory {
    SessionPathMissing,
    ToolchainNotInstalled,
    InvalidExecutable,
    MissingBinary,
    UnknownError,
}

impl RemediationCategory {
    fn as_str(self) -> &'static str {
        match self {
            Self::SessionPathMissing => "SESSION_PATH_MISSING",
            Self::ToolchainNotInstalled => "TOOLCHAIN_NOT_INSTALLED",
            Self::InvalidExecutable => "INVALID_EXECUTABLE",
            Self::MissingBinary => "MISSING_BINARY",
            Self::UnknownError => "UNKNOWN_ERROR",
        }
    }
}

#[derive(Clone, Debug)]
struct RemediationError {
    category: RemediationCategory,
    summary: String,
    actions: Vec<String>,
    diagnostics: Vec<String>,
}

impl RemediationError {
    fn render(&self) -> String {
        let mut out = String::new();
        out.push_str("[remediation]\n");
        out.push_str(&format!("category: {}\n", self.category.as_str()));

        for (line_idx, line) in self.summary.lines().enumerate() {
            if line_idx == 0 {
                out.push_str(&format!("summary: {}\n", line));
            } else {
                out.push_str(&format!("         {}\n", line));
            }
        }

        if !self.actions.is_empty() {
            out.push_str("actions:\n");
            for (idx, action) in self.actions.iter().enumerate() {
                let mut lines = action.lines();
                if let Some(first_line) = lines.next() {
                    out.push_str(&format!("  {}. {}\n", idx + 1, first_line));
                    for line in lines {
                        out.push_str(&format!("      {}\n", line));
                    }
                }
            }
        }

        if !self.diagnostics.is_empty() {
            out.push_str("diagnostics:\n");
            for item in &self.diagnostics {
                let mut lines = item.lines();
                if let Some(first_line) = lines.next() {
                    out.push_str(&format!("  - {}\n", first_line));
                    for line in lines {
                        out.push_str(&format!("    {}\n", line));
                    }
                }
            }
        }

        out
    }
}

impl std::fmt::Display for RemediationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.render())
    }
}

#[derive(Clone, Debug, Default)]
struct RustPreflight {
    rewritten_command: Option<String>,
    recovered_path: Option<std::ffi::OsString>,
    notes: Vec<String>,
    remediation: Option<RemediationError>,
}

#[async_trait]
impl Tool for BashTool {
    fn definition(&self) -> ToolDef {
        ToolDef {
            name: "bash",
            description: "Execute a shell command. Use for: build, test, git, install deps.\n\
                Do NOT use for: reading files (use read_file), searching (use grep), editing (use edit_file).\n\
                Do NOT start servers or long-running processes — the user manages those.\n\
                Default timeout: 60s. Destructive commands require user confirmation.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "command": { "type": "string", "description": "The bash command to execute" },
                    "timeout": { "type": "integer", "description": "Max wait seconds (default 60, max 300)" }
                },
                "required": ["command"]
            }),
        }
    }

    fn approval(&self, args: &str) -> ApprovalRequirement {
        let parsed = match serde_json::from_str::<BashArgs>(args) {
            Ok(p) => p,
            Err(_) => {
                // Fail-closed: unparseable args require approval.
                return ApprovalRequirement::RequireApproval(
                    "Could not parse bash arguments for safety check.".to_string(),
                );
            }
        };
        if let Some(reason) = check_destructive_command(&parsed.command) {
            return ApprovalRequirement::RequireApproval(reason);
        }
        ApprovalRequirement::AutoApprove
    }

    async fn execute(&self, args: &str, ctx: &ToolContext) -> Result<ToolResult> {
        let mut result = bash_execute(args, ctx).await?;

        // Detect `cd` commands and update the shared working directory so the
        // status bar and subsequent bash calls reflect the change.  Without
        // this, `cd /path` in a child process only affects that process — the
        // TUI keeps showing the old directory.
        if result.success {
            if let Ok(parsed) = serde_json::from_str::<BashArgs>(args) {
                if let Some(new_dir) = detect_cd_target(&parsed.command) {
                    let current = ctx.working_dir.read().await.clone();
                    let resolved = if new_dir.starts_with('/') {
                        std::path::PathBuf::from(&new_dir)
                    } else if new_dir.starts_with('~') {
                        dirs::home_dir()
                            .map(|h| h.join(new_dir.strip_prefix("~/").unwrap_or(&new_dir[1..])))
                            .unwrap_or_else(|| std::path::PathBuf::from(&new_dir))
                    } else {
                        current.join(&new_dir)
                    };
                    let resolved = std::fs::canonicalize(&resolved).unwrap_or(resolved);
                    if resolved.is_dir() {
                        let mut wd = ctx.working_dir.write().await;
                        *wd = resolved;
                    }
                }
            }
        }

        // Append cwd to every bash result so model always knows where it is.
        let wd = ctx.working_dir.read().await;
        result.output.push_str(&format!("\n[cwd: {}]", wd.display()));
        Ok(result)
    }
}

async fn bash_execute(args: &str, ctx: &ToolContext) -> Result<ToolResult> {
        let mut parsed: BashArgs = serde_json::from_str(args)?;
        // Strip model-added tail/head pipes — framework's truncation handles output length.
        parsed.command = strip_output_pipes(&parsed.command);
        let preflight = rust_command_preflight(&parsed.command);
        if let Some(rewritten) = preflight.rewritten_command {
            parsed.command = rewritten;
        }
        if let Some(remediation) = preflight.remediation {
            return Ok(ToolResult {
                call_id: String::new(),
                output: remediation.render(),
                success: false,
            });
        }

        // Cap timeout: model may request absurdly large values. Max 5 min.
        let timeout_secs = parsed.timeout.unwrap_or(DEFAULT_TIMEOUT_SECS).min(300);
        let start_instant = Instant::now();

        let wd = ctx.working_dir.read().await.clone();

        // Platform-aware shell: cmd.exe on Windows, bash on Unix
        #[cfg(target_os = "windows")]
        let mut child = {
            let mut cmd = Command::new("cmd.exe");
            cmd.args(&["/C", &parsed.command])
                .current_dir(&wd)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped());
            apply_recovered_path_env(&mut cmd, &preflight);
            match cmd.spawn() {
                Ok(child) => child,
                Err(err) => {
                    let remediation = build_spawn_remediation(
                        &parsed.command,
                        &wd,
                        &err.to_string(),
                        Some(RemediationCategory::MissingBinary),
                    );
                    return Ok(ToolResult {
                        call_id: String::new(),
                        output: remediation.render(),
                        success: false,
                    });
                }
            }
        };

        #[cfg(not(target_os = "windows"))]
        let mut child = {
            let mut cmd = Command::new("bash");
            cmd.arg("-c")
                .arg(&parsed.command)
                .current_dir(&wd)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped());
            apply_recovered_path_env(&mut cmd, &preflight);
            // Detach child from the controlling terminal so neither it nor any
            // grandchild (ssh, git credential helpers, server-side hook output
            // rendered by git) can write directly to /dev/tty.  Without this,
            // programs that open /dev/tty bypass our piped stdout/stderr and
            // scribble ANSI escape sequences onto the TUI — producing artifacts
            // like the [PASSED] box from AtomGit push hooks.
            unsafe {
                cmd.pre_exec(|| {
                    extern "C" {
                        fn setsid() -> i32;
                        fn open(path: *const u8, oflag: i32) -> i32;
                        fn close(fd: i32) -> i32;
                        fn ioctl(fd: i32, request: u64, ...) -> i32;
                    }
                    // Create a new session — detaches from the controlling
                    // terminal so /dev/tty opens fail.
                    setsid();
                    // Belt-and-suspenders: also try to explicitly detach using
                    // TIOCNOTTY, which works even when setsid alone doesn't
                    // fully sever the connection on some macOS versions.
                    const O_RDWR: i32 = 2;
                    #[cfg(target_os = "macos")]
                    const TIOCNOTTY: u64 = 0x20007471;
                    #[cfg(not(target_os = "macos"))]
                    const TIOCNOTTY: u64 = 0x5422;
                    let tty_fd = open(b"/dev/tty\0".as_ptr(), O_RDWR);
                    if tty_fd >= 0 {
                        ioctl(tty_fd, TIOCNOTTY);
                        close(tty_fd);
                    }
                    Ok(())
                });
            }
            match cmd.spawn() {
                Ok(child) => child,
                Err(err) => {
                    let remediation = build_spawn_remediation(
                        &parsed.command,
                        &wd,
                        &err.to_string(),
                        Some(RemediationCategory::MissingBinary),
                    );
                    return Ok(ToolResult {
                        call_id: String::new(),
                        output: remediation.render(),
                        success: false,
                    });
                }
            }
        };

        let mut stdout = child.stdout.take().unwrap();
        let mut stderr = child.stderr.take().unwrap();

        let mut stdout_buf = Vec::new();
        let mut stderr_buf = Vec::new();

        // Wait for process to finish or timeout. Read stdout/stderr concurrently.
        // Idle detection: if output stops for SILENT_KILL_SECS after having produced
        // some output, assume the command is truly stuck. This threshold needs to
        // tolerate legitimate silent phases common across many tools/languages
        // (build cache scan, dep lock waits, dep downloads, large file I/O, linking,
        // compiler type-check pass, etc.) — none of which emit progress to stdout.
        let idle_timeout = Duration::from_secs(SILENT_KILL_SECS);
        let has_any_output = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let has_out_1 = has_any_output.clone();
        let has_out_2 = has_any_output.clone();
        let result = tokio::time::timeout(
            Duration::from_secs(timeout_secs),
            async {
                let (_, _) = tokio::join!(
                    async {
                        let mut buf = vec![0u8; 65536];
                        loop {
                            match tokio::time::timeout(idle_timeout, stdout.read(&mut buf)).await {
                                Ok(Ok(0)) => break,
                                Ok(Ok(n)) => {
                                    stdout_buf.extend_from_slice(&buf[..n]);
                                    has_out_1.store(true, std::sync::atomic::Ordering::Relaxed);
                                }
                                Ok(Err(_)) => break,
                                Err(_) => {
                                    // No new stdout for 3s — if we have ANY output, break
                                    if has_out_1.load(std::sync::atomic::Ordering::Relaxed) {
                                        break;
                                    }
                                }
                            }
                        }
                    },
                    async {
                        let mut buf = vec![0u8; 65536];
                        loop {
                            match tokio::time::timeout(idle_timeout, stderr.read(&mut buf)).await {
                                Ok(Ok(0)) => break,
                                Ok(Ok(n)) => {
                                    stderr_buf.extend_from_slice(&buf[..n]);
                                    has_out_2.store(true, std::sync::atomic::Ordering::Relaxed);
                                }
                                Ok(Err(_)) => break,
                                Err(_) => {
                                    if has_out_2.load(std::sync::atomic::Ordering::Relaxed) {
                                        break;
                                    }
                                }
                            }
                        }
                    }
                );

                match child.try_wait() {
                    Ok(Some(status)) => Some(status.success()),
                    _ => None,
                }
            }
        ).await;

        let stdout_str = String::from_utf8_lossy(&stdout_buf).to_string();
        let stderr_str = String::from_utf8_lossy(&stderr_buf).to_string();

        // Commands with & (backgrounded processes) may return non-zero even on success.
        // pkill returns 1 when no process matched. These shouldn't be marked as failures.
        let has_background = parsed.command.contains(" &");
        let has_pkill = parsed.command.contains("pkill");

        // Total elapsed wall-clock — appended to every result so the agent can
        // judge "slow but succeeded" vs "stalled/hung" without any per-tool
        // pattern matching. Purely numeric, tech-neutral.
        let elapsed_secs = start_instant.elapsed().as_secs_f64();
        let elapsed_marker = format!("[elapsed: {:.1}s]", elapsed_secs);

        match result {
            Ok(Some(success)) => {
                let mut combined = format_output(&stdout_str, &stderr_str);
                // For background/pkill commands: non-empty output = success
                let effective_success = success || has_background || (has_pkill && !combined.is_empty());
                if !preflight.notes.is_empty() {
                    let prefix = preflight.notes.join("\n");
                    combined = if combined.is_empty() {
                        prefix
                    } else {
                        format!("{}\n{}", prefix, combined)
                    };
                }

                if !effective_success && !combined.is_empty() {
                    if let Some(remediation) = classify_runtime_failure(&parsed.command, &combined, &wd) {
                        combined.push_str("\n\n");
                        combined.push_str(&remediation.render());
                    }
                    combined.push_str("\n\n[IMPORTANT: Command failed. Read the error above and fix the root cause. Do NOT retry the same command.]");
                }
                // Prepend elapsed so it's visible even when output is truncated later
                let output = if combined.is_empty() {
                    elapsed_marker
                } else {
                    format!("{}\n{}", elapsed_marker, combined)
                };
                Ok(ToolResult { call_id: String::new(), output, success: effective_success })
            }
            Ok(None) => {
                // Process still running but output stopped for SILENT_KILL_SECS = likely stuck.
                // Kill it. Include elapsed time so agent can tell slow-work vs deadlock.
                let _ = child.kill().await;
                let combined = format_output(&stdout_str, &stderr_str);
                let output = if combined.is_empty() {
                    format!(
                        "{} [killed: no output for {}s — treat as stuck, don't retry the same command]",
                        elapsed_marker, SILENT_KILL_SECS
                    )
                } else {
                    format!(
                        "{}\n{}\n\n[killed: no new output for {}s — output above is partial]",
                        elapsed_marker, combined, SILENT_KILL_SECS
                    )
                };
                Ok(ToolResult { call_id: String::new(), output, success: false })
            }
            Err(_) => {
                // Hard timeout — kill it
                let _ = child.kill().await;
                let combined = format_output(&stdout_str, &stderr_str);
                let output = if combined.is_empty() {
                    format!("{} [timed out after {}s with no output]", elapsed_marker, timeout_secs)
                } else {
                    format!(
                        "{}\n{}\n\n[timed out after {}s — consider passing a larger `timeout` if this command legitimately takes longer]",
                        elapsed_marker, combined, timeout_secs
                    )
                };
                Ok(ToolResult { call_id: String::new(), output, success: false })
            }
        }
    }

/// Apply PATH recovery only to the spawned child process.
///
/// Intentionally avoids mutating global process environment (`std::env::set_var`)
/// to prevent cross-request races in concurrent tool calls.
fn apply_recovered_path_env(cmd: &mut Command, preflight: &RustPreflight) {
    if let Some(path) = &preflight.recovered_path {
        cmd.env("PATH", path);
    }
}

fn rust_command_preflight(command: &str) -> RustPreflight {
    let mut out = RustPreflight::default();
    let Some((start, end, token)) = first_command_token(command) else {
        return out;
    };
    let Some(tool_name) = normalize_rust_tool_name(&token) else {
        return out;
    };

    if is_path_like(&token) {
        if !std::path::Path::new(&token).is_file() {
            out.remediation = Some(RemediationError {
                category: RemediationCategory::InvalidExecutable,
                summary: format!("Configured Rust executable does not exist: {}", token),
                actions: vec![
                    "Fix the command to use a valid executable path.".to_string(),
                    "Or run with command name only after PATH includes Rust toolchain bin.".to_string(),
                ],
                diagnostics: vec![format!("command={}", command)],
            });
        }
        return out;
    }

    if which_on_path(&token).is_some() {
        out.notes
            .push(format!("[rust-preflight] {} resolved via PATH", tool_name));
        return out;
    }

    if let Some(abs_tool) = find_rust_tool_in_user_home(tool_name) {
        if let Some(parent) = abs_tool.parent() {
            if let Some(path) = prepend_to_path(parent) {
                out.recovered_path = Some(path);
                out.notes.push(format!(
                    "[rust-preflight] child PATH recovered with {}",
                    parent.display()
                ));
            }
        }
        out.rewritten_command = Some(rewrite_token_range(command, start, end, &quote_shell_path(&abs_tool)));
        out.notes.push(format!(
            "[rust-preflight] executing with absolute fallback {}",
            abs_tool.display()
        ));
        return out;
    }

    out.remediation = Some(RemediationError {
        category: RemediationCategory::ToolchainNotInstalled,
        summary: format!(
            "Rust toolchain command `{}` is unavailable (not found on PATH and no user install path detected).",
            tool_name
        ),
        actions: vec![
            "Install Rust via https://rustup.rs/ and reopen the terminal.".to_string(),
            "After install, verify with `rustup --version`, `rustc --version`, and `cargo --version`.".to_string(),
        ],
        diagnostics: vec![format!("command={}", command)],
    });
    out
}

fn classify_runtime_failure(
    command: &str,
    output: &str,
    working_dir: &std::path::Path,
) -> Option<RemediationError> {
    let (_, _, token) = first_command_token(command)?;
    let tool_name = normalize_rust_tool_name(&token)?;
    let lower = output.to_lowercase();
    let missing_cmd = lower.contains("is not recognized as an internal or external command")
        || lower.contains("the term")
            && lower.contains("is not recognized")
        || lower.contains("command not found");
    if missing_cmd {
        if let Some(abs_tool) = find_rust_tool_in_user_home(tool_name) {
            let bin = abs_tool.parent().map(|p| p.display().to_string()).unwrap_or_default();
            return Some(RemediationError {
                category: RemediationCategory::SessionPathMissing,
                summary: format!(
                    "Rust tool `{}` exists but current shell session cannot resolve it via PATH.",
                    tool_name
                ),
                actions: vec![
                    format!("Current shell fix: set PATH to include `{}`.", bin),
                    format!("Retry command with absolute executable `{}`.", abs_tool.display()),
                ],
                diagnostics: vec![
                    format!("cwd={}", working_dir.display()),
                    format!("command={}", command),
                ],
            });
        }
        return Some(RemediationError {
            category: RemediationCategory::ToolchainNotInstalled,
            summary: format!("Rust tool `{}` is not available in this environment.", tool_name),
            actions: vec![
                "Install Rust with rustup: https://rustup.rs/".to_string(),
                "Then reopen this terminal session and verify rustup/rustc/cargo versions.".to_string(),
            ],
            diagnostics: vec![
                format!("cwd={}", working_dir.display()),
                format!("command={}", command),
            ],
        });
    }
    None
}

fn build_spawn_remediation(
    command: &str,
    working_dir: &std::path::Path,
    error_text: &str,
    preferred: Option<RemediationCategory>,
) -> RemediationError {
    let category = preferred.unwrap_or(RemediationCategory::UnknownError);
    RemediationError {
        category,
        summary: format!("Failed to launch shell command: {}", error_text),
        actions: vec![
            "Verify the command and executable name are valid.".to_string(),
            "If this is a Rust command, run rustup/rustc/cargo version checks first.".to_string(),
        ],
        diagnostics: vec![
            format!("cwd={}", working_dir.display()),
            format!("command={}", command),
        ],
    }
}

fn first_command_token(command: &str) -> Option<(usize, usize, String)> {
    let trimmed_start = command.len().saturating_sub(command.trim_start().len());
    let s = &command[trimmed_start..];
    if s.is_empty() {
        return None;
    }
    let mut chars = s.char_indices();
    let (_, first) = chars.next()?;
    if first == '"' || first == '\'' {
        let quote = first;
        let mut iter = chars;
        while let Some((idx, ch)) = iter.next() {
            if ch == '\\' {
                iter.next();
                continue;
            }
            if ch == quote {
                let start = trimmed_start + 1;
                let end = trimmed_start + idx;
                return Some((start, end, s[1..idx].to_string()));
            }
        }
        return None;
    }
    let end_rel = s
        .find(|c: char| c.is_whitespace() || c == ';' || c == '|' || c == '&')
        .unwrap_or(s.len());
    if end_rel == 0 {
        return None;
    }
    let start = trimmed_start;
    let end = trimmed_start + end_rel;
    Some((start, end, s[..end_rel].to_string()))
}

fn normalize_rust_tool_name(token: &str) -> Option<&'static str> {
    let name = std::path::Path::new(token)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(token)
        .to_ascii_lowercase();
    let normalized = if let Some(stripped) = name.strip_suffix(".exe") {
        stripped
    } else {
        &name
    };
    match normalized {
        "cargo" => Some("cargo"),
        "rustc" => Some("rustc"),
        "rustup" => Some("rustup"),
        _ => None,
    }
}

fn is_path_like(token: &str) -> bool {
    token.contains('\\') || token.contains('/') || token.contains(':')
}

fn rewrite_token_range(command: &str, start: usize, end: usize, replacement: &str) -> String {
    let mut out = String::with_capacity(command.len() + replacement.len() + 8);
    out.push_str(&command[..start]);
    out.push_str(replacement);
    out.push_str(&command[end..]);
    out
}

fn quote_shell_path(path: &std::path::Path) -> String {
    format!("\"{}\"", path.display())
}

fn find_rust_tool_in_user_home(tool_name: &str) -> Option<std::path::PathBuf> {
    let home = dirs::home_dir()?;
    let mut candidate = home.join(".cargo").join("bin").join(tool_name);
    if cfg!(windows) {
        candidate.set_extension("exe");
    }
    if candidate.is_file() {
        Some(candidate)
    } else {
        None
    }
}

static CACHED_PATH: OnceLock<Vec<std::path::PathBuf>> = OnceLock::new();

fn get_cached_path() -> &'static Vec<std::path::PathBuf> {
    CACHED_PATH.get_or_init(|| {
        match std::env::var_os("PATH") {
            Some(path) => std::env::split_paths(&path).collect(),
            None => Vec::new(),
        }
    })
}

fn prepend_to_path(dir: &std::path::Path) -> Option<std::ffi::OsString> {
    let mut parts = vec![dir.to_path_buf()];
    parts.extend(get_cached_path().clone());
    std::env::join_paths(parts).ok()
}

fn which_on_path(cmd: &str) -> Option<std::path::PathBuf> {
    if is_path_like(cmd) {
        let p = std::path::PathBuf::from(cmd);
        return if p.is_file() { Some(p) } else { None };
    }
    let cached_path = get_cached_path();
    if cached_path.is_empty() {
        return None;
    }
    let exts: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".EXE;.BAT;.CMD;.COM".to_string())
            .split(';')
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| {
                if s.starts_with('.') {
                    s.to_string()
                } else {
                    format!(".{}", s)
                }
            })
            .chain(std::iter::once(String::new()))
            .collect()
    } else {
        vec![String::new()]
    };
    for dir in cached_path {
        for ext in &exts {
            let candidate = dir.join(format!("{}{}", cmd, ext));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Check if a shell command contains destructive patterns that require user approval.
fn check_destructive_command(command: &str) -> Option<String> {
    let cmd = command.to_lowercase();

    let patterns: &[(&str, &str)] = &[
        ("rm -rf", "Recursive force delete"),
        ("rm -r ", "Recursive delete"),
        ("rm -fr", "Recursive force delete"),
        ("rmdir", "Directory removal"),
        (" drop ", "SQL DROP statement"),
        ("drop table", "SQL DROP TABLE"),
        ("drop database", "SQL DROP DATABASE"),
        ("format ", "Disk format"),
        ("mkfs", "Filesystem creation"),
        ("dd if=", "Raw disk write"),
        ("> /dev/", "Device write"),
        ("chmod 777", "World-writable permission"),
        ("chmod -r ", "Recursive permission change"),
        ("kill -9", "Force kill process"),
        ("killall ", "Kill all matching processes"),
        ("git push --force", "Force push"),
        ("git push -f", "Force push"),
        ("git reset --hard", "Hard reset (destroys uncommitted changes)"),
        ("git clean -f", "Force clean untracked files"),
    ];

    for (pattern, reason) in patterns {
        if cmd.contains(pattern) {
            // Don't flag pkill/pgrep — standard process management
            if pattern.contains("kill") && (cmd.contains("pkill") || cmd.contains("pgrep")) {
                continue;
            }
            // Don't flag `kill -9 <PID>` or `kill <PID>` targeting a specific process.
            // Also allow piped kill patterns like `lsof -ti:PORT | xargs kill -9`
            // which are standard dev server restart operations.
            if pattern.contains("kill") {
                let is_targeted_kill = cmd.contains("| xargs kill")
                    || cmd.contains("| kill")
                    || {
                        // `kill -9 12345` — numeric PID follows
                        let after_kill = if let Some(pos) = cmd.find("kill -9") {
                            cmd[pos + 7..].trim_start()
                        } else if let Some(pos) = cmd.find("kill ") {
                            cmd[pos + 5..].trim_start()
                        } else { "" };
                        after_kill.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false)
                    };
                if is_targeted_kill {
                    continue;
                }
            }
            return Some(format!("Destructive command detected: {}. Command: {}", reason, command));
        }
    }

    // Detect `rm` on files in the working directory (prevents rm+write_file bypass).
    // Tech-stack agnostic: any `rm` that isn't cleaning temp/build artifacts needs approval.
    if cmd.starts_with("rm ") && !cmd.contains("-r") {
        let ignore_dirs = ["node_modules", "dist", "build", ".cache", "target", "__pycache__", ".tmp"];
        let is_artifact = ignore_dirs.iter().any(|d| cmd.contains(d));
        if !is_artifact {
            return Some(format!(
                "Deleting file: {}. Use edit_file to modify files instead of deleting and recreating.",
                command
            ));
        }
    }

    None
}


/// Detect if a bash command is (or starts with) a `cd` and extract the target
/// directory.  Handles: `cd /path`, `cd ~/path`, `cd dir && ...`, `cd dir; ...`.
/// Returns None for non-cd commands or bare `cd` (go home).
fn detect_cd_target(cmd: &str) -> Option<String> {
    let trimmed = cmd.trim();
    if !trimmed.starts_with("cd ") && trimmed != "cd" {
        return None;
    }
    if trimmed == "cd" {
        // bare `cd` goes to $HOME
        return dirs::home_dir().map(|h| h.to_string_lossy().to_string());
    }
    // Extract the path after `cd `, stopping at `&&`, `;`, `||`, `|`, or end.
    let after_cd = trimmed[3..].trim_start();
    let end = after_cd.find(|c: char| c == '&' || c == ';' || c == '|')
        .unwrap_or(after_cd.len());
    let path = after_cd[..end].trim().trim_matches('"').trim_matches('\'');
    if path.is_empty() {
        return dirs::home_dir().map(|h| h.to_string_lossy().to_string());
    }
    Some(path.to_string())
}

/// Strip model-added `| tail -N` / `| head -N` from the end of bash commands.
/// The framework's truncation system manages output length — model shouldn't self-truncate.
/// Preserves `tail -f` (streaming), `| grep` (filtering), `| sort` (semantics).
fn strip_output_pipes(cmd: &str) -> String {
    let trimmed = cmd.trim_end();
    // Find last pipe
    if let Some(pipe_pos) = trimmed.rfind('|') {
        let after_pipe = trimmed[pipe_pos + 1..].trim();
        // Check if it's `tail -N`, `tail -n N`, `head -N`, `head -n N`
        let is_tail_head = (after_pipe.starts_with("tail ") || after_pipe.starts_with("head "))
            && !after_pipe.contains("-f")  // preserve tail -f (streaming)
            && after_pipe.chars().any(|c| c.is_ascii_digit()); // must have a number
        if is_tail_head {
            return trimmed[..pipe_pos].trim_end().to_string();
        }
    }
    cmd.to_string()
}

fn format_output(stdout: &str, stderr: &str) -> String {
    let stdout = sanitize_terminal_output(stdout);
    let stderr = sanitize_terminal_output(stderr);
    let stdout = stdout.trim();
    let stderr = stderr.trim();
    if stderr.is_empty() {
        stdout.to_string()
    } else if stdout.is_empty() {
        format!("STDERR:\n{}", stderr)
    } else {
        format!("{}\nSTDERR:\n{}", stdout, stderr)
    }
}

/// Strip ANSI escape sequences and resolve `\r` progress-line rewrites so bash
/// output is safe to splice into ratatui cells. Without this, git hooks / cargo /
/// docker / progress bars emit CSI sequences and `\r` cursor-returns; ratatui
/// stores them verbatim in buffer cells, and when crossterm flushes, the host
/// terminal executes them — shifting the cursor mid-frame, stranding `[PASSED]`
/// fragments at the right edge of the screen, and leaking content outside the
/// tool block that captured it.
fn sanitize_terminal_output(s: &str) -> String {
    if s.is_empty() {
        return String::new();
    }
    // Strip ANSI escape sequences: CSI (`ESC [ … final`), OSC (`ESC ] … BEL|ST`),
    // and solo two-byte escapes (`ESC X`). Done in a single pass over bytes so
    // we don't need the `regex` crate here.
    let bytes = s.as_bytes();
    let mut stripped: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == 0x1b && i + 1 < bytes.len() {
            let next = bytes[i + 1];
            match next {
                b'[' => {
                    // CSI: ESC [ (params: 0x30-0x3f) (intermediates: 0x20-0x2f) (final: 0x40-0x7e)
                    let mut j = i + 2;
                    while j < bytes.len() && (0x30..=0x3f).contains(&bytes[j]) { j += 1; }
                    while j < bytes.len() && (0x20..=0x2f).contains(&bytes[j]) { j += 1; }
                    if j < bytes.len() { j += 1; } // consume final byte
                    i = j;
                    continue;
                }
                b']' => {
                    // OSC: ESC ] ... (BEL | ESC \)
                    let mut j = i + 2;
                    while j < bytes.len() {
                        if bytes[j] == 0x07 { j += 1; break; }
                        if bytes[j] == 0x1b && j + 1 < bytes.len() && bytes[j + 1] == b'\\' {
                            j += 2; break;
                        }
                        j += 1;
                    }
                    i = j;
                    continue;
                }
                _ => {
                    // Two-byte escape (e.g. ESC =, ESC >, ESC M, …) — drop both.
                    i += 2;
                    continue;
                }
            }
        }
        stripped.push(b);
        i += 1;
    }
    // Lossy decode: the strip phase removes whole escape sequences, but a
    // pathological ESC followed by a UTF-8 continuation byte could still
    // produce invalid UTF-8 — lossy keeps us safe without another allocation
    // in the common case.
    let cleaned = String::from_utf8_lossy(&stripped).into_owned();

    // Resolve `\r` progress rewrites. For each logical line, when `\r` appears
    // mid-line the terminal would repaint from column 0, so only the suffix
    // after the final `\r` is actually visible to the user. We keep just that.
    let mut out = String::with_capacity(cleaned.len());
    for (idx, line) in cleaned.split('\n').enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let line = line.trim_end_matches('\r');
        if let Some(pos) = line.rfind('\r') {
            out.push_str(&line[pos + 1..]);
        } else {
            out.push_str(line);
        }
    }

    // Drop any remaining C0 control characters except tab — they render as
    // glyph garbage or misbehave in ratatui cells.
    out.chars()
        .filter(|c| *c == '\n' || *c == '\t' || !c.is_control())
        .collect()
}

#[cfg(test)]
mod sanitize_tests {
    use super::sanitize_terminal_output;

    #[test]
    fn strips_csi_color_sequences() {
        let input = "\x1b[32m[PASSED]\x1b[0m done";
        assert_eq!(sanitize_terminal_output(input), "[PASSED] done");
    }

    #[test]
    fn collapses_progress_rewrites() {
        let input = "Downloading 10%\rDownloading 50%\rDownloading 100%";
        assert_eq!(sanitize_terminal_output(input), "Downloading 100%");
    }

    #[test]
    fn preserves_multiline_progress() {
        let input = "step1: ok\nDownloading 10%\rDownloading 100%\nstep3: ok";
        assert_eq!(
            sanitize_terminal_output(input),
            "step1: ok\nDownloading 100%\nstep3: ok"
        );
    }

    #[test]
    fn strips_cursor_movement() {
        let input = "remote: Checking\x1b[K\r\x1b[A[PASSED]";
        let out = sanitize_terminal_output(input);
        assert!(!out.contains('\x1b'));
        assert!(!out.contains('\r'));
    }

    #[test]
    fn normalizes_crlf() {
        let input = "a\r\nb\r\nc";
        assert_eq!(sanitize_terminal_output(input), "a\nb\nc");
    }

    #[test]
    fn keeps_utf8() {
        let input = "中文 \x1b[1m粗体\x1b[0m 结束";
        assert_eq!(sanitize_terminal_output(input), "中文 粗体 结束");
    }

    #[test]
    fn drops_bel_and_other_c0() {
        let input = "hello\x07world\x08";
        assert_eq!(sanitize_terminal_output(input), "helloworld");
    }
}

#[cfg(test)]
mod preflight_tests {
    use super::{
        RemediationCategory, RemediationError, build_spawn_remediation, classify_runtime_failure,
        first_command_token, normalize_rust_tool_name, rust_command_preflight,
    };
    use std::path::Path;
    use std::sync::{Mutex, OnceLock};

    fn env_lock() -> &'static Mutex<()> {
        static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| Mutex::new(()))
    }

    fn set_env_opt(key: &str, val: Option<&str>) {
        if let Some(v) = val {
            std::env::set_var(key, v);
        } else {
            std::env::remove_var(key);
        }
    }

    #[test]
    fn first_token_parses_quoted_executable() {
        let (start, end, token) = first_command_token("\"cargo\" check").expect("token");
        assert_eq!(start, 1);
        assert_eq!(end, 6);
        assert_eq!(token, "cargo");
    }

    #[test]
    fn first_token_parses_quoted_executable_with_escaped_quotes() {
        let (start, end, token) = first_command_token("\"C:\\Program Files\\cargo\\bin\\cargo\" check").expect("token");
        assert_eq!(token, "C:\\Program Files\\cargo\\bin\\cargo");
    }

    #[test]
    fn first_token_parses_single_quoted_executable_with_escaped_quotes() {
        let (start, end, token) = first_command_token("'/path/with\\'quotes/file' cargo").expect("token");
        assert_eq!(token, "/path/with\\'quotes/file");
    }

    #[test]
    fn rust_tool_name_normalizes_exe_suffix() {
        assert_eq!(normalize_rust_tool_name("cargo.exe"), Some("cargo"));
        assert_eq!(normalize_rust_tool_name("rustc"), Some("rustc"));
        assert_eq!(normalize_rust_tool_name("python"), None);
    }

    #[test]
    fn classify_runtime_failure_matches_windows_not_recognized() {
        let out = "'cargo' is not recognized as an internal or external command";
        let remediation = classify_runtime_failure("cargo check", out, Path::new("."))
            .expect("expected remediation");
        assert!(matches!(
            remediation.category,
            RemediationCategory::SessionPathMissing | RemediationCategory::ToolchainNotInstalled
        ));
    }

    #[test]
    fn rust_preflight_recovers_session_path_and_absolute_fallback() {
        let _guard = env_lock().lock().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let bin_dir = tmp.path().join(".cargo").join("bin");
        std::fs::create_dir_all(&bin_dir).unwrap();
        let exe_name = if cfg!(windows) { "cargo.exe" } else { "cargo" };
        let exe_path = bin_dir.join(exe_name);
        std::fs::write(&exe_path, b"").unwrap();

        let old_home = std::env::var("HOME").ok();
        let old_userprofile = std::env::var("USERPROFILE").ok();
        let old_path = std::env::var("PATH").ok();

        set_env_opt("HOME", Some(&tmp.path().to_string_lossy()));
        set_env_opt("USERPROFILE", Some(&tmp.path().to_string_lossy()));
        set_env_opt("PATH", Some(""));

        let preflight = rust_command_preflight("cargo --version");
        assert!(preflight.rewritten_command.is_some());
        assert!(preflight.recovered_path.is_some());
        assert!(preflight.remediation.is_none());

        set_env_opt("HOME", old_home.as_deref());
        set_env_opt("USERPROFILE", old_userprofile.as_deref());
        set_env_opt("PATH", old_path.as_deref());
    }

    #[test]
    fn rust_preflight_reports_toolchain_not_installed_when_missing_everywhere() {
        let _guard = env_lock().lock().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let old_home = std::env::var("HOME").ok();
        let old_userprofile = std::env::var("USERPROFILE").ok();
        let old_path = std::env::var("PATH").ok();

        set_env_opt("HOME", Some(&tmp.path().to_string_lossy()));
        set_env_opt("USERPROFILE", Some(&tmp.path().to_string_lossy()));
        set_env_opt("PATH", Some(""));

        let preflight = rust_command_preflight("cargo check");
        if let Some(remediation) = preflight.remediation {
            assert_eq!(remediation.category, RemediationCategory::ToolchainNotInstalled);
        } else {
            // Some platforms (notably Windows) may resolve home via system APIs
            // instead of HOME/USERPROFILE env overrides. In that case we still
            // require deterministic fallback behavior.
            assert!(preflight.rewritten_command.is_some());
            assert!(preflight.recovered_path.is_some());
        }

        set_env_opt("HOME", old_home.as_deref());
        set_env_opt("USERPROFILE", old_userprofile.as_deref());
        set_env_opt("PATH", old_path.as_deref());
    }

    #[test]
    fn rust_preflight_marks_invalid_executable_paths_as_unrecoverable() {
        let preflight = rust_command_preflight("C:\\\\missing\\\\cargo.exe check");
        let remediation = preflight.remediation.expect("expected remediation");
        assert_eq!(remediation.category, RemediationCategory::InvalidExecutable);
        assert!(remediation.summary.contains("does not exist"));
    }

    #[test]
    fn rust_preflight_prefers_path_resolution_when_tool_is_on_path() {
        let _guard = env_lock().lock().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let bin_dir = tmp.path().join("bin");
        std::fs::create_dir_all(&bin_dir).unwrap();
        let exe_name = if cfg!(windows) { "cargo.exe" } else { "cargo" };
        std::fs::write(bin_dir.join(exe_name), b"").unwrap();

        let old_path = std::env::var("PATH").ok();
        set_env_opt("PATH", Some(&bin_dir.to_string_lossy()));

        let preflight = rust_command_preflight("cargo check");
        assert!(preflight.remediation.is_none());
        assert!(preflight.rewritten_command.is_none());
        assert!(
            preflight
                .notes
                .iter()
                .any(|note| note.contains("resolved via PATH"))
        );

        set_env_opt("PATH", old_path.as_deref());
    }

    #[test]
    fn spawn_remediation_renders_machine_readable_unrecoverable_output() {
        let remediation = build_spawn_remediation(
            "cargo test",
            Path::new("C:\\\\repo"),
            "CreateProcess failed",
            Some(RemediationCategory::MissingBinary),
        );
        let rendered = remediation.render();
        assert!(rendered.contains("[remediation]"));
        assert!(rendered.contains("category: MISSING_BINARY"));
        assert!(rendered.contains("summary: Failed to launch shell command: CreateProcess failed"));
        assert!(rendered.contains("actions:"));
        assert!(rendered.contains("diagnostics:"));
        assert!(rendered.contains("cwd=C:\\\\repo"));
        assert!(rendered.contains("command=cargo test"));
    }

    #[test]
    fn remediation_render_includes_ordered_actions_and_diagnostics() {
        let remediation = RemediationError {
            category: RemediationCategory::UnknownError,
            summary: "summary".to_string(),
            actions: vec!["first".to_string(), "second".to_string()],
            diagnostics: vec!["diag-a".to_string(), "diag-b".to_string()],
        };
        let rendered = remediation.render();
        assert!(rendered.contains("  1. first"));
        assert!(rendered.contains("  2. second"));
        assert!(rendered.contains("  - diag-a"));
        assert!(rendered.contains("  - diag-b"));
    }

    #[test]
    fn remediation_render_handles_multiline_content() {
        let remediation = RemediationError {
            category: RemediationCategory::UnknownError,
            summary: "First line of summary\nSecond line with more details\nThird line".to_string(),
            actions: vec![
                "First action\nwith multiple\nlines of instruction".to_string(),
                "Second action single line".to_string(),
            ],
            diagnostics: vec![
                "First diagnostic\nwith an extra line\nand another one".to_string(),
                "Single line diagnostic".to_string(),
            ],
        };
        let rendered = remediation.render();

        assert!(rendered.contains("summary: First line of summary"));
        assert!(rendered.contains("         Second line with more details"));
        assert!(rendered.contains("         Third line"));

        assert!(rendered.contains("  1. First action"));
        assert!(rendered.contains("      with multiple"));
        assert!(rendered.contains("      lines of instruction"));
        assert!(rendered.contains("  2. Second action single line"));

        assert!(rendered.contains("  - First diagnostic"));
        assert!(rendered.contains("    with an extra line"));
        assert!(rendered.contains("    and another one"));
        assert!(rendered.contains("  - Single line diagnostic"));
    }
}
