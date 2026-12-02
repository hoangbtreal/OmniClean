//! S06 DevClean plan generator connecting to S04 action engine (§5, §7).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::action::manifest::BatchKind;
use crate::action::plan::{create_plan, Plan, PlanRequest, PreconditionItem};
use crate::error::DevError;

use super::git::has_tracked_files;
use super::guards::{find_protected_inside, is_reparse_point};
use super::scan::get_dev_runs;
use super::{DevGitState, DevSelection};

/// Generates an S04 action plan for the selected developer artifacts.
///
/// Preconditions verify that:
/// - The project root and target artifacts still exist.
/// - The marker file is intact (recording its size and mtime).
/// - The Git repository is not dirty and target contains no tracked files.
///
/// Dispatches to `action::plan::create_plan` with policy `vault` and kind `devclean`.
pub fn devclean_make_plan(run_id: i64, selection: &[DevSelection]) -> Result<Plan, DevError> {
    let runs = get_dev_runs().read().map_err(|e| {
        DevError::Internal(format!("Failed to acquire read lock on dev runs: {}", e))
    })?;

    let projects = runs.get(&run_id).ok_or(DevError::RunNotFound { run_id })?;

    if selection.is_empty() {
        return Err(DevError::CandidateInvalid {
            path: String::new(),
            detail: "Selection is empty".to_string(),
        });
    }

    let mut valid_paths: Vec<PathBuf> = Vec::new();
    let mut preconditions: Vec<PreconditionItem> = Vec::new();

    for sel in selection {
        let proj = match projects
            .iter()
            .find(|p| p.root.eq_ignore_ascii_case(&sel.project_root))
        {
            Some(p) => p,
            None => {
                tracing::warn!(
                    "DevClean: Bỏ qua dự án '{}' do không có trong kết quả quét",
                    sel.project_root
                );
                continue;
            }
        };

        let p_root = Path::new(&proj.root);
        if !p_root.exists() {
            tracing::warn!(
                "DevClean: Bỏ qua dự án '{}' do thư mục gốc không còn tồn tại trên đĩa",
                proj.root
            );
            continue;
        }

        // Verify marker file
        let marker_path = p_root.join(&proj.marker_file);
        let marker_meta = match fs::metadata(&marker_path) {
            Ok(m) => m,
            Err(_) => {
                tracing::warn!(
                    "DevClean: Bỏ qua dự án '{}' do tệp đánh dấu không thể truy cập",
                    proj.root
                );
                continue;
            }
        };

        let marker_mtime = marker_meta
            .modified()
            .unwrap_or(UNIX_EPOCH)
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let marker_size = marker_meta.len();

        // Verify each requested artifact (P0 Gates: G01, G02, G03, G05)
        let mut proj_has_valid_artifacts = false;
        let has_full_target = sel
            .rel_paths
            .iter()
            .any(|r| r.eq_ignore_ascii_case("target"));
        for rel in &sel.rel_paths {
            // Avoid double-planning nested Rust incremental cache when full `target` is also selected
            if has_full_target && rel.replace('\\', "/").to_lowercase().starts_with("target/") {
                continue;
            }
            // G05: Reject path traversal or empty/root-escaping rel_paths
            if rel.is_empty() || rel.contains("..") || Path::new(rel).is_absolute() {
                tracing::warn!("DevClean G05: Từ chối đường dẫn không hợp lệ '{}'", rel);
                continue;
            }

            let target_abs = p_root.join(rel);
            if !target_abs.exists() {
                tracing::warn!(
                    "DevClean: Bỏ qua artifact '{}' do không còn tồn tại trên đĩa",
                    target_abs.display()
                );
                continue;
            }

            // G02: Do not traverse or delete symlinks / NTFS junctions
            if is_reparse_point(&target_abs) {
                tracing::warn!(
                    "DevClean G02: Bỏ qua reparse point / junction '{}'",
                    target_abs.display()
                );
                continue;
            }

            // G01: Fail-closed Git tracked files check
            if proj.git_state != DevGitState::NoGit && has_tracked_files(p_root, rel) {
                tracing::warn!(
                    "DevClean G01: Bỏ qua artifact '{}' do chứa tệp Git-tracked hoặc chưa xác minh được Git",
                    target_abs.display()
                );
                continue;
            }

            // G03: Deep scan for protected files (.git, .env, keys, db, tfstate) inside target
            if let Some(protected_rel) = find_protected_inside(&target_abs, 4) {
                tracing::warn!(
                    "DevClean G03: Chặn xóa '{}' vì phát hiện tệp được bảo vệ bên trong: {}",
                    target_abs.display(),
                    protected_rel
                );
                continue;
            }

            valid_paths.push(target_abs);
            proj_has_valid_artifacts = true;
        }

        if proj_has_valid_artifacts {
            preconditions.push(PreconditionItem {
                path: marker_path,
                size_bytes: marker_size,
                modified_at: marker_mtime,
            });
        }
    }

    if valid_paths.is_empty() {
        return Err(DevError::CandidateInvalid {
            path: String::new(),
            detail: "Không còn thư mục rác nào tồn tại trên đĩa để dọn dẹp (các thư mục đã chọn có thể đã được xóa trước đó hoặc đang có thay đổi Git chưa commit)".to_string(),
        });
    }

    let plan_req = PlanRequest {
        kind: BatchKind::Devclean,
        paths: valid_paths,
        policy: Some("vault".to_string()),
        custom_base: None,
        preconditions: Some(preconditions),
    };

    let plan = create_plan(plan_req)?;
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    fn test_plan_sandbox(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("myoffice_plan_test_{}_{}", tag, nanos));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    #[allow(clippy::disallowed_methods)]
    fn test_s06_ac_07_08_09_10_devclean_make_plan_and_s04_integration() {
        let root = test_plan_sandbox("s06_plan");
        let proj_dir = root.join("my_rust_app");
        fs::create_dir_all(&proj_dir).unwrap();

        let cargo_toml = proj_dir.join("Cargo.toml");
        fs::write(
            &cargo_toml,
            "[package]\nname = \"my_rust_app\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();

        let target_dir = proj_dir.join("target");
        fs::create_dir_all(&target_dir).unwrap();
        fs::write(target_dir.join("app.exe"), "executable binary").unwrap();

        // Seed run into dev runs
        let run_id = 999;
        let mock_project = super::super::DevProject {
            id: 1,
            root: proj_dir.display().to_string(),
            ecosystem: "rust".to_string(),
            last_activity: 1000,
            inactive_days: 120,
            git_state: DevGitState::NoGit,
            artifacts: vec![super::super::DevArtifact {
                rel_path: "target".to_string(),
                bytes: 1024,
                files: 1,
                confidence: super::super::DevConfidence::High,
                restore_cmd: "cargo build".to_string(),
                warnings: vec![],
                level: 2,
                lock_strength: "strong".to_string(),
                has_release_artifacts: false,
            }],
            total_bytes: 1024,
            total_files: 1,
            marker_file: "Cargo.toml".to_string(),
        };

        {
            let mut runs = get_dev_runs().write().unwrap();
            runs.insert(run_id, vec![mock_project]);
        }

        let selection = vec![DevSelection {
            project_root: proj_dir.display().to_string(),
            rel_paths: vec!["target".to_string()],
        }];

        // 1. Plan creation success
        let plan = devclean_make_plan(run_id, &selection).expect("make plan");
        assert_eq!(plan.kind, BatchKind::Devclean);
        assert_eq!(plan.items.len(), 1);
        assert_eq!(plan.preconditions.len(), 1);
        assert_eq!(plan.preconditions[0].path, cargo_toml);

        // 2. Execute plan with action::execute
        let custom_vault = root.join("vault_store");
        fs::create_dir_all(&custom_vault).unwrap();

        let cancel = crate::scan::CancelToken::new();
        let exec_summary = crate::action::execute::execute_plan(
            &plan.plan_id,
            &plan.plan_hash,
            true,
            &cancel,
            Some(&custom_vault),
            None,
        )
        .expect("execute plan");

        assert_eq!(exec_summary.items_moved, 1);
        // Target directory was moved to vault via atomic rename
        assert!(!target_dir.exists(), "target dir should be moved to vault");

        // 3. Purge test (AC-09): permanent purge frees space
        let purge_summary =
            crate::action::purge::purge_batch(&exec_summary.batch_id, true, Some(&custom_vault))
                .expect("purge batch");
        assert_eq!(purge_summary.purged_items, 1);

        let _ = fs::remove_dir_all(&root);
    }
}
