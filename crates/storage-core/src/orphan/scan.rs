//! S16 Orphan Scan Orchestrator.
//!
//! Traverses target directories, executes Detectors A, B, C, D, and E,
//! and aggregates orphan candidates across Windows, WSL2, and Linux.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::error::OrphanError;
use crate::scan::CancelToken;

use super::ai_artifacts::inspect_ai_artifact;
use super::datestamp::inspect_file_for_datestamp;
use super::git_untracked::scan_git_untracked;
use super::import_graph::analyze_import_graph;
use super::pattern::inspect_file_for_pattern;
use super::platform::{detect_platform, ScanPlatform};
use super::{OrphanFile, OrphanScanOpts};

/// Directory names skipped during recursive walk to avoid noise and massive vendor trees.
const SKIP_DIR_NAMES: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    "build",
    ".cache",
    ".next",
    ".nuxt",
    ".venv",
    "venv",
    "__pycache__",
    ".svn",
    ".hg",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrphanProgress {
    pub files_scanned: u64,
    pub orphans_found: u64,
    pub current_dir: String,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrphanScanSummary {
    pub root_path: String,
    pub platform: ScanPlatform,
    pub files_scanned: u64,
    pub total_orphans: usize,
    pub total_bytes: u64,
    pub items: Vec<OrphanFile>,
    pub elapsed_ms: u64,
}

/// Recursively scans directory for orphan files using enabled detectors.
pub fn scan_orphan_files(
    opts: OrphanScanOpts,
    cancel: &CancelToken,
    on_progress: Option<&dyn Fn(OrphanProgress)>,
) -> Result<OrphanScanSummary, OrphanError> {
    let t0 = Instant::now();
    let root_path = PathBuf::from(&opts.root_path);

    if !root_path.exists() {
        return Err(OrphanError::InvalidPath {
            detail: format!("Thư mục quét không tồn tại: {}", root_path.display()),
        });
    }

    let platform = opts
        .platform
        .clone()
        .unwrap_or_else(|| detect_platform(&opts.root_path));

    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let mut all_orphans: HashMap<String, OrphanFile> = HashMap::new();
    let mut all_code_files: Vec<PathBuf> = Vec::new();
    let mut files_scanned = 0u64;

    let mut dirs_to_visit = vec![root_path.clone()];
    let mut last_progress = Instant::now();

    while let Some(current_dir) = dirs_to_visit.pop() {
        if cancel.is_cancelled() {
            return Err(OrphanError::Cancelled);
        }

        let dir_entries = match fs::read_dir(&current_dir) {
            Ok(e) => e,
            Err(_) => continue,
        };

        // Gather siblings in this directory
        let mut subdirs = Vec::new();
        let mut file_entries = Vec::new();
        let mut sibling_names = Vec::new();

        for entry in dir_entries.flatten() {
            let path = entry.path();
            let file_name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();

            if let Ok(meta) = entry.metadata() {
                if meta.is_dir() {
                    let lower = file_name.to_lowercase();
                    // Check AI artifact directory
                    if let Some(artifact) = inspect_ai_artifact(&path, 0, 0, &platform) {
                        all_orphans.insert(path.to_string_lossy().to_string(), artifact);
                    }

                    if !SKIP_DIR_NAMES.contains(&lower.as_str()) {
                        subdirs.push(path);
                    }
                } else if meta.is_file() {
                    let size = meta.len();
                    let mtime = meta
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_secs())
                        .unwrap_or(0);

                    file_entries.push((path, size, mtime));
                    sibling_names.push(file_name);
                }
            }
        }

        // Add subdirectories to visit
        dirs_to_visit.extend(subdirs);

        // Process files in this directory with Detectors A, B, C
        for (path, size, mtime) in file_entries {
            files_scanned += 1;

            // Age check
            if now_secs.saturating_sub(mtime) < opts.min_age_secs {
                continue;
            }

            let path_str = path.to_string_lossy().to_string();

            // Track code files for import graph
            if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                let lower_ext = ext.to_lowercase();
                if ["ts", "tsx", "js", "jsx"].contains(&lower_ext.as_str()) {
                    all_code_files.push(path.clone());
                }
            }

            // Detector C: AI Tool Artifact
            if let Some(orphan) = inspect_ai_artifact(&path, size, mtime, &platform) {
                all_orphans.insert(path_str.clone(), orphan);
                continue;
            }

            // Detector A: Pattern
            if let Some(orphan) =
                inspect_file_for_pattern(&path, size, mtime, &platform, &sibling_names)
            {
                all_orphans.insert(path_str.clone(), orphan);
                continue;
            }

            // Detector B: Date/Version stamp
            if let Some(orphan) =
                inspect_file_for_datestamp(&path, size, mtime, &platform, &sibling_names)
            {
                all_orphans.insert(path_str, orphan);
            }
        }

        // Emit periodic progress
        if last_progress.elapsed().as_millis() >= 250 {
            last_progress = Instant::now();
            if let Some(cb) = on_progress {
                cb(OrphanProgress {
                    files_scanned,
                    orphans_found: all_orphans.len() as u64,
                    current_dir: current_dir.to_string_lossy().to_string(),
                    elapsed_ms: t0.elapsed().as_millis() as u64,
                });
            }
        }
    }

    // Detector D: Import Graph (optional)
    if opts.run_import_graph && !all_code_files.is_empty() {
        if cancel.is_cancelled() {
            return Err(OrphanError::Cancelled);
        }
        let graph_orphans = analyze_import_graph(&root_path, &all_code_files, &platform);
        for orphan in graph_orphans {
            all_orphans.entry(orphan.path.clone()).or_insert(orphan);
        }
    }

    // Detector E: Git Untracked (optional)
    if opts.include_git_untracked {
        if cancel.is_cancelled() {
            return Err(OrphanError::Cancelled);
        }
        let untracked = scan_git_untracked(&root_path, &platform);
        for orphan in untracked {
            all_orphans.entry(orphan.path.clone()).or_insert(orphan);
        }
    }

    let mut items: Vec<OrphanFile> = all_orphans.into_values().collect();
    // Sort by confidence DESC, size DESC
    items.sort_by(|a, b| {
        b.confidence
            .cmp(&a.confidence)
            .then_with(|| b.size.cmp(&a.size))
    });

    let total_bytes = items.iter().map(|i| i.size).sum();
    let total_orphans = items.len();

    let summary = OrphanScanSummary {
        root_path: opts.root_path,
        platform,
        files_scanned,
        total_orphans,
        total_bytes,
        items,
        elapsed_ms: t0.elapsed().as_millis() as u64,
    };

    Ok(summary)
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)]
mod tests {
    use super::*;

    #[test]
    fn test_scan_orphan_files_on_fixture() {
        let temp = std::env::temp_dir().join(format!(
            "orphan_scan_test_{}",
            SystemTime::now().elapsed().unwrap().as_nanos()
        ));
        let _ = fs::create_dir_all(&temp);

        // Create sample files
        let _ = fs::write(
            temp.join("Button.tsx"),
            b"export const Button = () => null;",
        );
        let _ = fs::write(
            temp.join("ButtonV2.tsx"),
            b"export const ButtonV2 = () => null;",
        );
        let _ = fs::write(temp.join("auth.backup.ts"), b"// backup");
        let _ = fs::write(temp.join(".cursorrules"), b"rules");

        let opts = OrphanScanOpts {
            root_path: temp.to_string_lossy().to_string(),
            platform: Some(ScanPlatform::Windows),
            run_import_graph: false,
            include_git_untracked: false,
            min_age_secs: 0,
        };

        let cancel = CancelToken::new();
        let summary = scan_orphan_files(opts, &cancel, None).unwrap();

        assert!(summary.total_orphans >= 3);
        let reasons: Vec<_> = summary.items.iter().map(|i| &i.reason).collect();
        assert!(reasons.iter().any(|r| r.contains(".backup")));
        assert!(reasons
            .iter()
            .any(|r| r.contains("CamelCase") || r.contains("V2")));
        assert!(reasons.iter().any(|r| r.contains("Cursor")));

        let _ = fs::remove_dir_all(&temp);
    }
}
