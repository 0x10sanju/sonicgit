//! Tests for passing commands on to the system `git`.

use std::process::Command;

/// An unknown option gets Git's own error message and exit code.
#[test]
fn fallback_passes_unknown_flag_to_git() {
    let output = Command::new(env!("CARGO_BIN_EXE_sonicgit"))
        // Keep Git's messages in English.
        .env("LC_ALL", "C")
        .args(["status", "--nonsense"])
        .output()
        .expect("failed to spawn sonicgit");

    assert_eq!(output.status.code(), Some(129));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("unknown option `nonsense'"),
        "expected git error output, got: {stderr}"
    );
}

/// A missing `git` is reported clearly, with exit code 127.
#[test]
fn fallback_reports_missing_git_on_path() {
    let output = Command::new(env!("CARGO_BIN_EXE_sonicgit"))
        .env("PATH", "")
        // An unknown command always needs `git`.
        .arg("no-such-command")
        .output()
        .expect("failed to spawn sonicgit");

    assert_eq!(output.status.code(), Some(127));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("fatal: git not found on PATH"),
        "expected missing-git error message, got: {stderr}"
    );
}
