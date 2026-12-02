//! Purge engine (S04-T05)
//!
//! Permanently deletes items strictly residing inside the quarantine vault.
//! Requires explicit user confirmation (`confirm = true`).
//! Reclaims physical disk space and updates manifest state to `purged`.

use std::path::Path;

use crate::action::manifest::{BatchManifest, BatchState, ItemStatus};
use crate::action::vault::find_batch_dir;
use crate::error::ActionError;
use crate::quarantine::purge_item_in_vault;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PurgeSummary {
    pub batch_id: String,
    pub purged_items: u32,
    pub freed_bytes: u64,
}

/// Permanently purges a batch from the quarantine vault.
///
/// Requires `confirm = true`. Rejects any path outside the vault directory with `E-QUA-006`.
pub fn purge_batch(
    batch_id: &str,
    confirm: bool,
    custom_vault_base: Option<&Path>,
) -> Result<PurgeSummary, ActionError> {
    if !confirm {
        return Err(ActionError::PurgeRejected {
            detail: "Cần xác nhận rõ ràng của người dùng trước khi xóa vĩnh viễn (confirm = true)"
                .to_string(),
        });
    }

    let (_vault_root, batch_dir) = find_batch_dir(batch_id, custom_vault_base)?;

    let mut manifest = BatchManifest::read_from_dir(&batch_dir)?;

    let mut purged_count = 0u32;
    let mut total_freed_bytes = 0u64;

    for item in &mut manifest.items {
        if item.status != ItemStatus::Moved {
            continue;
        }

        if let Some(store_name) = &item.store_name {
            let vault_item_path = batch_dir.join(store_name);
            // Strict quarantine deletion gate
            purge_item_in_vault(&batch_dir, &vault_item_path)?;
            item.status = ItemStatus::Purged;
            purged_count += 1;
            total_freed_bytes = total_freed_bytes.saturating_add(item.size_bytes);
        }
    }

    manifest.state = BatchState::Purged;
    manifest.write_atomic(&batch_dir)?;

    Ok(PurgeSummary {
        batch_id: batch_id.to_string(),
        purged_items: purged_count,
        freed_bytes: total_freed_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};

    struct TestSandbox(PathBuf);
    impl TestSandbox {
        fn new(name: &str) -> Self {
            let p = std::env::temp_dir()
                .join(format!("myoffice_purge_test_{name}_{}", std::process::id()));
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
    fn s04_ac_09_and_10_purge_requires_confirmation_and_enforces_vault_boundary() {
        let temp = TestSandbox::new("purge_safety");
        let src_file = temp.path().join("junk.tmp");
        fs::write(&src_file, vec![0u8; 8192]).unwrap();

        // 1. Move to vault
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

        // 2. Reject without confirm
        let err_no_confirm = purge_batch(&summary.batch_id, false, Some(temp.path()));
        assert!(matches!(
            err_no_confirm,
            Err(ActionError::PurgeRejected { .. })
        ));

        // 3. Purge with confirm succeeds and deletes from vault
        let res = purge_batch(&summary.batch_id, true, Some(temp.path())).unwrap();
        assert_eq!(res.purged_items, 1);
        assert_eq!(res.freed_bytes, 8192);

        let vault_root = temp.path().join("$MyOffice.Quarantine");
        let batch_dir = vault_root.join(&summary.batch_id);
        let manifest = BatchManifest::read_from_dir(&batch_dir).unwrap();
        assert_eq!(manifest.state, BatchState::Purged);
        assert_eq!(manifest.items[0].status, ItemStatus::Purged);

        // 4. Boundary escape test: attempting to purge external file fails with E-QUA-006
        let external_file = temp.path().join("system_important.dll");
        fs::write(&external_file, b"danger").unwrap();
        let boundary_err = purge_item_in_vault(&batch_dir, &external_file);
        assert!(matches!(
            boundary_err,
            Err(ActionError::PurgeRejected { .. })
        ));
        assert!(external_file.exists()); // Untouched!
    }
}
