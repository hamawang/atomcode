//! macOS sandbox integration tests.
//!
//! These tests directly exercise MacosSandbox::wrap by spawning sandbox-exec
//! children with various profiles. They run only on macOS (cfg gate).

#![cfg(target_os = "macos")]

use atomcode_core::sandbox::{build, is_sandbox_denial, Profile, SandboxMode};

#[tokio::test]
async fn read_only_blocks_cwd_write() {
    let tmp = tempfile::tempdir().unwrap();
    let cwd = tmp.path();
    let profile = Profile::from_mode(SandboxMode::ReadOnly, cwd);
    let sandbox = build(SandboxMode::ReadOnly);

    let mut cmd = tokio::process::Command::new("/bin/bash");
    cmd.arg("-c")
        .arg(format!("echo hello > {}/leak.txt", cwd.display()));
    let mut cmd = sandbox.wrap(cmd, &profile).expect("wrap");
    let output = cmd.output().await.expect("spawn");

    assert!(
        !output.status.success(),
        "write to cwd should be blocked in ReadOnly"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        is_sandbox_denial(&stderr, output.status.code()),
        "should be detected as sandbox denial, stderr: {}",
        stderr
    );
}

#[tokio::test]
async fn workspace_write_allows_cwd_write() {
    let tmp = tempfile::tempdir().unwrap();
    let cwd = tmp.path();
    let profile = Profile::from_mode(SandboxMode::WorkspaceWrite, cwd);
    let sandbox = build(SandboxMode::WorkspaceWrite);

    let target = cwd.join("ok.txt");
    let mut cmd = tokio::process::Command::new("/bin/bash");
    cmd.arg("-c")
        .arg(format!("echo hello > {}", target.display()));
    let mut cmd = sandbox.wrap(cmd, &profile).expect("wrap");
    let output = cmd.output().await.expect("spawn");

    assert!(
        output.status.success(),
        "write to cwd should succeed in WorkspaceWrite, code={:?} stdout={} stderr={}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(target.exists(), "target file should be created");
}

#[tokio::test]
async fn workspace_write_blocks_home_root_write() {
    let tmp = tempfile::tempdir().unwrap();
    let cwd = tmp.path();
    let profile = Profile::from_mode(SandboxMode::WorkspaceWrite, cwd);
    let sandbox = build(SandboxMode::WorkspaceWrite);

    // Try to write directly under $HOME root (read-only in our profile;
    // only ~/.atomcode is writable).
    let target = dirs::home_dir()
        .unwrap()
        .join(".atomcode-sandbox-leak-XYZQ.txt");

    let mut cmd = tokio::process::Command::new("/bin/bash");
    cmd.arg("-c").arg(format!("echo X > {}", target.display()));
    let mut cmd = sandbox.wrap(cmd, &profile).expect("wrap");
    let output = cmd.output().await.expect("spawn");

    // Cleanup if it accidentally leaked (sandbox bug).
    let _ = std::fs::remove_file(&target);

    assert!(
        !output.status.success(),
        "write to $HOME root should be blocked in WorkspaceWrite"
    );
}

#[tokio::test]
async fn workspace_write_blocks_network() {
    let tmp = tempfile::tempdir().unwrap();
    let cwd = tmp.path();
    let profile = Profile::from_mode(SandboxMode::WorkspaceWrite, cwd);
    let sandbox = build(SandboxMode::WorkspaceWrite);

    let mut cmd = tokio::process::Command::new("/bin/bash");
    cmd.arg("-c")
        .arg("curl -s --max-time 2 https://example.com/ -o /dev/null");
    let mut cmd = sandbox.wrap(cmd, &profile).expect("wrap");
    let output = cmd.output().await.expect("spawn");

    assert!(
        !output.status.success(),
        "network access should be blocked in WorkspaceWrite"
    );
}

#[tokio::test]
async fn read_only_allows_system_paths() {
    let tmp = tempfile::tempdir().unwrap();
    let cwd = tmp.path();
    let profile = Profile::from_mode(SandboxMode::ReadOnly, cwd);
    let sandbox = build(SandboxMode::ReadOnly);

    let mut cmd = tokio::process::Command::new("/bin/bash");
    cmd.arg("-c").arg("ls /usr/bin > /dev/null && echo OK");
    let mut cmd = sandbox.wrap(cmd, &profile).expect("wrap");
    let output = cmd.output().await.expect("spawn");

    assert!(
        output.status.success(),
        "reading /usr/bin should succeed, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "OK");
}

#[tokio::test]
async fn shell_redirect_outside_cwd_blocked() {
    let tmp = tempfile::tempdir().unwrap();
    let cwd = tmp.path();
    let profile = Profile::from_mode(SandboxMode::WorkspaceWrite, cwd);
    let sandbox = build(SandboxMode::WorkspaceWrite);

    // Try to write to /private/etc — outside workspace, should be blocked
    // even when the redirect is via the bash builtin (not an exec).
    let mut cmd = tokio::process::Command::new("/bin/bash");
    cmd.arg("-c")
        .arg("echo X > /private/etc/sandbox-leak-XYZQ");
    let mut cmd = sandbox.wrap(cmd, &profile).expect("wrap");
    let output = cmd.output().await.expect("spawn");

    let _ = std::fs::remove_file("/private/etc/sandbox-leak-XYZQ");

    assert!(
        !output.status.success(),
        "shell redirect to /etc should be blocked"
    );
}

#[test]
fn is_sandbox_denial_recognizes_macos_patterns() {
    assert!(is_sandbox_denial(
        "Sandbox: deny file-write /etc/foo",
        Some(1)
    ));
    assert!(is_sandbox_denial("foo bar", Some(153)));
    assert!(!is_sandbox_denial(
        "permission denied: file not found",
        Some(1)
    ));
}
