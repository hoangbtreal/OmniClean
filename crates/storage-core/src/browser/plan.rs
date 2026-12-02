//! S10 Browser Plan creation (`browser_make_plan`)
//!
//! Enforces:
//! 1. No browser in the selected family is currently running.
//! 2. All target paths strictly adhere to the explicit Allowlist.
//! 3. No paths match forbidden user data.
//! 4. Target directories currently exist.
//! 5. Creates S04 Plan with `kind = Other`, `policy = "vault"`, and `Preferences` preconditions.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use super::allowlist::{contains_forbidden_user_data_segment, is_allowed_rel_path};
use super::paths::BrowserPaths;
use super::running::browser_running;
use super::{BrowserError, BrowserFamily, BrowserSelection, CleanMode};
use crate::action::manifest::BatchKind;
use crate::action::plan::{create_plan, Plan, PlanRequest, PreconditionItem};

/// Create an S04 Action Plan for selected browser cache directories
pub fn browser_make_plan(
    paths: &dyn BrowserPaths,
    selection: &[BrowserSelection],
    _mode: CleanMode,
) -> Result<Plan, BrowserError> {
    let local = paths.local_appdata();
    let roaming = paths.roaming_appdata();

    let mut target_paths = Vec::new();
    let mut preconditions = Vec::new();
    let mut checked_profiles = Vec::new();

    for sel in selection {
        // Invariant 1: Browser must NOT be running
        if browser_running(sel.family)? {
            return Err(BrowserError::ProcessRunning(sel.family));
        }

        // Resolve profile directory
        let profile_dir = resolve_profile_dir(
            paths,
            sel.family,
            &sel.profile,
            local.as_deref(),
            roaming.as_deref(),
        )
        .ok_or_else(|| BrowserError::InvalidProfile(PathBuf::from(&sel.profile)))?;

        if !profile_dir.is_dir() {
            return Err(BrowserError::InvalidProfile(profile_dir));
        }

        // For Chromium, ensure Preferences file exists and add to preconditions
        if matches!(
            sel.family,
            BrowserFamily::Chrome | BrowserFamily::Edge | BrowserFamily::Brave
        ) {
            let pref_path = profile_dir.join("Preferences");
            if !pref_path.is_file() {
                return Err(BrowserError::InvalidProfile(profile_dir));
            }

            if !checked_profiles.contains(&profile_dir) {
                if let Ok(meta) = fs::metadata(&pref_path) {
                    let mtime = meta
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or(0);

                    preconditions.push(PreconditionItem {
                        path: pref_path,
                        size_bytes: meta.len(),
                        modified_at: mtime,
                    });
                }
                checked_profiles.push(profile_dir.clone());
            }
        }

        // Validate each requested relative path
        for rel in &sel.rel_paths {
            // Invariant 2: Explicit Allowlist
            if !is_allowed_rel_path(sel.family, rel) {
                return Err(BrowserError::DisallowedPath(profile_dir.join(rel)));
            }

            let full_path = profile_dir.join(rel);

            // Invariant 3: Zero user data
            if contains_forbidden_user_data_segment(&full_path) {
                return Err(BrowserError::DisallowedPath(full_path));
            }

            // Invariant 4: Directory must exist right now
            if !full_path.is_dir() {
                return Err(BrowserError::SelectionExpired(full_path));
            }

            if !target_paths.contains(&full_path) {
                target_paths.push(full_path);
            }
        }
    }

    if target_paths.is_empty() {
        return Err(BrowserError::SelectionExpired(PathBuf::from(
            "empty selection",
        )));
    }

    let req = PlanRequest {
        kind: BatchKind::Other,
        paths: target_paths,
        policy: Some("vault".to_string()),
        custom_base: None,
        preconditions: if preconditions.is_empty() {
            None
        } else {
            Some(preconditions)
        },
    };

    let plan = create_plan(req)?;
    Ok(plan)
}

/// Resolve profile directory from profile name or path
fn resolve_profile_dir(
    _paths: &dyn BrowserPaths,
    family: BrowserFamily,
    profile_ident: &str,
    local: Option<&Path>,
    roaming: Option<&Path>,
) -> Option<PathBuf> {
    // If ident is already an existing path, check it
    let p = PathBuf::from(profile_ident);
    if p.is_dir() {
        return Some(p);
    }

    // Try finding within standard roots
    let candidate_roots = match family {
        BrowserFamily::Chrome => vec![
            local?.join("Google/Chrome/User Data"),
            local?.join("Google/Chrome Beta/User Data"),
            local?.join("Google/Chrome SxS/User Data"),
        ],
        BrowserFamily::Edge => vec![
            local?.join("Microsoft/Edge/User Data"),
            local?.join("Microsoft/Edge Beta/User Data"),
            local?.join("Microsoft/Edge Dev/User Data"),
        ],
        BrowserFamily::Brave => vec![local?.join("BraveSoftware/Brave-Browser/User Data")],
        BrowserFamily::Firefox => {
            let mut list = Vec::new();
            if let Some(l) = local {
                list.push(l.join("Mozilla/Firefox/Profiles"));
            }
            if let Some(r) = roaming {
                list.push(r.join("Mozilla/Firefox/Profiles"));
            }
            list
        }
    };

    for root in candidate_roots {
        let candidate = root.join(profile_ident);
        if candidate.is_dir() {
            return Some(candidate);
        }
    }

    None
}
