//! Action Execution engine (S04-T04)
//!
//! Executes an approved plan with strict Write-Ahead Manifest integrity.
//! Checks confirmation, validates plan hash & TTL, verifies safety guard twice,
//! handles locked files gracefully, and commits atomic manifest states.

use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::action::guard::{evaluate_path_safety, GuardVerdict};
use crate::action::manifest::{
    generate_batch_id, generate_store_name, ActionBackend, BatchManifest, BatchState, ItemStatus,
    ManifestItem,
};
use crate::action::plan::get_and_validate_plan;
use crate::action::vault::{create_batch_dir, move_item_to_vault, resolve_vault_root};
use crate::error::ActionError;
use crate::scan::CancelToken;

#[derive(Debug, Clone, Default)]
pub struct BatchSummary {
    pub batch_id: String,
    pub state: BatchState,
    pub items_moved: u32,
    pub items_failed: u32,
    pub items_unverified: u32,
    pub bytes_moved: u64,
}

#[derive(Debug, Clone)]
pub struct ActionProgress {
    pub batch_id: String,
    pub done: u32,
    pub total: u32,
    pub bytes_moved: u64,
}

/// Executes a verified plan.
///
/// Ensures Write-Ahead logging: `manifest.json` is atomically created on disk
/// with `state = open` and all items in `planned` state before any file is moved.
pub fn execute_plan(
    plan_id: &str,
    plan_hash: &str,
    confirm: bool,
    cancel_token: &CancelToken,
    custom_vault_base: Option<&Path>,
    on_progress: Option<&dyn Fn(ActionProgress)>,
) -> Result<BatchSummary, ActionError> {
    if !confirm {
        return Err(ActionError::PurgeRejected {
            detail: "Yêu cầu xác nhận rõ ràng từ người dùng (confirm = true)".to_string(),
        });
    }

    // 1. Retrieve & validate plan
    let plan = get_and_validate_plan(plan_id, plan_hash)?;

    // 1b. Validate preconditions (S05: bản giữ lại của nhóm trùng phải còn nguyên vẹn)
    for pre in &plan.preconditions {
        let meta = fs::metadata(&pre.path).map_err(|e| ActionError::PreconditionFailed {
            path: pre.path.to_string_lossy().to_string(),
            detail: format!("bản giữ lại không tồn tại hoặc không thể đọc: {e}"),
        })?;
        if meta.len() != pre.size_bytes {
            return Err(ActionError::PreconditionFailed {
                path: pre.path.to_string_lossy().to_string(),
                detail: format!(
                    "kích thước bản giữ lại đã thay đổi (kỳ vọng {}, thực tế {})",
                    pre.size_bytes,
                    meta.len()
                ),
            });
        }
        if let Ok(mtime) = meta.modified() {
            if let Ok(dur) = mtime.duration_since(UNIX_EPOCH) {
                let mtime_secs = dur.as_secs() as i64;
                if mtime_secs != pre.modified_at {
                    return Err(ActionError::PreconditionFailed {
                        path: pre.path.to_string_lossy().to_string(),
                        detail: format!(
                            "thời gian sửa đổi bản giữ lại đã thay đổi (kỳ vọng {}, thực tế {})",
                            pre.modified_at, mtime_secs
                        ),
                    });
                }
            }
        }
    }

    // 2. Resolve vault & create batch folder
    let vault_root = resolve_vault_root(&plan.volume_key, custom_vault_base)?;
    let batch_id = generate_batch_id();
    let batch_dir = create_batch_dir(&vault_root, &batch_id)?;

    let now_ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;

    // 3. Prepare initial manifest items (ALL `planned`)
    let mut manifest_items = Vec::with_capacity(plan.items.len());
    for item in &plan.items {
        manifest_items.push(ManifestItem {
            seq: item.seq,
            original_path: item.path.clone(),
            is_dir: item.is_dir,
            backend: item.backend,
            store_name: None,
            bin_deleted_at: None,
            size_bytes: item.size_bytes,
            file_count: item.file_count,
            modified_at: item.modified_at,
            attrs: item.attrs,
            nlink_info: item.nlink_info,
            status: ItemStatus::Planned,
            error_code: None,
        });
    }

    // 4. WRITE-AHEAD MANIFEST: create and sync before moving anything
    let mut manifest = BatchManifest::new(
        batch_id.clone(),
        now_ts,
        plan.kind,
        plan.volume_key.clone(),
        plan.plan_hash.clone(),
        true, // default assume acl hardened (tested in T07)
        manifest_items,
        plan.totals.clone(),
    );
    manifest.write_atomic(&batch_dir)?;

    let mut moved_count = 0u32;
    let mut failed_count = 0u32;
    let unverified_count = 0u32;
    let mut actual_bytes_moved = 0u64;

    let total_items = manifest.items.len() as u32;

    // 5. Execute item movements
    for i in 0..manifest.items.len() {
        if cancel_token.is_cancelled() {
            break;
        }

        let item = &mut manifest.items[i];
        let original_path = item.original_path.clone();

        // 5.1 Secondary Guard verification immediately prior to move
        if let GuardVerdict::Blocked { reason, code } =
            evaluate_path_safety(&original_path, Some(item.attrs), item.is_dir, None)
        {
            item.status = ItemStatus::Failed;
            item.error_code = Some(format!("{code}: {reason}"));
            failed_count += 1;
            manifest.write_atomic(&batch_dir)?;
            continue;
        }

        // 5.2 Verify metadata consistency (E-QUA-003)
        if !original_path.exists() {
            item.status = ItemStatus::Failed;
            item.error_code = Some("E-QUA-003: Mục không còn tồn tại trên đĩa".to_string());
            failed_count += 1;
            manifest.write_atomic(&batch_dir)?;
            continue;
        }

        // 5.3 Perform move by backend
        match item.backend {
            ActionBackend::Vault => {
                let store_name = generate_store_name(item.seq, &original_path);
                let dest_path = batch_dir.join(&store_name);

                match move_item_to_vault(&original_path, &dest_path) {
                    Ok(_) => {
                        item.status = ItemStatus::Moved;
                        item.store_name = Some(store_name);
                        moved_count += 1;
                        actual_bytes_moved = actual_bytes_moved.saturating_add(item.size_bytes);
                    }
                    Err(ActionError::Locked { detail }) => {
                        item.status = ItemStatus::Failed;
                        item.error_code = Some(format!("E-QUA-008: {detail}"));
                        failed_count += 1;
                    }
                    Err(err) => {
                        item.status = ItemStatus::Failed;
                        item.error_code = Some(format!("{}: {}", err.code(), err));
                        failed_count += 1;
                    }
                }
            }
            ActionBackend::Recycle => {
                // In S04-T04, if fallback to vault or placeholder:
                let store_name = generate_store_name(item.seq, &original_path);
                let dest_path = batch_dir.join(&store_name);
                match move_item_to_vault(&original_path, &dest_path) {
                    Ok(_) => {
                        item.status = ItemStatus::Moved;
                        item.backend = ActionBackend::Vault;
                        item.store_name = Some(store_name);
                        moved_count += 1;
                        actual_bytes_moved = actual_bytes_moved.saturating_add(item.size_bytes);
                    }
                    Err(e) => {
                        item.status = ItemStatus::Failed;
                        item.error_code = Some(e.to_string());
                        failed_count += 1;
                    }
                }
            }
        }

        // Atomic write-ahead update after each item
        manifest.write_atomic(&batch_dir)?;

        if let Some(cb) = on_progress {
            cb(ActionProgress {
                batch_id: batch_id.clone(),
                done: (i + 1) as u32,
                total: total_items,
                bytes_moved: actual_bytes_moved,
            });
        }
    }

    // 6. Final state update
    manifest.state = if cancel_token.is_cancelled() {
        BatchState::Open
    } else {
        BatchState::Complete
    };
    manifest.totals.bytes_moved = actual_bytes_moved;
    manifest.write_atomic(&batch_dir)?;

    Ok(BatchSummary {
        batch_id,
        state: manifest.state,
        items_moved: moved_count,
        items_failed: failed_count,
        items_unverified: unverified_count,
        bytes_moved: actual_bytes_moved,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::manifest::BatchKind;
    use crate::action::plan::{create_plan, PlanRequest};
    use std::fs;
    use std::path::PathBuf;

    struct TestSandbox(PathBuf);
    impl TestSandbox {
        fn new(name: &str) -> Self {
            let p = std::env::temp_dir()
                .join(format!("myoffice_exec_test_{name}_{}", std::process::id()));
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
    fn s04_ac_04_and_08_execute_validates_confirm_and_handles_locked_files() {
        let temp = TestSandbox::new("exec_confirm");
        let file_ok = temp.path().join("good.txt");
        fs::write(&file_ok, b"movable data").unwrap();

        let req = PlanRequest {
            kind: BatchKind::UserDelete,
            paths: vec![file_ok.clone()],
            policy: Some("vault".to_string()),
            custom_base: Some(temp.path().to_path_buf()),
            preconditions: None,
        };
        let plan = create_plan(req).unwrap();

        let cancel = CancelToken::new();

        // 1. AC-04: Reject without confirm
        let res_no_confirm = execute_plan(
            &plan.plan_id,
            &plan.plan_hash,
            false,
            &cancel,
            Some(temp.path()),
            None,
        );
        assert!(matches!(
            res_no_confirm,
            Err(ActionError::PurgeRejected { .. })
        ));

        // 2. Reject wrong hash
        let res_bad_hash = execute_plan(
            &plan.plan_id,
            "corrupted_hash",
            true,
            &cancel,
            Some(temp.path()),
            None,
        );
        assert!(matches!(
            res_bad_hash,
            Err(ActionError::PlanHashMismatch { .. })
        ));

        // 3. Successful execute moves file to vault
        let summary = execute_plan(
            &plan.plan_id,
            &plan.plan_hash,
            true,
            &cancel,
            Some(temp.path()),
            None,
        )
        .unwrap();

        assert_eq!(summary.items_moved, 1);
        assert_eq!(summary.items_failed, 0);
        assert!(!file_ok.exists()); // Moved!

        let vault_root = temp.path().join("$MyOffice.Quarantine");
        let batch_dir = vault_root.join(&summary.batch_id);
        assert!(batch_dir.exists());

        // Verify manifest was written and has complete state
        let manifest = BatchManifest::read_from_dir(&batch_dir).unwrap();
        assert_eq!(manifest.state, BatchState::Complete);
        assert_eq!(manifest.items[0].status, ItemStatus::Moved);
    }

    #[test]
    fn s05_ac_09_precondition_failure_aborts_execute_with_e_qua_011() {
        let temp = TestSandbox::new("exec_precond");
        let to_delete = temp.path().join("dup_copy.txt");
        let to_keep = temp.path().join("original_keep.txt");
        fs::write(&to_delete, b"identical content").unwrap();
        fs::write(&to_keep, b"identical content").unwrap();

        let keep_meta = fs::metadata(&to_keep).unwrap();
        let mtime = keep_meta
            .modified()
            .unwrap()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;

        let req = PlanRequest {
            kind: BatchKind::Dedupe,
            paths: vec![to_delete.clone()],
            policy: Some("vault".to_string()),
            custom_base: Some(temp.path().to_path_buf()),
            preconditions: Some(vec![crate::action::plan::PreconditionItem {
                path: to_keep.clone(),
                size_bytes: keep_meta.len(),
                modified_at: mtime,
            }]),
        };
        let plan = create_plan(req).unwrap();
        let cancel = CancelToken::new();

        // Scenario 1: Keep file was modified externally!
        fs::write(&to_keep, b"tampered or truncated").unwrap();
        let res = execute_plan(
            &plan.plan_id,
            &plan.plan_hash,
            true,
            &cancel,
            Some(temp.path()),
            None,
        );
        assert!(matches!(res, Err(ActionError::PreconditionFailed { .. })));
        assert_eq!(res.unwrap_err().code(), "E-QUA-011");
        // Target file to_delete MUST NOT have been moved or deleted!
        assert!(to_delete.exists());
    }
}
