//! Undo engine (S04-T05)
//!
//! Restores quarantined items back to their original paths.
//! If destination path is occupied, restores with suffix `(khôi phục)` without overwriting.
//! Automatically recreates missing parent directories if needed.

use std::fs;
use std::path::{Path, PathBuf};

use crate::action::manifest::{BatchManifest, BatchState, ItemStatus};
use crate::action::vault::find_batch_dir;
use crate::error::ActionError;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UndoSummary {
    pub batch_id: String,
    pub restored: u32,
    pub renamed: u32,
    pub failed: u32,
}

/// Generates a non-conflicting restore path by appending suffix `(khôi phục)`.
fn generate_restored_path(original: &Path) -> PathBuf {
    let parent = original.parent().unwrap_or_else(|| Path::new(""));
    let stem = original
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "restored".to_string());
    let ext = original
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();

    let mut candidate = parent.join(format!("{stem} (khôi phục){ext}"));
    let mut counter = 2;
    while candidate.exists() {
        candidate = parent.join(format!("{stem} (khôi phục {counter}){ext}"));
        counter += 1;
    }
    candidate
}

/// Restores items from a batch back to the original file system locations.
pub fn undo_batch(
    batch_id: &str,
    item_seqs: Option<&[u32]>,
    custom_vault_base: Option<&Path>,
) -> Result<UndoSummary, ActionError> {
    // Locate batch directory across all volumes or custom base
    let (_vault_root, batch_dir) = find_batch_dir(batch_id, custom_vault_base)?;

    let mut manifest = BatchManifest::read_from_dir(&batch_dir)?;

    let mut restored_count = 0u32;
    let mut renamed_count = 0u32;
    let mut failed_count = 0u32;

    for item in &mut manifest.items {
        if item.status != ItemStatus::Moved {
            continue;
        }

        if let Some(filter_seqs) = item_seqs {
            if !filter_seqs.contains(&item.seq) {
                continue;
            }
        }

        let store_name = match &item.store_name {
            Some(name) => name.clone(),
            None => {
                failed_count += 1;
                continue;
            }
        };

        let vault_file = batch_dir.join(&store_name);
        if !vault_file.exists() {
            item.status = ItemStatus::Failed;
            item.error_code = Some("E-QUA-003: Tệp không còn tồn tại trong kho".to_string());
            failed_count += 1;
            continue;
        }

        let mut target_dest = item.original_path.clone();
        let mut was_renamed = false;

        // S04-AC-07: Never overwrite. If destination exists, append suffix
        if target_dest.exists() {
            target_dest = generate_restored_path(&item.original_path);
            was_renamed = true;
        }

        // Recreate parent directory if missing
        if let Some(parent) = target_dest.parent() {
            if !parent.exists() {
                if let Err(e) = fs::create_dir_all(parent) {
                    item.status = ItemStatus::Failed;
                    item.error_code = Some(format!("Không thể tạo lại thư mục cha: {e}"));
                    failed_count += 1;
                    continue;
                }
            }
        }

        // Move back from vault
        if let Err(e) = fs::rename(&vault_file, &target_dest) {
            item.status = ItemStatus::Failed;
            item.error_code = Some(format!("Không thể khôi phục tệp: {e}"));
            failed_count += 1;
            continue;
        }

        item.status = ItemStatus::Restored;
        restored_count += 1;
        if was_renamed {
            renamed_count += 1;
            item.error_code =
                Some("E-QUA-007: Đích bị chiếm, đã khôi phục với tên hậu tố".to_string());
        }
    }

    // Update batch state
    let all_restored = manifest
        .items
        .iter()
        .all(|i| i.status == ItemStatus::Restored || i.status == ItemStatus::Failed);
    manifest.state = if all_restored && failed_count == 0 {
        BatchState::Restored
    } else {
        BatchState::PartiallyRestored
    };

    manifest.write_atomic(&batch_dir)?;

    Ok(UndoSummary {
        batch_id: batch_id.to_string(),
        restored: restored_count,
        renamed: renamed_count,
        failed: failed_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestSandbox(PathBuf);
    impl TestSandbox {
        fn new(name: &str) -> Self {
            let p = std::env::temp_dir()
                .join(format!("myoffice_undo_test_{name}_{}", std::process::id()));
            #[allow(clippy::disallowed_methods)]
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            Self(p)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for TestSandbox {
        fn drop(&mut self) {
            #[allow(clippy::disallowed_methods)]
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn s04_ac_05_and_07_undo_restores_cleanly_and_handles_occupied_destination() {
        let temp = TestSandbox::new("undo_occupied");
        let src_file = temp.path().join("sub").join("data.txt");
        fs::create_dir_all(src_file.parent().unwrap()).unwrap();
        fs::write(&src_file, b"sample content").unwrap();

        // 1. Move to vault via execute
        let plan_req = crate::action::plan::PlanRequest {
            kind: crate::action::manifest::BatchKind::UserDelete,
            paths: vec![src_file.clone()],
            policy: Some("vault".to_string()),
            custom_base: Some(temp.path().to_path_buf()),
            preconditions: None,
        };
        let plan = crate::action::plan::create_plan(plan_req).unwrap();
        let cancel = crate::scan::CancelToken::new();
        let summary = crate::action::execute::execute_plan(
            &plan.plan_id,
            &plan.plan_hash,
            true,
            &cancel,
            Some(temp.path()),
            None,
        )
        .unwrap();

        assert!(!src_file.exists());

        // Delete parent folder to test recreation
        #[allow(clippy::disallowed_methods)]
        let _ = fs::remove_dir_all(src_file.parent().unwrap());
        assert!(!src_file.parent().unwrap().exists());

        // 2. Undo: parent recreated and file restored
        let undo_res = undo_batch(&summary.batch_id, None, Some(temp.path())).unwrap();
        assert_eq!(undo_res.restored, 1);
        assert_eq!(undo_res.renamed, 0);
        assert!(src_file.exists());
        assert_eq!(fs::read(&src_file).unwrap(), b"sample content");

        // 3. Occupied destination: create new file at src_file before 2nd move/undo
        let plan_req2 = crate::action::plan::PlanRequest {
            kind: crate::action::manifest::BatchKind::UserDelete,
            paths: vec![src_file.clone()],
            policy: Some("vault".to_string()),
            custom_base: Some(temp.path().to_path_buf()),
            preconditions: None,
        };
        let plan2 = crate::action::plan::create_plan(plan_req2).unwrap();
        let summary2 = crate::action::execute::execute_plan(
            &plan2.plan_id,
            &plan2.plan_hash,
            true,
            &cancel,
            Some(temp.path()),
            None,
        )
        .unwrap();

        // Put an interfering file at src_file!
        fs::write(&src_file, b"interfering occupant").unwrap();

        // Undo batch 2: should rename with suffix `(khôi phục)`
        let undo_res2 = undo_batch(&summary2.batch_id, None, Some(temp.path())).unwrap();
        assert_eq!(undo_res2.restored, 1);
        assert_eq!(undo_res2.renamed, 1); // Renamed!

        // Original occupant untouched!
        assert_eq!(fs::read(&src_file).unwrap(), b"interfering occupant");

        // Restored file exists with suffix!
        let suffixed = temp.path().join("sub").join("data (khôi phục).txt");
        assert!(suffixed.exists());
        assert_eq!(fs::read(&suffixed).unwrap(), b"sample content");
    }
}
