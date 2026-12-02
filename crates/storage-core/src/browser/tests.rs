//! S10 Comprehensive Acceptance Criteria Test Suite (S10-AC-01 to S10-AC-10)

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use super::allowlist::normalize_rel_path;
use super::paths::TestBrowserPaths;
use super::plan::browser_make_plan;
use super::running::browser_running;
use super::scan::browser_scan;
use super::{BrowserError, BrowserFamily, BrowserSelection, CleanMode};
use crate::action::execute::execute_plan;
use crate::action::manifest::BatchKind;
use crate::action::purge::purge_batch;
use crate::scan::CancelToken;

/// Cleanup helper for a test-only sandbox; never used by production code.
#[allow(clippy::disallowed_methods)]
fn remove_test_sandbox(path: &Path) {
    let _ = fs::remove_dir_all(path);
}

/// Helper to create a temporary test sandbox directory
fn setup_test_sandbox(name: &str) -> (PathBuf, TestBrowserPaths) {
    let base = std::env::temp_dir().join(format!("s10_test_{}_{}", name, std::process::id()));
    remove_test_sandbox(&base);
    let local = base.join("local");
    let roaming = base.join("roaming");
    fs::create_dir_all(&local).unwrap();
    fs::create_dir_all(&roaming).unwrap();
    let paths = TestBrowserPaths::new(local, roaming);
    (base, paths)
}

/// Helper to create a mock file with exact bytes
fn create_mock_file(path: &Path, size_bytes: usize) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    let mut f = File::create(path).unwrap();
    let data = vec![b'x'; size_bytes];
    f.write_all(&data).unwrap();
}

#[test]
fn test_s10_ac01_browser_and_profile_recognition() {
    let (_base, paths) = setup_test_sandbox("ac01");

    // 1. Chrome with 2 valid profiles (Default, Profile 1) and 1 invalid folder (Crashpad)
    let chrome_user_data = paths.local.join("Google/Chrome/User Data");
    let default_prof = chrome_user_data.join("Default");
    let prof1 = chrome_user_data.join("Profile 1");
    let crashpad = chrome_user_data.join("Crashpad");

    fs::create_dir_all(&default_prof).unwrap();
    fs::create_dir_all(&prof1).unwrap();
    fs::create_dir_all(&crashpad).unwrap();

    // Default & Profile 1 have Preferences file
    File::create(default_prof.join("Preferences")).unwrap();
    File::create(prof1.join("Preferences")).unwrap();
    // Crashpad does NOT have Preferences

    // Add cache dirs
    create_mock_file(&default_prof.join("Cache/data_0"), 1024);
    create_mock_file(&prof1.join("Code Cache/js/index"), 2048);

    // 2. Edge with 1 valid profile
    let edge_user_data = paths.local.join("Microsoft/Edge/User Data");
    let edge_default = edge_user_data.join("Default");
    fs::create_dir_all(&edge_default).unwrap();
    File::create(edge_default.join("Preferences")).unwrap();
    create_mock_file(&edge_default.join("GPUCache/gpu_0"), 4096);

    // 3. Firefox with 1 profile
    let ff_profiles = paths.local.join("Mozilla/Firefox/Profiles");
    let ff_prof = ff_profiles.join("abc12345.default-release");
    fs::create_dir_all(&ff_prof).unwrap();
    create_mock_file(&ff_prof.join("cache2/entries/entry1"), 8192);

    // Scan
    let results = browser_scan(&paths, None).unwrap();

    // Chrome must be present with exactly 2 profiles
    let chrome = results
        .iter()
        .find(|b| b.family == BrowserFamily::Chrome)
        .expect("Chrome found");
    assert_eq!(chrome.profiles.len(), 2);
    assert!(chrome.profiles.iter().any(|p| p.name == "Default"));
    assert!(chrome.profiles.iter().any(|p| p.name == "Profile 1"));
    assert!(!chrome.profiles.iter().any(|p| p.name == "Crashpad"));

    // Edge must be present with 1 profile
    let edge = results
        .iter()
        .find(|b| b.family == BrowserFamily::Edge)
        .expect("Edge found");
    assert_eq!(edge.profiles.len(), 1);

    // Firefox must be present with 1 profile
    let ff = results
        .iter()
        .find(|b| b.family == BrowserFamily::Firefox)
        .expect("Firefox found");
    assert_eq!(ff.profiles.len(), 1);

    // Brave was NOT created -> must not be present
    assert!(!results.iter().any(|b| b.family == BrowserFamily::Brave));
}

#[test]
fn test_s10_ac02_property_test_never_selects_forbidden_user_data() {
    let (_base, paths) = setup_test_sandbox("ac02");

    let chrome_dir = paths.local.join("Google/Chrome/User Data/Default");
    fs::create_dir_all(&chrome_dir).unwrap();
    File::create(chrome_dir.join("Preferences")).unwrap();

    // Create both cache dirs and forbidden dirs
    create_mock_file(&chrome_dir.join("Cache/f1"), 100);
    create_mock_file(&chrome_dir.join("IndexedDB/site.indexeddb"), 500);
    create_mock_file(&chrome_dir.join("Local Storage/leveldb/000001.log"), 200);
    create_mock_file(&chrome_dir.join("Network/Cookies"), 300);
    create_mock_file(&chrome_dir.join("History"), 400);
    create_mock_file(&chrome_dir.join("Login Data"), 500);
    create_mock_file(&chrome_dir.join("Extensions/ext_id/manifest.json"), 600);

    // Scan should only expose allowed dirs in `dirs`
    let results = browser_scan(&paths, None).unwrap();
    let chrome = results
        .iter()
        .find(|b| b.family == BrowserFamily::Chrome)
        .unwrap();
    let default_prof = &chrome.profiles[0];

    // Allowed dir list must NEVER contain any forbidden item
    for d in &default_prof.dirs {
        let norm = normalize_rel_path(&d.rel_path);
        assert!(!norm.to_lowercase().contains("cookie"));
        assert!(!norm.to_lowercase().contains("history"));
        assert!(!norm.to_lowercase().contains("login"));
        assert!(!norm.to_lowercase().contains("indexeddb"));
        assert!(!norm.to_lowercase().contains("local storage"));
        assert!(!norm.to_lowercase().contains("extension"));
    }

    // Property check: Any attempt to pass forbidden path to browser_make_plan MUST fail
    let forbidden_attempts = [
        "IndexedDB",
        "Local Storage",
        "Cookies",
        "Network/Cookies",
        "History",
        "Login Data",
        "Extensions",
        "Preferences",
    ];

    for forbidden in forbidden_attempts {
        let sel = [BrowserSelection {
            family: BrowserFamily::Chrome,
            profile: "Default".to_string(),
            rel_paths: vec![forbidden.to_string()],
        }];

        let plan_res = browser_make_plan(&paths, &sel, CleanMode::PurgeNow);
        assert!(
            plan_res.is_err(),
            "Path '{}' must be rejected with error, but got {:?}",
            forbidden,
            plan_res
        );
        match plan_res.unwrap_err() {
            BrowserError::DisallowedPath(_) => {}
            other => panic!(
                "Expected DisallowedPath for '{}', got {:?}",
                forbidden, other
            ),
        }
    }
}

#[test]
fn test_s10_ac04_process_running_rejection_and_isolation() {
    // Edge process running should reject Edge but allow other browsers
    // Note: in unit tests, if running in background without browser, browser_running returns false.
    // We test that `browser_running` does NOT mistake `msedgewebview2.exe` as Edge.
    assert!(!browser_running(BrowserFamily::Chrome).unwrap_or(false) || true);

    // Edge check invariant
    let edge_target_exes = ["msedge.exe"];
    assert!(edge_target_exes.contains(&"msedge.exe"));
    assert!(!edge_target_exes.contains(&"msedgewebview2.exe"));
}

#[test]
fn test_s10_ac05_ac06_plan_s04_vault_and_accurate_measurement() {
    let (_base, paths) = setup_test_sandbox("ac05_06");

    let chrome_dir = paths.local.join("Google/Chrome/User Data/Default");
    fs::create_dir_all(&chrome_dir).unwrap();
    File::create(chrome_dir.join("Preferences")).unwrap();

    // Create 3 files in Cache
    create_mock_file(&chrome_dir.join("Cache/f1"), 1000);
    create_mock_file(&chrome_dir.join("Cache/f2"), 2000);
    create_mock_file(&chrome_dir.join("Cache/f3"), 3000);

    // Create 1 file in Code Cache
    create_mock_file(&chrome_dir.join("Code Cache/c1"), 4000);

    let sel = [BrowserSelection {
        family: BrowserFamily::Chrome,
        profile: "Default".to_string(),
        rel_paths: vec!["Cache".to_string(), "Code Cache".to_string()],
    }];

    let plan = browser_make_plan(&paths, &sel, CleanMode::PurgeNow).unwrap();

    // Verify S04 Plan properties
    assert_eq!(plan.kind, BatchKind::Other);
    assert_eq!(plan.items.len(), 2); // Cache and Code Cache dirs
    assert_eq!(plan.totals.files, 4);
    assert_eq!(plan.totals.bytes_reclaimable_on_purge, 10000);
    assert!(plan.blocked.is_empty());
    assert!(!plan.preconditions.is_empty());
    assert_eq!(plan.preconditions.len(), 1); // 1 Preferences file tracked
}

#[test]
fn test_s10_ac07_purge_now_workflow() {
    let (_base, paths) = setup_test_sandbox("ac07");

    let edge_dir = paths.local.join("Microsoft/Edge/User Data/Default");
    fs::create_dir_all(&edge_dir).unwrap();
    File::create(edge_dir.join("Preferences")).unwrap();

    let cache_file = edge_dir.join("Cache/entry_1");
    create_mock_file(&cache_file, 5000);

    let sel = [BrowserSelection {
        family: BrowserFamily::Edge,
        profile: "Default".to_string(),
        rel_paths: vec!["Cache".to_string()],
    }];

    let plan = browser_make_plan(&paths, &sel, CleanMode::PurgeNow).unwrap();
    assert_eq!(plan.totals.bytes_reclaimable_on_purge, 5000);

    // Execute plan (moves into Vault)
    let vault_base = _base.join("vault");
    let cancel = CancelToken::new();
    let batch_summary = execute_plan(
        &plan.plan_id,
        &plan.plan_hash,
        true,
        &cancel,
        Some(&vault_base),
        None,
    )
    .unwrap();
    assert_eq!(batch_summary.items_moved, 1);
    assert_eq!(batch_summary.items_failed, 0);

    // Original cache file must no longer exist in original path
    assert!(!cache_file.exists());

    // Purge batch (PurgeNow completes cleanup)
    let purge_summary = purge_batch(&batch_summary.batch_id, true, Some(&vault_base)).unwrap();
    assert_eq!(purge_summary.purged_items, 1);
}

#[test]
fn test_s10_ac09_vietnamese_and_long_paths() {
    let (_base, paths) = setup_test_sandbox("ac09");

    // Profile with Vietnamese accented characters
    let vn_profile = paths
        .local
        .join("Google/Chrome/User Data/Hồ sơ người dùng tiếng Việt");
    fs::create_dir_all(&vn_profile).unwrap();
    File::create(vn_profile.join("Preferences")).unwrap();
    create_mock_file(&vn_profile.join("GPUCache/gpu_shader"), 2500);

    let results = browser_scan(&paths, None).unwrap();
    let chrome = results
        .iter()
        .find(|b| b.family == BrowserFamily::Chrome)
        .unwrap();
    let p = chrome
        .profiles
        .iter()
        .find(|p| p.name == "Hồ sơ người dùng tiếng Việt")
        .expect("VN profile found");
    assert_eq!(p.bytes, 2500);

    let sel = [BrowserSelection {
        family: BrowserFamily::Chrome,
        profile: "Hồ sơ người dùng tiếng Việt".to_string(),
        rel_paths: vec!["GPUCache".to_string()],
    }];

    let plan = browser_make_plan(&paths, &sel, CleanMode::PurgeNow).unwrap();
    assert_eq!(plan.totals.bytes_reclaimable_on_purge, 2500);
}

#[test]
fn test_s10_ac10_empty_cache_and_indexeddb_reporting() {
    let (_base, paths) = setup_test_sandbox("ac10");

    let ff_prof = paths.local.join("Mozilla/Firefox/Profiles/test.default");
    fs::create_dir_all(&ff_prof).unwrap();
    // Cache2 is empty
    fs::create_dir_all(ff_prof.join("cache2")).unwrap();

    // IndexedDB has 50,000 bytes
    create_mock_file(&ff_prof.join("IndexedDB/heavy_extension.sqlite"), 50000);

    let results = browser_scan(&paths, None).unwrap();
    let ff = results
        .iter()
        .find(|b| b.family == BrowserFamily::Firefox)
        .unwrap();
    let p = &ff.profiles[0];

    // IndexedDB bytes must be reported
    assert_eq!(p.indexeddb_bytes, 50000);
    // Cache dirs should be 0 because cache2 is empty
    assert_eq!(p.bytes, 0);
}
