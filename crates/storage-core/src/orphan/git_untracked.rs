//! Detector E: Git untracked files detector.
//!
//! Executes read-only `git status --porcelain` in the project root to find files that have never
//! been committed to version control. Supports native Windows git and WSL2 Linux git.

use std::path::Path;
use std::process::{Command, Stdio};

use super::platform::{wsl_unc_to_linux_path, ScanPlatform};
use super::{OrphanConfidence, OrphanDetector, OrphanFile};

/// Runs `git status --porcelain` either natively or via WSL.
fn run_git_status_porcelain(
    project_root: &Path,
    platform: &ScanPlatform,
) -> Result<String, String> {
    match platform {
        ScanPlatform::Windows | ScanPlatform::UbuntuNative => {
            if !project_root.join(".git").exists() {
                return Err("No .git repository found".to_string());
            }

            let mut cmd = Command::new("git");
            cmd.args(["status", "--porcelain", "-uall"])
                .current_dir(project_root)
                .env("GIT_OPTIONAL_LOCKS", "0")
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                const CREATE_NO_WINDOW: u32 = 0x08000000;
                cmd.creation_flags(CREATE_NO_WINDOW);
            }

            let output = cmd
                .output()
                .map_err(|e| format!("Failed to run git: {}", e))?;

            if !output.status.success() {
                return Err("Git status exited with error".to_string());
            }

            String::from_utf8(output.stdout).map_err(|e| format!("Invalid utf-8 from git: {}", e))
        }

        ScanPlatform::Wsl2 { distro } => {
            let root_str = project_root.to_string_lossy();
            let linux_path = wsl_unc_to_linux_path(&root_str, distro)
                .ok_or_else(|| "Failed to convert WSL UNC path to Linux path".to_string())?;

            let mut cmd = Command::new("wsl.exe");
            cmd.args([
                "-d",
                distro,
                "--exec",
                "git",
                "-C",
                &linux_path,
                "status",
                "--porcelain",
                "-uall",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                const CREATE_NO_WINDOW: u32 = 0x08000000;
                cmd.creation_flags(CREATE_NO_WINDOW);
            }

            let output = cmd
                .output()
                .map_err(|e| format!("Failed to run wsl git: {}", e))?;

            if !output.status.success() {
                return Err("WSL git status exited with error".to_string());
            }

            String::from_utf8(output.stdout)
                .map_err(|e| format!("Invalid utf-8 from wsl git: {}", e))
        }
    }
}

/// Parses output of `git status --porcelain` and returns list of untracked files (`??`).
#[must_use]
pub fn parse_untracked_files(porcelain_output: &str) -> Vec<String> {
    let mut files = Vec::new();

    for line in porcelain_output.lines() {
        let trimmed = line.trim();
        if let Some(path_part) = trimmed.strip_prefix("?? ") {
            let path_part = path_part.trim();
            // Handle git quoted strings: `"path/with spaces"`
            let clean_path =
                if path_part.starts_with('"') && path_part.ends_with('"') && path_part.len() >= 2 {
                    &path_part[1..path_part.len() - 1]
                } else {
                    path_part
                };
            if !clean_path.is_empty() {
                files.push(clean_path.to_string());
            }
        }
    }

    files
}

/// Inspects project repository for untracked orphan files.
#[must_use]
pub fn scan_git_untracked(project_root: &Path, platform: &ScanPlatform) -> Vec<OrphanFile> {
    let output = match run_git_status_porcelain(project_root, platform) {
        Ok(o) => o,
        Err(_) => return Vec::new(),
    };

    let untracked_rel_paths = parse_untracked_files(&output);
    let mut orphans = Vec::new();

    for rel in untracked_rel_paths {
        let full_path = project_root.join(&rel);
        if full_path.is_file() {
            let meta = full_path.metadata().ok();
            let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let modified = meta
                .as_ref()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);

            let display_path =
                super::platform::normalize_display_path(&full_path.to_string_lossy());

            orphans.push(OrphanFile {
                path: full_path.to_string_lossy().to_string(),
                display_path,
                size,
                modified_at: modified,
                detector: OrphanDetector::GitUntracked,
                confidence: OrphanConfidence::Medium,
                reason: "Tệp chưa từng được theo dõi hoặc commit trong kho Git (untracked)"
                    .to_string(),
                related_file: None,
                git_tracked: false,
                platform: platform.clone(),
            });
        }
    }

    orphans
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_untracked() {
        let sample =
            " M src/App.tsx\n?? src/ButtonV2.tsx\n?? \"src/old test.ts\"\n D package.json\n";
        let untracked = parse_untracked_files(sample);
        assert_eq!(
            untracked,
            vec![
                "src/ButtonV2.tsx".to_string(),
                "src/old test.ts".to_string()
            ]
        );
    }
}
