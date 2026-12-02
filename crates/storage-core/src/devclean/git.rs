//! S06 Safe Git inspection module (§5, ADR-008).
//!
//! Enforces:
//! - GIT_OPTIONAL_LOCKS=0 to prevent modifying .git/index.
//! - Strict timeout of 20 seconds.
//! - Maximum 2 concurrent Git processes.
//! - Only read-only commands: `status --porcelain`, `ls-files <dir>`.

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use super::DevGitState;

pub const GIT_TIMEOUT_SECS: u64 = 20;

// Maximum 2 concurrent Git processes across the application
static CONCURRENT_GIT_COUNT: AtomicUsize = AtomicUsize::new(0);

struct GitSlotGuard;

impl Drop for GitSlotGuard {
    fn drop(&mut self) {
        CONCURRENT_GIT_COUNT.fetch_sub(1, Ordering::SeqCst);
    }
}

fn acquire_git_slot() -> GitSlotGuard {
    loop {
        let current = CONCURRENT_GIT_COUNT.load(Ordering::Relaxed);
        if current < 2
            && CONCURRENT_GIT_COUNT
                .compare_exchange_weak(current, current + 1, Ordering::SeqCst, Ordering::Relaxed)
                .is_ok()
        {
            return GitSlotGuard;
        }
        thread::sleep(Duration::from_millis(10));
    }
}

/// Runs a safe git command in `cwd` with GIT_OPTIONAL_LOCKS=0 and strict timeout.
fn run_git_command(cwd: &Path, args: &[&str], timeout: Duration) -> Result<String, DevGitState> {
    if !cwd.join(".git").exists() {
        return Err(DevGitState::NoGit);
    }

    let _slot = acquire_git_slot();

    let mut cmd = Command::new("git");
    cmd.args(args)
        .current_dir(cwd)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(_) => return Err(DevGitState::NoGit),
    };

    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return Err(DevGitState::NoGit);
                }
                use std::io::Read;
                let mut stdout_buf = Vec::new();
                if let Some(mut out) = child.stdout.take() {
                    let _ = out.read_to_end(&mut stdout_buf);
                }
                return Ok(String::from_utf8_lossy(&stdout_buf).to_string());
            }
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(DevGitState::Timeout);
                }
                thread::sleep(Duration::from_millis(50));
            }
            Err(_) => {
                let _ = child.kill();
                return Err(DevGitState::NoGit);
            }
        }
    }
}

/// Inspects Git repository state in `project_root`.
/// Must run with GIT_OPTIONAL_LOCKS=0, timeout 20s.
/// Commands allowed: `status --porcelain`.
pub fn check_git_status(project_root: &Path) -> DevGitState {
    match run_git_command(
        project_root,
        &["status", "--porcelain"],
        Duration::from_secs(GIT_TIMEOUT_SECS),
    ) {
        Ok(output) => {
            if output.trim().is_empty() {
                DevGitState::Clean
            } else {
                DevGitState::Dirty
            }
        }
        Err(state) => state,
    }
}

/// Checks if any file within `target_dir` is tracked by Git via `git ls-files`.
/// Fail-closed (G01): if `.git` exists and git command fails/times out, returns `true` to block deletion.
pub fn has_tracked_files(project_root: &Path, target_dir: &str) -> bool {
    if !project_root.join(".git").exists() {
        return false;
    }
    let clean_target = target_dir.replace('\\', "/");
    match run_git_command(
        project_root,
        &["ls-files", "--", &clean_target],
        Duration::from_secs(GIT_TIMEOUT_SECS),
    ) {
        Ok(output) => !output.trim().is_empty(),
        Err(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_git_slot_limit() {
        let _g1 = acquire_git_slot();
        let _g2 = acquire_git_slot();
        assert_eq!(CONCURRENT_GIT_COUNT.load(Ordering::SeqCst), 2);
        drop(_g1);
        assert_eq!(CONCURRENT_GIT_COUNT.load(Ordering::SeqCst), 1);
        drop(_g2);
        assert_eq!(CONCURRENT_GIT_COUNT.load(Ordering::SeqCst), 0);
    }
}
