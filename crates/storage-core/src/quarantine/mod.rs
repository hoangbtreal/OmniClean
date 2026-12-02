#![allow(clippy::disallowed_methods)]
//! Quarantine module (S04)
//!
//! Under Charter Invariant 1 and Conventions, ONLY `storage_core::quarantine`
//! is permitted to invoke `std::fs` file deletion methods for permanent purge of
//! files strictly inside the quarantine vault.

use std::fs;
use std::path::Path;

use crate::error::ActionError;

/// Safely removes a file or directory strictly located inside the quarantine vault directory.
///
/// Refuses to delete anything outside `vault_dir` with `E-QUA-006`.
pub fn purge_item_in_vault(vault_dir: &Path, target: &Path) -> Result<(), ActionError> {
    let norm_vault = crate::action::guard::strip_verbatim_and_normalize(vault_dir);
    let norm_target = crate::action::guard::strip_verbatim_and_normalize(target);

    let vault_str = norm_vault.to_string_lossy().to_lowercase();
    let target_str = norm_target.to_string_lossy().to_lowercase();

    // Strict boundary enforcement (S04-AC-09, S04-AC-10)
    if !target_str.starts_with(&vault_str) || target_str == vault_str {
        return Err(ActionError::PurgeRejected {
            detail: format!(
                "Đường dẫn `{}` không nằm hoàn toàn bên trong thư mục kho `{}`",
                target.display(),
                vault_dir.display()
            ),
        });
    }

    let meta = match fs::symlink_metadata(target) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };

    let is_reparse = {
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            (meta.file_attributes() & 0x0000_0400) != 0
        }
        #[cfg(not(windows))]
        {
            meta.file_type().is_symlink()
        }
    };

    if is_reparse {
        // Only unlink the junction/symlink; do not recurse into target directory!
        if meta.is_dir() {
            fs::remove_dir(target)?;
        } else {
            fs::remove_file(target)?;
        }
    } else if meta.is_dir() {
        fs::remove_dir_all(target)?;
    } else {
        fs::remove_file(target)?;
    }

    Ok(())
}

/// Returns `true` while quarantine is active.
#[must_use]
pub fn is_active() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn b0_quarantine_placeholder_smoke() {
        assert!(is_active());
    }
}
