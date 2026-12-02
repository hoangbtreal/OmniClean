//! Post-uninstall leftover file scanning and S04 Action Plan integration (`S11-AC-08`, `S11-AC-09`)
//!
//! Strictly enforces:
//! 1. Exact directory name matching (ZERO fuzzy / substring matching).
//! 2. Allowed roots only (`InstallLocation`, `ProgramData`, `LOCALAPPDATA`, `APPDATA`, `Programs`, `ProgramFiles`, `ProgramFiles(x86)`).
//! 3. Dangerous roots never returned as candidates.
//! 4. `AppData` and `ProgramData` candidates are NEVER default-selected and always use `vault` policy.
//! 5. Registry leftovers are strictly read-only listed for viewing, NEVER modified or deleted.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::error::UninstallError;
use super::list::{is_dangerous_root, measure_dir_safe};
use super::provider::{compute_app_id, UninstallRegistryProvider};
use super::run::get_cached_app_metadata;
use super::types::{
    LeftoverCandidate, LeftoverConfidence, LeftoverMode, LeftoverSelection, Leftovers,
    RawUninstallEntry,
};
use crate::action::manifest::BatchKind;
use crate::action::plan::{create_plan, Plan, PlanRequest};
use crate::db::GlobalDb;

/// Allowed root directories for leftover scanning
pub fn allowed_leftover_roots() -> Vec<(&'static str, PathBuf)> {
    let mut roots = Vec::new();
    for (label, env_key) in [
        ("ProgramData", "ProgramData"),
        ("LOCALAPPDATA", "LOCALAPPDATA"),
        ("APPDATA", "APPDATA"),
        ("ProgramFiles", "ProgramFiles"),
        ("ProgramFiles(x86)", "ProgramFiles(x86)"),
    ] {
        if let Ok(val) = std::env::var(env_key) {
            let p = PathBuf::from(val);
            if p.is_dir() {
                roots.push((label, p));
            }
        }
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let prog = PathBuf::from(local).join("Programs");
        if prog.is_dir() {
            roots.push(("LOCALAPPDATA\\Programs", prog));
        }
    }
    roots
}

/// Scan leftovers using explicit root directories (injectable for CI tests)
pub fn leftovers_scan_with_roots(
    reg: &dyn UninstallRegistryProvider,
    app_id: &str,
    roots: &[(&str, PathBuf)],
    cached_override: Option<RawUninstallEntry>,
) -> Result<Leftovers, UninstallError> {
    let entry = cached_override
        .or_else(|| get_cached_app_metadata(app_id))
        .or_else(|| {
            reg.list_uninstall_entries()
                .ok()?
                .into_iter()
                .find(|e| compute_app_id(e.scope, &e.key_name) == app_id)
        })
        .ok_or_else(|| UninstallError::UnparseableCommand {
            detail: format!("Không có thông tin ứng dụng {} để quét tàn dư", app_id),
        })?;

    let app_name_clean = entry.display_name.trim().to_string();
    let app_name_lower = app_name_clean.to_lowercase();
    let pub_clean = entry.publisher.trim().to_string();
    let pub_lower = pub_clean.to_lowercase();

    let clean_loc = entry
        .install_location
        .trim()
        .trim_matches('"')
        .trim_end_matches(['\\', '/'])
        .to_string();

    let install_loc_leaf = if !clean_loc.is_empty() {
        Path::new(&clean_loc)
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
    } else {
        None
    };

    let mut exact_names: HashSet<String> = HashSet::new();
    if !app_name_lower.is_empty() {
        exact_names.insert(app_name_lower.clone());
    }
    if let Some(ref leaf) = install_loc_leaf {
        exact_names.insert(leaf.clone());
    }

    let mut candidates = Vec::new();
    let mut seen_paths: HashSet<String> = HashSet::new();

    // 1. High-confidence candidate: remaining InstallLocation itself
    if !clean_loc.is_empty() {
        let loc_path = PathBuf::from(&clean_loc);
        if loc_path.is_dir() && !is_dangerous_root(&loc_path) {
            let (bytes, files) = measure_dir_safe(&loc_path);
            let norm = loc_path.to_string_lossy().to_lowercase();
            seen_paths.insert(norm);
            candidates.push(LeftoverCandidate {
                path: loc_path.to_string_lossy().to_string(),
                root: "InstallLocation".to_string(),
                confidence: LeftoverConfidence::High,
                bytes,
                files,
                may_contain_user_data: false,
                default_selected: true,
            });
        }
    }

    // 2. Medium-confidence candidates: EXACT directory name matches under allowed roots
    for &(root_label, ref root_path) in roots {
        if !root_path.is_dir() {
            continue;
        }
        let is_user_data_root = root_label.contains("APPDATA")
            || root_label.contains("LOCALAPPDATA")
            || root_label.contains("ProgramData");

        if let Ok(entries) = std::fs::read_dir(root_path) {
            for dir_entry in entries.flatten() {
                let path = dir_entry.path();
                if !path.is_dir() || is_dangerous_root(&path) {
                    continue;
                }
                let dir_name_lower = match path.file_name().and_then(|n| n.to_str()) {
                    Some(n) => n.to_lowercase(),
                    None => continue,
                };

                // Exact match rule 1: `<root>\<DisplayName>` or `<root>\<InstallLocationLeaf>`
                if exact_names.contains(&dir_name_lower) {
                    let norm = path.to_string_lossy().to_lowercase();
                    if seen_paths.insert(norm) {
                        let (bytes, files) = measure_dir_safe(&path);
                        if bytes > 0 || files > 0 {
                            candidates.push(LeftoverCandidate {
                                path: path.to_string_lossy().to_string(),
                                root: root_label.to_string(),
                                confidence: LeftoverConfidence::Medium,
                                bytes,
                                files,
                                may_contain_user_data: is_user_data_root,
                                default_selected: false,
                            });
                        }
                    }
                }

                // Exact match rule 2: `<root>\<Publisher>\<DisplayName>`
                if !pub_lower.is_empty() && dir_name_lower == pub_lower {
                    let nested = path.join(&app_name_clean);
                    if nested.is_dir() && !is_dangerous_root(&nested) {
                        let norm = nested.to_string_lossy().to_lowercase();
                        if seen_paths.insert(norm) {
                            let (bytes, files) = measure_dir_safe(&nested);
                            if bytes > 0 || files > 0 {
                                candidates.push(LeftoverCandidate {
                                    path: nested.to_string_lossy().to_string(),
                                    root: root_label.to_string(),
                                    confidence: LeftoverConfidence::Medium,
                                    bytes,
                                    files,
                                    may_contain_user_data: is_user_data_root,
                                    default_selected: false,
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    // 3. List remaining software keys (strictly read-only for display)
    let registry_remaining = reg
        .list_remaining_software_keys(&app_name_clean, &pub_clean)
        .unwrap_or_default();

    Ok(Leftovers {
        app_id: app_id.to_string(),
        app_name: app_name_clean,
        candidates,
        registry_remaining,
    })
}

/// Scan leftovers after uninstalling an application
pub fn leftovers_scan(
    reg: &dyn UninstallRegistryProvider,
    app_id: &str,
    _index: Option<&GlobalDb>,
) -> Result<Leftovers, UninstallError> {
    let roots = allowed_leftover_roots();
    leftovers_scan_with_roots(reg, app_id, &roots, None)
}

/// Validate a leftover path is strictly inside one of the allowed roots (or an explicit custom test root)
pub fn is_path_within_allowed_roots(path: &Path, allowed_roots: &[(&str, PathBuf)]) -> bool {
    if is_dangerous_root(path) {
        return false;
    }
    let norm_path = path.to_string_lossy().to_lowercase();
    allowed_roots.iter().any(|(_, root)| {
        let r = root
            .to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_lowercase();
        !r.is_empty() && norm_path.starts_with(&format!("{}\\", r))
    })
}

/// Build an S04 Action Plan for selected leftover directories (`S11-AC-09`)
pub fn leftovers_make_plan_with_roots(
    selection: &[LeftoverSelection],
    mode: LeftoverMode,
    allowed_roots: &[(&str, PathBuf)],
    custom_quarantine_base: Option<PathBuf>,
) -> Result<Plan, UninstallError> {
    let mut paths = Vec::new();

    for sel in selection {
        let p = PathBuf::from(&sel.path);
        if is_dangerous_root(&p) {
            return Err(UninstallError::DisallowedLeftoverPath {
                path: sel.path.clone(),
            });
        }
        // Must be inside allowed roots (or marked as InstallLocation which itself must not be dangerous)
        if !sel.is_install_location && !is_path_within_allowed_roots(&p, allowed_roots) {
            return Err(UninstallError::DisallowedLeftoverPath {
                path: sel.path.clone(),
            });
        }
        if mode == LeftoverMode::PurgeInstallDir && !sel.is_install_location {
            return Err(UninstallError::DisallowedLeftoverPath {
                path: format!(
                    "{} (AppData/ProgramData chỉ cho phép đưa vào Kho Cách Ly)",
                    sel.path
                ),
            });
        }
        if p.is_dir() {
            paths.push(p);
        }
    }

    let req = PlanRequest {
        kind: BatchKind::Other,
        paths,
        policy: Some("vault".to_string()),
        custom_base: custom_quarantine_base,
        preconditions: None,
    };

    let plan = create_plan(req)?;
    Ok(plan)
}

/// Create S04 Action Plan for selected leftover paths
pub fn leftovers_make_plan(
    selection: &[LeftoverSelection],
    mode: LeftoverMode,
) -> Result<Plan, UninstallError> {
    let roots = allowed_leftover_roots();
    leftovers_make_plan_with_roots(selection, mode, &roots, None)
}
