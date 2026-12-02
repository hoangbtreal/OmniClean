//! P0 Safety Guards for S06 DevClean (G02 Reparse, G03 Protected Content, G04 Release Artifacts).

use std::fs;
use std::path::Path;

/// Returns true if `path` is a symlink or Windows NTFS reparse point / junction (G02).
pub fn is_reparse_point(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return true;
        }
    }
    false
}

/// Checks if a filename is a protected secret, key, state, or database file (G03).
fn is_protected_filename(name_lower: &str) -> bool {
    if name_lower == ".git"
        || name_lower == ".env"
        || name_lower.starts_with(".env.")
        || name_lower.ends_with(".tfstate")
        || name_lower.contains(".tfstate.")
    {
        return true;
    }

    let protected_exts = [
        ".pfx",
        ".p12",
        ".pem",
        ".key",
        ".jks",
        ".keystore",
        ".snk",
        ".db",
        ".sqlite",
        ".sqlite3",
        ".db3",
        ".mdf",
        ".ldf",
        ".accdb",
    ];
    protected_exts.iter().any(|ext| name_lower.ends_with(ext))
}

/// Deep-scans `dir` (up to `max_depth`, without following reparse points) for protected files/dirs (G03).
/// Returns `Some(relative_path)` on the first protected item found.
pub fn find_protected_inside(dir: &Path, max_depth: usize) -> Option<String> {
    fn walk(base: &Path, cur: &Path, depth: usize, max_depth: usize) -> Option<String> {
        if depth > max_depth || is_reparse_point(cur) {
            return None;
        }
        let entries = fs::read_dir(cur).ok()?;
        for entry in entries.flatten() {
            let p = entry.path();
            if is_reparse_point(&p) {
                continue;
            }
            let name_lower = entry.file_name().to_string_lossy().to_lowercase();
            if is_protected_filename(&name_lower) {
                let rel = p
                    .strip_prefix(base)
                    .unwrap_or(&p)
                    .to_string_lossy()
                    .to_string();
                return Some(rel);
            }
            if let Ok(ft) = entry.file_type() {
                if ft.is_dir() && depth < max_depth {
                    // Skip deep traversal inside node_modules/.pnpm or target/debug/deps for speed,
                    // still checking top levels and .git/.env.
                    if let Some(found) = walk(base, &p, depth + 1, max_depth) {
                        return Some(found);
                    }
                }
            }
        }
        None
    }

    if is_reparse_point(dir) {
        return Some("<reparse-point>".to_string());
    }
    walk(dir, dir, 0, max_depth)
}

/// Detects probable shippable release artifacts inside a build output directory (G04).
pub fn detect_release_artifacts(ecosystem: &str, target_dir: &Path) -> bool {
    if !target_dir.exists() || is_reparse_point(target_dir) {
        return false;
    }

    match ecosystem {
        "rust" => {
            // Check target/release/*.exe or target/release/bundle
            let rel_dir = target_dir.join("release");
            if rel_dir.is_dir() && !is_reparse_point(&rel_dir) {
                if rel_dir.join("bundle").is_dir() {
                    return true;
                }
                if let Ok(entries) = fs::read_dir(&rel_dir) {
                    for e in entries.flatten() {
                        let name = e.file_name().to_string_lossy().to_lowercase();
                        if name.ends_with(".exe") || name.ends_with(".msi") {
                            return true;
                        }
                    }
                }
            }
            false
        }
        "node" => {
            let dir_name = target_dir
                .file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if dir_name == "dist" || dir_name == "build" || dir_name == "out" {
                if let Ok(entries) = fs::read_dir(target_dir) {
                    for e in entries.flatten() {
                        let name = e.file_name().to_string_lossy().to_lowercase();
                        if name.ends_with(".exe")
                            || name.ends_with(".msi")
                            || name.ends_with(".dmg")
                            || name.ends_with(".appimage")
                        {
                            return true;
                        }
                    }
                }
            }
            false
        }
        "python" => {
            let dir_name = target_dir
                .file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if dir_name == "dist" {
                if let Ok(entries) = fs::read_dir(target_dir) {
                    for e in entries.flatten() {
                        let name = e.file_name().to_string_lossy().to_lowercase();
                        if name.ends_with(".whl") || name.ends_with(".tar.gz") {
                            return true;
                        }
                    }
                }
            }
            false
        }
        _ => false,
    }
}

/// Computes directory size & file count without crossing reparse points / junctions (G02).
pub fn dir_size_no_reparse(dir: &Path) -> (u64, u64) {
    if is_reparse_point(dir) {
        return (0, 0);
    }
    let mut bytes = 0u64;
    let mut files = 0u64;
    let Ok(entries) = fs::read_dir(dir) else {
        return (0, 0);
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if is_reparse_point(&p) {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            if meta.is_dir() {
                let (b, f) = dir_size_no_reparse(&p);
                bytes += b;
                files += f;
            } else if meta.is_file() {
                bytes += meta.len();
                files += 1;
            }
        }
    }
    (bytes, files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::disallowed_methods)]
    fn remove_test_sandbox(path: &std::path::Path) {
        let _ = fs::remove_dir_all(path);
    }

    #[test]
    fn g03_blocks_protected_env_and_pfx_inside_build_dir() {
        let base = std::env::temp_dir().join(format!("omniclean_g03_{}", std::process::id()));
        remove_test_sandbox(&base);
        let build_dir = base.join("dist");
        fs::create_dir_all(&build_dir).unwrap();
        fs::write(build_dir.join("app.js"), "console.log(1)").unwrap();
        assert!(find_protected_inside(&build_dir, 4).is_none());

        fs::write(build_dir.join("release.pfx"), "secret").unwrap();
        assert_eq!(
            find_protected_inside(&build_dir, 4).as_deref(),
            Some("release.pfx")
        );
        remove_test_sandbox(&base);
    }

    #[test]
    fn g04_detects_rust_release_exe() {
        let base = std::env::temp_dir().join(format!("omniclean_g04_{}", std::process::id()));
        remove_test_sandbox(&base);
        let target_dir = base.join("target");
        fs::create_dir_all(target_dir.join("release")).unwrap();
        assert!(!detect_release_artifacts("rust", &target_dir));

        fs::write(target_dir.join("release").join("Omniclean.exe"), "MZ").unwrap();
        assert!(detect_release_artifacts("rust", &target_dir));
        remove_test_sandbox(&base);
    }
}
