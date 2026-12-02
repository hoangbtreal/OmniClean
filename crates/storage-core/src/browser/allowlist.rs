//! S10 Allowlist & Exclusion rules for Browser Cache Cleaner

use super::BrowserFamily;
use std::path::Path;

/// Relative subpaths allowed for Chromium-based browsers (Chrome, Edge, Brave)
pub const CHROMIUM_ALLOWED_REL_PATHS: &[&str] = &[
    "Cache",
    "Code Cache",
    "GPUCache",
    "Service Worker/CacheStorage",
    "Service Worker/ScriptCache",
];

/// Relative subpaths allowed for Gecko-based browsers (Firefox)
pub const FIREFOX_ALLOWED_REL_PATHS: &[&str] = &["cache2", "startupCache"];

/// Normalize relative path to use forward slash for consistent checks
pub fn normalize_rel_path(path: &str) -> String {
    path.replace('\\', "/").trim_matches('/').to_string()
}

/// Check if a relative path is in the explicit allowlist for a browser family
pub fn is_allowed_rel_path(family: BrowserFamily, rel_path: &str) -> bool {
    let norm = normalize_rel_path(rel_path);
    let allowed_list = match family {
        BrowserFamily::Chrome | BrowserFamily::Edge | BrowserFamily::Brave => {
            CHROMIUM_ALLOWED_REL_PATHS
        }
        BrowserFamily::Firefox => FIREFOX_ALLOWED_REL_PATHS,
    };

    allowed_list.iter().any(|allowed| {
        let allowed_norm = normalize_rel_path(allowed);
        norm.eq_ignore_ascii_case(&allowed_norm)
    })
}

/// Explicit safety check: verify that a candidate path does NOT touch forbidden user data
pub fn contains_forbidden_user_data_segment(path: &Path) -> bool {
    let s = path.to_string_lossy().to_lowercase();
    s.contains("cookies")
        || s.contains("login data")
        || s.contains("history")
        || s.contains("web data")
        || s.contains("bookmarks")
        || s.contains("sessions")
        || s.contains("local storage")
        || s.contains("session storage")
        || s.contains("extensions")
        || s.contains("sync data")
        || s.contains("preferences")
}
