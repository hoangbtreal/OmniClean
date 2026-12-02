#![allow(clippy::disallowed_methods)]
//! CR-001: Scoped temporary-file cleanup inside the app's index data directory.
//!
//! Only files with `.new` or `.tmp` extensions located strictly inside `data_dir`
//! may be removed through this module. Any violation returns `E-APP-001`.

use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::error::IndexError;

/// Canonical index data directory for the current user (`%LOCALAPPDATA%\MyOffice\index`).
pub fn data_dir() -> PathBuf {
    let local_appdata = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| "C:\\Temp".to_string());
    PathBuf::from(local_appdata).join("MyOffice").join("index")
}

fn strip_windows_verbatim(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{}", rest));
    }
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    path.to_path_buf()
}

fn has_allowed_temp_extension(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    ext.eq_ignore_ascii_case("new") || ext.eq_ignore_ascii_case("tmp")
}

fn contains_parent_dir_traversal(path: &Path) -> bool {
    path.components().any(|c| matches!(c, Component::ParentDir))
}

fn is_unc_string(path: &Path) -> bool {
    let s = path.to_string_lossy();
    s.starts_with(r"\\") || s.starts_with("//")
}

fn verify_inside_data_dir(data_dir: &Path, target: &Path) -> Result<PathBuf, IndexError> {
    if is_unc_string(data_dir) || is_unc_string(target) {
        return Err(IndexError::AppDataDeleteDenied {
            detail: "UNC paths are not allowed".to_string(),
        });
    }
    if contains_parent_dir_traversal(target) {
        return Err(IndexError::AppDataDeleteDenied {
            detail: "parent directory traversal `..` is not allowed".to_string(),
        });
    }
    if !has_allowed_temp_extension(target) {
        return Err(IndexError::AppDataDeleteDenied {
            detail: "only .new or .tmp files may be deleted".to_string(),
        });
    }

    let canon_data_raw =
        fs::canonicalize(data_dir).map_err(|e| IndexError::AppDataDeleteDenied {
            detail: format!("cannot resolve data_dir: {}", e),
        })?;
    let canon_data = strip_windows_verbatim(&canon_data_raw);

    let parent = target
        .parent()
        .ok_or_else(|| IndexError::AppDataDeleteDenied {
            detail: "target has no parent directory".to_string(),
        })?;

    let canon_parent_raw =
        fs::canonicalize(parent).map_err(|e| IndexError::AppDataDeleteDenied {
            detail: format!("cannot resolve target parent: {}", e),
        })?;
    let canon_parent = strip_windows_verbatim(&canon_parent_raw);

    if !canon_parent.starts_with(&canon_data) {
        return Err(IndexError::AppDataDeleteDenied {
            detail: "target lies outside index data_dir".to_string(),
        });
    }

    let file_name = target
        .file_name()
        .ok_or_else(|| IndexError::AppDataDeleteDenied {
            detail: "target missing file name".to_string(),
        })?;
    Ok(canon_parent.join(file_name))
}

/// Remove a single `.new` or `.tmp` file strictly inside `data_dir`.
///
/// Rejects directories, symlinks, invalid extensions, `..` traversal, and any
/// target outside `data_dir` with `E-APP-001`.
pub fn remove_temp_file(data_dir: &Path, target: &Path) -> Result<(), IndexError> {
    let checked = verify_inside_data_dir(data_dir, target)?;
    let meta = match fs::symlink_metadata(&checked) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => {
            return Err(IndexError::AppDataDeleteDenied {
                detail: format!("cannot inspect target metadata: {}", e),
            });
        }
    };

    if meta.is_dir() || meta.file_type().is_symlink() {
        return Err(IndexError::AppDataDeleteDenied {
            detail: "target must be a regular file, never a directory or symlink".to_string(),
        });
    }

    fs::remove_file(&checked).map_err(|e| IndexError::AppDataDeleteDenied {
        detail: format!("failed to delete temp file: {}", e),
    })
}

/// Remove any orphaned `.new` / `.tmp` regular files in the root of `data_dir`.
pub fn cleanup_orphaned_temp_files(data_dir: &Path) -> Result<usize, IndexError> {
    let entries = fs::read_dir(data_dir).map_err(|e| IndexError::AppDataDeleteDenied {
        detail: format!("failed to scan data_dir for orphaned temp files: {}", e),
    })?;
    let mut removed = 0usize;
    for entry_res in entries {
        let Ok(entry) = entry_res else { continue };
        let path = entry.path();
        if has_allowed_temp_extension(&path) {
            if let Ok(meta) = fs::symlink_metadata(&path) {
                if meta.is_file() && !meta.file_type().is_symlink() {
                    remove_temp_file(data_dir, &path)?;
                    removed += 1;
                }
            }
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn sandbox(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("myoffice_appdata_{}_{}", tag, nanos));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn s01_ac_11_appdata_allows_only_new_or_tmp_inside_data_dir() {
        let root = sandbox("ac11");
        let data_dir = root.join("index_data");
        let outside_dir = root.join("outside");
        fs::create_dir_all(&data_dir).expect("create data_dir");
        fs::create_dir_all(&outside_dir).expect("create outside_dir");

        // Valid .new and .tmp inside data_dir
        let valid_new = data_dir.join("vol_1.db.new");
        let valid_tmp = data_dir.join("scratch.tmp");
        fs::write(&valid_new, b"new").expect("write .new");
        fs::write(&valid_tmp, b"tmp").expect("write .tmp");
        remove_temp_file(&data_dir, &valid_new).expect("delete valid .new");
        remove_temp_file(&data_dir, &valid_tmp).expect("delete valid .tmp");
        assert!(!valid_new.exists());
        assert!(!valid_tmp.exists());

        // Reject non-.new/.tmp inside data_dir
        let protected_db = data_dir.join("vol_1.db");
        fs::write(&protected_db, b"keep").expect("write .db");
        let err_db = remove_temp_file(&data_dir, &protected_db).expect_err("reject .db");
        assert_eq!(err_db.code(), "E-APP-001");
        assert!(protected_db.exists());

        // Reject files outside data_dir even with .new extension
        let outside_new = outside_dir.join("foreign.new");
        fs::write(&outside_new, b"keep").expect("write outside .new");
        let err_outside = remove_temp_file(&data_dir, &outside_new).expect_err("reject outside");
        assert_eq!(err_outside.code(), "E-APP-001");
        assert!(outside_new.exists());

        // Reject .. traversal
        let traversal = data_dir.join("..").join("outside").join("foreign.new");
        let err_trav = remove_temp_file(&data_dir, &traversal).expect_err("reject .. traversal");
        assert_eq!(err_trav.code(), "E-APP-001");

        // Reject directories even if named *.new
        let dir_new = data_dir.join("folder.new");
        fs::create_dir_all(&dir_new).expect("create folder.new");
        let err_dir = remove_temp_file(&data_dir, &dir_new).expect_err("reject dir");
        assert_eq!(err_dir.code(), "E-APP-001");
        assert!(dir_new.exists());
    }
}
