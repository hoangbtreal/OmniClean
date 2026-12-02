//! Crash Recovery engine (S04-T05)
//!
//! Invoked during application startup. Scans quarantine vaults for incomplete
//! batches (`state = open`), inspects disk truth vs write-ahead manifest,
//! and reconciles items back to consistent states without losing files.

use std::fs;
use std::path::Path;

use crate::action::manifest::{BatchManifest, BatchState, ItemStatus};
use crate::action::vault::resolve_vault_root;
use crate::error::ActionError;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecoverReport {
    pub batches_checked: u32,
    pub items_resolved: u32,
    pub items_conflicted: u32,
}

/// Recovers any interrupted or unclosed batches.
pub fn recover_open_batches(
    custom_vault_base: Option<&Path>,
) -> Result<RecoverReport, ActionError> {
    let vault_root = resolve_vault_root("C:", custom_vault_base)?;
    if !vault_root.exists() {
        return Ok(RecoverReport::default());
    }

    let mut report = RecoverReport::default();

    if let Ok(entries) = fs::read_dir(&vault_root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }

            let manifest_path = path.join("manifest.json");
            if !manifest_path.exists() {
                continue;
            }

            report.batches_checked += 1;

            if let Ok(mut manifest) = BatchManifest::read_from_dir(&path) {
                if manifest.state != BatchState::Open {
                    continue;
                }

                let mut modified = false;

                for item in &mut manifest.items {
                    if item.status != ItemStatus::Planned {
                        continue;
                    }

                    let orig_exists = item.original_path.exists();
                    let vault_file_exists = if let Some(name) = &item.store_name {
                        path.join(name).exists()
                    } else {
                        false
                    };

                    match (orig_exists, vault_file_exists) {
                        (true, false) => {
                            // Interrupted before move occurred: mark failed
                            item.status = ItemStatus::Failed;
                            item.error_code =
                                Some("E-QUA-003: Gián đoạn sập nguồn trước khi chuyển".to_string());
                            report.items_resolved += 1;
                            modified = true;
                        }
                        (false, true) => {
                            // Interrupted after move completed but before manifest update: reconcile to moved!
                            item.status = ItemStatus::Moved;
                            report.items_resolved += 1;
                            modified = true;
                        }
                        (true, true) => {
                            // File exists in both locations: conflict
                            item.status = ItemStatus::Failed;
                            item.error_code =
                                Some("Xung đột: tệp tồn tại cả ở gốc lẫn trong kho".to_string());
                            report.items_conflicted += 1;
                            modified = true;
                        }
                        (false, false) => {
                            // Neither exists: lost/deleted externally
                            item.status = ItemStatus::Failed;
                            item.error_code = Some("E-QUA-003: Tệp mất ngoài hệ thống".to_string());
                            report.items_resolved += 1;
                            modified = true;
                        }
                    }
                }

                if modified || manifest.state == BatchState::Open {
                    manifest.state = BatchState::Complete;
                    let _ = manifest.write_atomic(&path);
                }
            }
        }
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};

    struct TestSandbox(PathBuf);
    impl TestSandbox {
        fn new(name: &str) -> Self {
            let p = std::env::temp_dir().join(format!(
                "myoffice_recover_test_{name}_{}",
                std::process::id()
            ));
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
    fn s04_ac_06_fault_injection_recover_reconciles_interrupted_batches() {
        let temp = TestSandbox::new("recover_fault");
        let vault_root = temp.path().join("$MyOffice.Quarantine");
        let batch_dir = vault_root.join("20261116-crashed-batch");
        fs::create_dir_all(&batch_dir).unwrap();

        // Simulate crash right after Write-Ahead Manifest creation:
        // Item 1: Planned, original still exists on disk, vault does not
        let orig_file1 = temp.path().join("file1.txt");
        fs::write(&orig_file1, b"unmoved").unwrap();

        // Item 2: Planned, but move succeeded and original was gone, vault exists
        let orig_file2 = temp.path().join("file2.txt");
        let vault_file2 = batch_dir.join("2-stored");
        fs::write(&vault_file2, b"moved_data").unwrap();

        let item1 = crate::action::manifest::ManifestItem {
            seq: 1,
            original_path: orig_file1.clone(),
            is_dir: false,
            backend: crate::action::manifest::ActionBackend::Vault,
            store_name: Some("1-stored".to_string()),
            bin_deleted_at: None,
            size_bytes: 7,
            file_count: 1,
            modified_at: 1700000000,
            attrs: 32,
            nlink_info: crate::action::manifest::NlinkInfo::Exact,
            status: ItemStatus::Planned,
            error_code: None,
        };

        let item2 = crate::action::manifest::ManifestItem {
            seq: 2,
            original_path: orig_file2.clone(),
            is_dir: false,
            backend: crate::action::manifest::ActionBackend::Vault,
            store_name: Some("2-stored".to_string()),
            bin_deleted_at: None,
            size_bytes: 10,
            file_count: 1,
            modified_at: 1700000000,
            attrs: 32,
            nlink_info: crate::action::manifest::NlinkInfo::Exact,
            status: ItemStatus::Planned,
            error_code: None,
        };

        let mut manifest = BatchManifest::new(
            "20261116-crashed-batch".to_string(),
            1700000000,
            crate::action::manifest::BatchKind::UserDelete,
            "C:".to_string(),
            "dummy_hash".to_string(),
            true,
            vec![item1, item2],
            crate::action::manifest::BatchTotals::default(),
        );
        manifest.state = BatchState::Open; // Crash state!
        manifest.write_atomic(&batch_dir).unwrap();

        // Run recovery
        let report = recover_open_batches(Some(temp.path())).unwrap();
        assert_eq!(report.batches_checked, 1);
        assert_eq!(report.items_resolved, 2);

        // Verify reconciled manifest
        let reconciled = BatchManifest::read_from_dir(&batch_dir).unwrap();
        assert_eq!(reconciled.state, BatchState::Complete);
        assert_eq!(reconciled.items[0].status, ItemStatus::Failed); // item 1 was not moved
        assert_eq!(reconciled.items[1].status, ItemStatus::Moved); // item 2 reconciled to moved
    }
}
