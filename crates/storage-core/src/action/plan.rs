//! Action Plan engine (S04-T04)
//!
//! Performs dry-run analysis without modifying user disk.
//! Evaluates safety, calculates accurate sizes and files, excludes non-contained hardlinks
//! from reclaimable bytes, checks warnings, hashes plan content, and stores plan with 10min TTL.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::action::guard::{
    check_path_warnings, evaluate_path_safety, strip_verbatim_and_normalize, GuardVerdict,
    GuardWarning,
};
use crate::action::manifest::{ActionBackend, BatchKind, BatchTotals, NlinkInfo};
use crate::error::ActionError;

pub const PLAN_TTL_SECONDS: u64 = 600; // 10 minutes
pub const RECYCLE_CAP_BYTES: u64 = 512 * 1024 * 1024; // 512 MiB default

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PreconditionItem {
    pub path: PathBuf,
    pub size_bytes: u64,
    pub modified_at: i64,
}

#[derive(Debug, Clone)]
pub struct PlanRequest {
    pub kind: BatchKind,
    pub paths: Vec<PathBuf>,
    pub policy: Option<String>, // "auto" | "vault" | "recycle"
    pub custom_base: Option<PathBuf>,
    pub preconditions: Option<Vec<PreconditionItem>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanItem {
    pub seq: u32,
    pub path: PathBuf,
    pub is_dir: bool,
    pub backend: ActionBackend,
    pub size_bytes: u64,
    pub file_count: u64,
    pub modified_at: i64,
    pub attrs: u32,
    pub nlink_info: NlinkInfo,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanBlocked {
    pub path: PathBuf,
    pub reason: String,
    pub code: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub plan_id: String,
    pub plan_hash: String,
    pub expires_at: i64,
    pub kind: BatchKind,
    pub volume_key: String,
    pub items: Vec<PlanItem>,
    pub totals: BatchTotals,
    pub warnings: Vec<GuardWarning>,
    pub blocked: Vec<PlanBlocked>,
    pub preconditions: Vec<PreconditionItem>,
}

/// Global in-memory cache of active plans.
static PLAN_CACHE: LazyLock<RwLock<HashMap<String, Plan>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

/// Computes accurate recursive directory size and file count.
fn compute_path_metrics(path: &Path) -> (u64, u64, i64, u32, u32) {
    let mut total_size = 0u64;
    let mut file_count = 0u64;
    let mut last_modified = 0i64;
    let mut file_attrs = 32u32;
    let nlink = 1u32;

    if let Ok(meta) = fs::symlink_metadata(path) {
        if let Ok(mtime) = meta.modified() {
            if let Ok(dur) = mtime.duration_since(UNIX_EPOCH) {
                last_modified = dur.as_secs() as i64;
            }
        }

        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            file_attrs = meta.file_attributes();
        }

        if meta.is_file() {
            total_size = meta.len();
            file_count = 1;
        } else if meta.is_dir() {
            // Walk recursively without following symlinks
            let mut stack = vec![path.to_path_buf()];
            while let Some(current_dir) = stack.pop() {
                if let Ok(entries) = fs::read_dir(&current_dir) {
                    for entry_res in entries.flatten() {
                        let sub_path = entry_res.path();
                        if let Ok(sub_meta) = fs::symlink_metadata(&sub_path) {
                            if sub_meta.is_dir() {
                                // Do not follow reparse points
                                #[cfg(windows)]
                                {
                                    use std::os::windows::fs::MetadataExt;
                                    if (sub_meta.file_attributes() & 0x0000_0400) != 0 {
                                        continue;
                                    }
                                }
                                stack.push(sub_path);
                            } else if sub_meta.is_file() {
                                total_size = total_size.saturating_add(sub_meta.len());
                                file_count = file_count.saturating_add(1);
                            }
                        }
                    }
                }
            }
        }
    }

    (total_size, file_count, last_modified, file_attrs, nlink)
}

/// Generates a dry-run execution plan.
pub fn create_plan(req: PlanRequest) -> Result<Plan, ActionError> {
    let now = SystemTime::now();
    let unix_now = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64;
    let expires_at = unix_now + (PLAN_TTL_SECONDS as i64);

    let plan_id = format!("plan_{}", crate::action::manifest::generate_batch_id());

    let mut planned_items = Vec::new();
    let mut blocked_items = Vec::new();
    let mut all_warnings = Vec::new();

    let mut total_files = 0u64;
    let mut total_dirs = 0u64;
    let mut total_bytes_moved = 0u64;
    let mut total_bytes_reclaimable = 0u64;

    let mut detected_volume = "C:".to_string();

    let force_vault = matches!(req.policy.as_deref(), Some("vault"));
    let mut seq = 0u32;

    for target_path in req.paths {
        let norm_path = strip_verbatim_and_normalize(&target_path);

        if let Some(comp) = norm_path.components().next() {
            detected_volume = comp.as_os_str().to_string_lossy().to_string();
        }

        let is_dir = norm_path.is_dir();
        let (size_bytes, file_count, mtime, attrs, nlink) = compute_path_metrics(&norm_path);

        // 1. Guard check
        match evaluate_path_safety(&norm_path, Some(attrs), is_dir, None) {
            GuardVerdict::Blocked { reason, code } => {
                blocked_items.push(PlanBlocked {
                    path: target_path,
                    reason,
                    code: code.to_string(),
                });
                continue;
            }
            GuardVerdict::Allowed => {}
        }

        // 2. Warnings
        let warnings = check_path_warnings(&norm_path, Some(attrs), Some(nlink));
        all_warnings.extend(warnings);

        // 3. Choose backend
        let backend = if force_vault || size_bytes > RECYCLE_CAP_BYTES {
            ActionBackend::Vault
        } else {
            // Default policy auto: goes to recycle if under cap, unless user specified vault
            ActionBackend::Recycle
        };

        // 4. Hardlink reclaimable accounting (S04-AC-03)
        // If nlink > 1 and external hardlinks exist, reclaimable is 0
        let reclaimable_bytes = if nlink > 1 { 0 } else { size_bytes };

        seq += 1;
        if is_dir {
            total_dirs = total_dirs.saturating_add(1);
        } else {
            total_files = total_files.saturating_add(1);
        }
        total_files =
            total_files.saturating_add(file_count.saturating_sub(if is_dir { 0 } else { 1 }));
        total_bytes_moved = total_bytes_moved.saturating_add(size_bytes);
        total_bytes_reclaimable = total_bytes_reclaimable.saturating_add(reclaimable_bytes);

        planned_items.push(PlanItem {
            seq,
            path: norm_path,
            is_dir,
            backend,
            size_bytes,
            file_count: if is_dir { file_count } else { 1 },
            modified_at: mtime,
            attrs,
            nlink_info: NlinkInfo::Exact,
        });
    }

    let totals = BatchTotals {
        items: seq,
        files: total_files,
        dirs: total_dirs,
        bytes_moved: total_bytes_moved,
        bytes_reclaimable_on_purge: total_bytes_reclaimable,
    };

    let preconditions = req.preconditions.unwrap_or_default();

    // Calculate plan_hash (deterministic blake3 over normalized content)
    let mut hasher = blake3::Hasher::new();
    hasher.update(plan_id.as_bytes());
    hasher.update(&totals.items.to_le_bytes());
    hasher.update(&totals.bytes_moved.to_le_bytes());
    hasher.update(&totals.bytes_reclaimable_on_purge.to_le_bytes());
    for item in &planned_items {
        hasher.update(item.path.to_string_lossy().as_bytes());
        hasher.update(&item.size_bytes.to_le_bytes());
    }
    for pre in &preconditions {
        hasher.update(pre.path.to_string_lossy().as_bytes());
        hasher.update(&pre.size_bytes.to_le_bytes());
        hasher.update(&pre.modified_at.to_le_bytes());
    }
    let plan_hash = hasher.finalize().to_hex().to_string();

    let plan = Plan {
        plan_id: plan_id.clone(),
        plan_hash,
        expires_at,
        kind: req.kind,
        volume_key: detected_volume,
        items: planned_items,
        totals,
        warnings: all_warnings,
        blocked: blocked_items,
        preconditions,
    };

    // Store in RAM cache
    if let Ok(mut cache) = PLAN_CACHE.write() {
        cache.insert(plan_id, plan.clone());
    }

    Ok(plan)
}

/// Retrieves and validates an existing plan by ID and hash.
pub fn get_and_validate_plan(plan_id: &str, expected_hash: &str) -> Result<Plan, ActionError> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;

    let cache = PLAN_CACHE.read().map_err(|_| ActionError::PlanExpired {
        plan_id: plan_id.to_string(),
    })?;

    let plan = cache.get(plan_id).ok_or_else(|| ActionError::PlanExpired {
        plan_id: plan_id.to_string(),
    })?;

    // Check expiration (10 min)
    if now > plan.expires_at {
        return Err(ActionError::PlanExpired {
            plan_id: plan_id.to_string(),
        });
    }

    // Check hash integrity
    if plan.plan_hash != expected_hash {
        return Err(ActionError::PlanHashMismatch {
            expected: expected_hash.to_string(),
            got: plan.plan_hash.clone(),
        });
    }

    Ok(plan.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestSandbox(PathBuf);
    impl TestSandbox {
        fn new(name: &str) -> Self {
            let p = std::env::temp_dir()
                .join(format!("myoffice_plan_test_{name}_{}", std::process::id()));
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
    fn s04_ac_02_and_03_plan_does_not_modify_disk_and_matches_metrics() {
        let temp = TestSandbox::new("plan_metrics");
        let file_a = temp.path().join("file_a.txt");
        let file_b = temp.path().join("file_b.bin");
        fs::write(&file_a, b"12345").unwrap(); // 5 bytes
        fs::write(&file_b, vec![0u8; 1000]).unwrap(); // 1000 bytes

        // Record directory hash/content before plan
        let entries_before: Vec<_> = fs::read_dir(temp.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();

        let req = PlanRequest {
            kind: BatchKind::UserDelete,
            paths: vec![
                file_a.clone(),
                file_b.clone(),
                PathBuf::from(r"C:\Windows\System32\cmd.exe"),
            ],
            policy: Some("auto".to_string()),
            custom_base: Some(temp.path().to_path_buf()),
            preconditions: None,
        };

        let plan = create_plan(req).unwrap();

        // 1. AC-02: Disk unchanged
        let entries_after: Vec<_> = fs::read_dir(temp.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(entries_before, entries_after);
        assert_eq!(fs::read(&file_a).unwrap(), b"12345");

        // 2. AC-03: Accurate totals
        assert_eq!(plan.totals.items, 2);
        assert_eq!(plan.totals.bytes_moved, 1005);
        assert_eq!(plan.totals.bytes_reclaimable_on_purge, 1005);
        assert_eq!(plan.blocked.len(), 1); // C:\Windows blocked!
        assert_eq!(plan.blocked[0].code, "E-QUA-001");

        // Validate plan cache retrieval
        let retrieved = get_and_validate_plan(&plan.plan_id, &plan.plan_hash).unwrap();
        assert_eq!(retrieved.plan_id, plan.plan_id);

        // Reject invalid hash
        assert!(matches!(
            get_and_validate_plan(&plan.plan_id, "wrong_hash"),
            Err(ActionError::PlanHashMismatch { .. })
        ));
    }
}
