//! Quarantine Vault directory management and atomic moving (S04-T04)
//!
//! Vault layout: `<volume>/$MyOffice.Quarantine/<batch_id>/`
//! Fallback: `%LOCALAPPDATA%/MyOffice/vault/<batch_id>/` (only if on the same volume).
//! Moves items using `std::fs::rename` (same volume atomic move, preserving all permissions).

use std::fs;
use std::path::{Path, PathBuf};

use crate::action::guard::strip_verbatim_and_normalize;
use crate::error::ActionError;

/// Resolves the root directory of the quarantine vault for a given volume.
///
/// Tries `<volume>/$MyOffice.Quarantine`. If creating the directory fails (e.g. lack of admin
/// rights on `C:\`), falls back to `%LOCALAPPDATA%/MyOffice/vault` if and only if both reside
/// on the same volume. Otherwise returns `ActionError::CannotCreateVault`.
pub fn resolve_vault_root(
    volume_key: &str,
    custom_base: Option<&Path>,
) -> Result<PathBuf, ActionError> {
    if let Some(base) = custom_base {
        let vault = base.join("$MyOffice.Quarantine");
        if !vault.exists() {
            fs::create_dir_all(&vault)?;
        }
        return Ok(vault);
    }

    let clean_vol = volume_key.trim_end_matches('\\').trim_end_matches('/');
    let primary = PathBuf::from(format!(r"{clean_vol}\$MyOffice.Quarantine"));

    // Attempt primary root
    match fs::create_dir_all(&primary) {
        Ok(_) => Ok(primary),
        Err(err) => {
            // Check fallback in LOCALAPPDATA
            if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
                let local_path = PathBuf::from(&local_app_data);
                let local_norm = strip_verbatim_and_normalize(&local_path);
                let local_str = local_norm.to_string_lossy().to_uppercase();
                let vol_upper = clean_vol.to_uppercase();

                // Only fallback if LOCALAPPDATA is on the same volume
                if local_str.starts_with(&vol_upper) {
                    let fallback = local_path.join("MyOffice").join("vault");
                    fs::create_dir_all(&fallback).map_err(|e| ActionError::CannotCreateVault {
                        volume_key: volume_key.to_string(),
                        detail: format!("Cả kho chính lẫn fallback đều lỗi: {e}"),
                    })?;
                    return Ok(fallback);
                }
            }

            Err(ActionError::CannotCreateVault {
                volume_key: volume_key.to_string(),
                detail: format!("Không thể tạo kho tại `{}`: {}", primary.display(), err),
            })
        }
    }
}

/// Discovers all existing Quarantine Vault root directories across all drive letters and `%LOCALAPPDATA%`.
pub fn discover_all_vault_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for letter in b'A'..=b'Z' {
        let candidate = PathBuf::from(format!(r"{}:\$MyOffice.Quarantine", letter as char));
        if candidate.is_dir() {
            roots.push(candidate);
        }
    }
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let fallback = PathBuf::from(local_app_data).join("MyOffice").join("vault");
        if fallback.is_dir() && !roots.contains(&fallback) {
            roots.push(fallback);
        }
    }
    roots
}

/// Locates `(vault_root, batch_dir)` for a `batch_id` across all volumes (or `custom_base`).
pub fn find_batch_dir(
    batch_id: &str,
    custom_base: Option<&Path>,
) -> Result<(PathBuf, PathBuf), ActionError> {
    if custom_base.is_some() {
        let vault_root = resolve_vault_root("C:", custom_base)?;
        let batch_dir = vault_root.join(batch_id);
        if batch_dir.exists() {
            return Ok((vault_root, batch_dir));
        }
        return Err(ActionError::PlanExpired {
            plan_id: batch_id.to_string(),
        });
    }

    for vault_root in discover_all_vault_roots() {
        let batch_dir = vault_root.join(batch_id);
        if batch_dir.exists() {
            return Ok((vault_root, batch_dir));
        }
    }

    Err(ActionError::PlanExpired {
        plan_id: batch_id.to_string(),
    })
}

/// Applies hidden + system attributes and hardens ACLs on vault root using icacls.
///
/// Uses standard SIDs:
/// - `*S-1-5-18`: SYSTEM
/// - `*S-1-5-32-544`: Administrators
///
/// Returns `true` if hardening succeeded, `false` otherwise (so manifest records `acl_hardened`).
pub fn harden_vault_permissions(vault_root: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use std::process::Command;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            SetFileAttributesW, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM,
        };

        // 1. Set Hidden + System attributes
        let mut wide: Vec<u16> = vault_root.as_os_str().encode_wide().collect();
        wide.push(0);
        let _ = unsafe {
            SetFileAttributesW(
                PCWSTR(wide.as_ptr()),
                FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM,
            )
        };

        // 2. Run icacls commands to harden ACLs
        let path_str = vault_root.to_string_lossy().to_string();

        // Strip inheritance: /inheritance:r
        let inherit_res = Command::new("icacls")
            .args([&path_str, "/inheritance:r"])
            .output();

        if let Ok(out) = inherit_res {
            if !out.status.success() {
                return false;
            }
        } else {
            return false;
        }

        // Grant SYSTEM and Administrators
        let grant_res = Command::new("icacls")
            .args([
                &path_str,
                "/grant",
                "*S-1-5-18:(OI)(CI)F",
                "/grant",
                "*S-1-5-32-544:(OI)(CI)F",
            ])
            .output();

        if let Ok(out) = grant_res {
            if out.status.success() {
                return true;
            }
        }
        false
    }
    #[cfg(not(windows))]
    {
        let _ = vault_root;
        false
    }
}

/// Creates a batch directory inside the vault.
pub fn create_batch_dir(vault_root: &Path, batch_id: &str) -> Result<PathBuf, ActionError> {
    let batch_dir = vault_root.join(batch_id);
    fs::create_dir_all(&batch_dir)?;
    Ok(batch_dir)
}

/// Moves a file or directory into the vault using atomic `rename`.
///
/// Returns `ActionError::CrossVolumeDenied` if paths are on different volumes,
/// or `ActionError::Locked` if the target is held/locked by another process.
pub fn move_item_to_vault(src: &Path, dst: &Path) -> Result<(), ActionError> {
    // Validate same drive
    let src_norm = strip_verbatim_and_normalize(src);
    let dst_norm = strip_verbatim_and_normalize(dst);

    let src_vol = src_norm.components().next();
    let dst_vol = dst_norm.components().next();
    if src_vol != dst_vol {
        return Err(ActionError::CrossVolumeDenied {
            from: src.to_string_lossy().to_string(),
            to: dst.to_string_lossy().to_string(),
        });
    }

    // Atomic rename
    if let Err(e) = fs::rename(src, dst) {
        // Windows error 32 = ERROR_SHARING_VIOLATION, 5 = ERROR_ACCESS_DENIED (often locked file)
        if e.raw_os_error() == Some(32) || e.raw_os_error() == Some(5) {
            return Err(ActionError::Locked {
                detail: format!("Tệp hoặc thư mục `{}` đang bị khóa: {}", src.display(), e),
            });
        }
        return Err(ActionError::Io(e));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestSandbox(PathBuf);
    impl TestSandbox {
        fn new(name: &str) -> Self {
            let p = std::env::temp_dir()
                .join(format!("myoffice_vault_test_{name}_{}", std::process::id()));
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
    fn vault_resolution_and_same_volume_move() {
        let temp = TestSandbox::new("res_move");
        let vault_root = resolve_vault_root("C:", Some(temp.path())).unwrap();
        assert!(vault_root.exists());

        let batch_dir = create_batch_dir(&vault_root, "20261116-test-batch").unwrap();
        assert!(batch_dir.exists());

        let test_file = temp.path().join("source.txt");
        fs::write(&test_file, b"hello vault").unwrap();

        let dest_file = batch_dir.join("1-item");
        move_item_to_vault(&test_file, &dest_file).unwrap();

        assert!(!test_file.exists());
        assert!(dest_file.exists());
        assert_eq!(fs::read(&dest_file).unwrap(), b"hello vault");
    }

    #[test]
    fn s04_ac_14_vault_hardening_and_attributes() {
        let temp = TestSandbox::new("hardening");
        let vault_root = temp.path().join("$MyOffice.Quarantine");
        fs::create_dir_all(&vault_root).unwrap();

        // Calling harden_vault_permissions returns a boolean without panicking
        let _hardened = harden_vault_permissions(&vault_root);
    }
}
