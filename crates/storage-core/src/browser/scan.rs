//! S10 Browser Scanner (`browser_scan`)

use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

use super::allowlist::{
    contains_forbidden_user_data_segment, is_allowed_rel_path, CHROMIUM_ALLOWED_REL_PATHS,
    FIREFOX_ALLOWED_REL_PATHS,
};
use super::paths::BrowserPaths;
use super::running::browser_running;
use super::{BrowserDirInfo, BrowserError, BrowserFamily, BrowserInfo, BrowserProfileInfo};
use crate::db::GlobalDb;

/// Candidate root directories for each browser family
struct BrowserRootCandidate {
    family: BrowserFamily,
    display_name: &'static str,
    rel_from_local: Option<&'static str>,
    rel_from_roaming: Option<&'static str>,
}

const BROWSER_ROOTS: &[BrowserRootCandidate] = &[
    // Chrome
    BrowserRootCandidate {
        family: BrowserFamily::Chrome,
        display_name: "Google Chrome",
        rel_from_local: Some("Google/Chrome/User Data"),
        rel_from_roaming: None,
    },
    BrowserRootCandidate {
        family: BrowserFamily::Chrome,
        display_name: "Google Chrome Beta",
        rel_from_local: Some("Google/Chrome Beta/User Data"),
        rel_from_roaming: None,
    },
    BrowserRootCandidate {
        family: BrowserFamily::Chrome,
        display_name: "Google Chrome Canary",
        rel_from_local: Some("Google/Chrome SxS/User Data"),
        rel_from_roaming: None,
    },
    // Edge
    BrowserRootCandidate {
        family: BrowserFamily::Edge,
        display_name: "Microsoft Edge",
        rel_from_local: Some("Microsoft/Edge/User Data"),
        rel_from_roaming: None,
    },
    BrowserRootCandidate {
        family: BrowserFamily::Edge,
        display_name: "Microsoft Edge Beta",
        rel_from_local: Some("Microsoft/Edge Beta/User Data"),
        rel_from_roaming: None,
    },
    BrowserRootCandidate {
        family: BrowserFamily::Edge,
        display_name: "Microsoft Edge Dev",
        rel_from_local: Some("Microsoft/Edge Dev/User Data"),
        rel_from_roaming: None,
    },
    // Brave
    BrowserRootCandidate {
        family: BrowserFamily::Brave,
        display_name: "Brave Browser",
        rel_from_local: Some("BraveSoftware/Brave-Browser/User Data"),
        rel_from_roaming: None,
    },
    // Firefox
    BrowserRootCandidate {
        family: BrowserFamily::Firefox,
        display_name: "Mozilla Firefox",
        rel_from_local: Some("Mozilla/Firefox/Profiles"),
        rel_from_roaming: Some("Mozilla/Firefox/Profiles"),
    },
];

/// Scan browser installations, profiles, and allowed cache directories
pub fn browser_scan(
    paths: &dyn BrowserPaths,
    _index: Option<&GlobalDb>,
) -> Result<Vec<BrowserInfo>, BrowserError> {
    let local = paths.local_appdata();
    let roaming = paths.roaming_appdata();

    let mut results = Vec::new();

    for candidate in BROWSER_ROOTS {
        let mut root_dirs = Vec::new();
        if let (Some(base), Some(rel)) = (&local, candidate.rel_from_local) {
            let p = base.join(rel);
            if p.is_dir() {
                root_dirs.push(p);
            }
        }
        if let (Some(base), Some(rel)) = (&roaming, candidate.rel_from_roaming) {
            let p = base.join(rel);
            if p.is_dir() && !root_dirs.contains(&p) {
                root_dirs.push(p);
            }
        }

        if root_dirs.is_empty() {
            continue;
        }

        let is_running = browser_running(candidate.family).unwrap_or(false);
        let mut profiles = Vec::new();
        let mut total_browser_bytes = 0u64;
        let mut total_browser_indexeddb_bytes = 0u64;

        for root in root_dirs {
            let detected_profiles = detect_profiles(candidate.family, &root);
            for profile_path in detected_profiles {
                let profile_info = scan_profile(candidate.family, &profile_path);
                total_browser_bytes += profile_info.bytes;
                total_browser_indexeddb_bytes += profile_info.indexeddb_bytes;
                profiles.push(profile_info);
            }
        }

        if !profiles.is_empty() {
            results.push(BrowserInfo {
                family: candidate.family,
                name: candidate.display_name.to_string(),
                running: is_running,
                profiles,
                bytes: total_browser_bytes,
                indexeddb_bytes: total_browser_indexeddb_bytes,
            });
        }
    }

    Ok(results)
}

/// Detect valid profile directories within a browser root
fn detect_profiles(family: BrowserFamily, root: &Path) -> Vec<PathBuf> {
    let mut profiles = Vec::new();
    let entries = match fs::read_dir(root) {
        Ok(e) => e,
        Err(_) => return profiles,
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }

        match family {
            BrowserFamily::Chrome | BrowserFamily::Edge | BrowserFamily::Brave => {
                // Must have `Preferences` file to be recognized as a valid Chromium profile
                let pref_file = path.join("Preferences");
                if pref_file.is_file() {
                    profiles.push(path);
                }
            }
            BrowserFamily::Firefox => {
                // Firefox profiles are subdirectories in Profiles
                profiles.push(path);
            }
        }
    }

    profiles.sort();
    profiles
}

/// Scan a single profile for allowed cache directories and IndexedDB size
fn scan_profile(family: BrowserFamily, profile_path: &Path) -> BrowserProfileInfo {
    let profile_name = profile_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "Unknown".to_string());

    let allowed_rels = match family {
        BrowserFamily::Chrome | BrowserFamily::Edge | BrowserFamily::Brave => {
            CHROMIUM_ALLOWED_REL_PATHS
        }
        BrowserFamily::Firefox => FIREFOX_ALLOWED_REL_PATHS,
    };

    let mut dirs = Vec::new();
    let mut profile_bytes = 0u64;

    for &rel in allowed_rels {
        if !is_allowed_rel_path(family, rel) {
            continue;
        }
        let target = profile_path.join(rel);
        if contains_forbidden_user_data_segment(&target) {
            continue;
        }

        if target.is_dir() {
            // Check if reparse point (symlink/junction) - do not cross
            if is_symlink_or_reparse(&target) {
                continue;
            }

            let (bytes, files) = measure_directory_shallow(&target);
            if files > 0 || bytes > 0 {
                profile_bytes += bytes;
                dirs.push(BrowserDirInfo {
                    rel_path: rel.to_string(),
                    bytes,
                    files,
                });
            }
        }
    }

    // Measure IndexedDB purely for reporting
    let indexeddb_path = profile_path.join("IndexedDB");
    let indexeddb_bytes = if indexeddb_path.is_dir() && !is_symlink_or_reparse(&indexeddb_path) {
        let (bytes, _) = measure_directory_shallow(&indexeddb_path);
        bytes
    } else {
        0
    };

    BrowserProfileInfo {
        name: profile_name,
        path: profile_path.to_path_buf(),
        dirs,
        bytes: profile_bytes,
        indexeddb_bytes,
    }
}

/// Measure total size and file count of a directory without following symlinks
fn measure_directory_shallow(dir: &Path) -> (u64, u64) {
    let mut total_bytes = 0u64;
    let mut total_files = 0u64;

    for entry in WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
    {
        if entry.file_type().is_file() {
            if let Ok(meta) = entry.metadata() {
                total_bytes += meta.len();
                total_files += 1;
            }
        }
    }

    (total_bytes, total_files)
}

/// Check if a path is a symlink or reparse point
fn is_symlink_or_reparse(path: &Path) -> bool {
    if let Ok(meta) = fs::symlink_metadata(path) {
        meta.file_type().is_symlink()
    } else {
        false
    }
}
