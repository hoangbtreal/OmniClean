//! S06 DevClean scanning engine: Candidate discovery, inactivity calculation, and session management.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{OnceLock, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection};

use crate::action::guard::{evaluate_path_safety, GuardVerdict};
use crate::error::DevError;
use crate::scan::CancelToken;

use super::git::{check_git_status, has_tracked_files};
use super::guards::{
    detect_release_artifacts, dir_size_no_reparse, find_protected_inside, is_reparse_point,
};
use super::rules::{
    classify_artifact_level, detect_lockfile_info, find_rule_for_target, is_name_in_gitignore,
    ECOSYSTEM_RULES,
};
use super::{
    DevArtifact, DevConfidence, DevGitState, DevOptions, DevProgress, DevProject, DevRunSummary,
    DevSort,
};

static NEXT_RUN_ID: AtomicI64 = AtomicI64::new(1);

type ProjectMapEntry = (
    String,
    String,
    Vec<String>,
    Vec<(DirCandidate, &'static super::rules::RuleDefinition)>,
);

pub(crate) fn get_dev_runs() -> &'static RwLock<HashMap<i64, Vec<DevProject>>> {
    static RUNS: OnceLock<RwLock<HashMap<i64, Vec<DevProject>>>> = OnceLock::new();
    RUNS.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Normalizes path separators to standard backslashes on Windows for consistent matching.
fn normalize_path_str(p: &str) -> String {
    p.replace('/', "\\")
}

/// Helper struct for candidate directory info from SQLite `dir` table.
#[derive(Debug, Clone)]
struct DirCandidate {
    id: i64,
    parent_id: i64,
    name: String,
    path: String,
    total_size: u64,
    total_files: u64,
}

pub fn allocate_run_id() -> i64 {
    NEXT_RUN_ID.fetch_add(1, Ordering::Relaxed)
}

pub fn devclean_scan(
    volume_key: &str,
    opts: DevOptions,
    cancel: &CancelToken,
    on_progress: &dyn Fn(DevProgress),
) -> Result<DevRunSummary, DevError> {
    let run_id = allocate_run_id();
    devclean_scan_with_run_id(run_id, volume_key, opts, cancel, on_progress)
}

pub fn devclean_scan_with_run_id(
    run_id: i64,
    volume_key: &str,
    opts: DevOptions,
    cancel: &CancelToken,
    on_progress: &dyn Fn(DevProgress),
) -> Result<DevRunSummary, DevError> {
    let data_dir = crate::appdata::data_dir();
    devclean_scan_internal_with_run_id(run_id, &data_dir, volume_key, opts, cancel, on_progress)
}

pub fn devclean_scan_internal(
    data_dir: &Path,
    volume_key: &str,
    opts: DevOptions,
    cancel: &CancelToken,
    on_progress: &dyn Fn(DevProgress),
) -> Result<DevRunSummary, DevError> {
    let run_id = allocate_run_id();
    devclean_scan_internal_with_run_id(run_id, data_dir, volume_key, opts, cancel, on_progress)
}

pub fn devclean_scan_internal_with_run_id(
    run_id: i64,
    data_dir: &Path,
    volume_key: &str,
    opts: DevOptions,
    cancel: &CancelToken,
    on_progress: &dyn Fn(DevProgress),
) -> Result<DevRunSummary, DevError> {
    let norm_key = crate::db::normalize_volume_key(volume_key)
        .map_err(|e| DevError::Internal(format!("Invalid volume key: {}", e)))?;

    let global_db = crate::open_global(data_dir).map_err(|e| DevError::NoCompleteIndex {
        volume_key: norm_key.clone(),
        detail: format!("Failed to open global.db: {}", e),
    })?;

    let rec = global_db
        .get_volume(&norm_key)
        .map_err(|e| DevError::NoCompleteIndex {
            volume_key: norm_key.clone(),
            detail: e.to_string(),
        })?;

    let Some(rec) = rec else {
        return Err(DevError::NoCompleteIndex {
            volume_key: norm_key.clone(),
            detail: format!("Volume {} has not been indexed", norm_key),
        });
    };

    if rec.scan_state != "complete" {
        return Err(DevError::NoCompleteIndex {
            volume_key: norm_key.clone(),
            detail: format!(
                "Index for volume {} is not complete (current state: {})",
                norm_key, rec.scan_state
            ),
        });
    }

    let vol_db_path = data_dir.join(format!("vol_{}.db", rec.id));
    if !vol_db_path.exists() {
        return Err(DevError::NoCompleteIndex {
            volume_key: norm_key.clone(),
            detail: format!("Volume db file {:?} does not exist", vol_db_path),
        });
    }

    let conn = Connection::open(&vol_db_path)?;

    // Phase 1: Discover candidates
    on_progress(DevProgress {
        run_id,
        phase: "discover".to_string(),
        projects_found: 0,
        done: 0,
        total: 100,
    });

    if cancel.is_cancelled() {
        return Err(DevError::Cancelled);
    }

    // Collect all candidate target directory names
    let mut target_names: HashSet<String> = HashSet::new();
    for rule in ECOSYSTEM_RULES {
        if !opts.ecosystems.is_empty() && !opts.ecosystems.contains(&rule.ecosystem.to_string()) {
            continue;
        }
        for td in rule.target_dirs {
            target_names.insert(td.to_lowercase());
        }
    }

    // Query candidate dirs from DB
    let mut stmt = conn.prepare(
        "SELECT id, parent_id, name, path, total_size, total_files 
             FROM dir 
             ORDER BY depth ASC, id ASC",
    )?;

    let mut raw_candidates: Vec<DirCandidate> = Vec::new();
    let mut rows = stmt.query([])?;

    while let Some(row) = rows.next()? {
        let name: String = row.get(2)?;
        if target_names.contains(&name.to_lowercase()) {
            let total_size: i64 = row.get(4).unwrap_or(0);
            let total_files: i64 = row.get(5).unwrap_or(0);
            raw_candidates.push(DirCandidate {
                id: row.get(0)?,
                parent_id: row.get(1)?,
                name,
                path: normalize_path_str(&row.get::<_, String>(3)?),
                total_size: total_size.max(0) as u64,
                total_files: total_files.max(0) as u64,
            });
        }
    }

    if cancel.is_cancelled() {
        return Err(DevError::Cancelled);
    }

    // S06-AC-05: Outermost filtering
    // A directory candidate is dropped if it is nested inside another already-selected candidate
    let mut accepted_candidates: Vec<DirCandidate> = Vec::new();
    for cand in raw_candidates {
        let is_nested = accepted_candidates.iter().any(|existing| {
            let prefix = format!("{}\\", existing.path.trim_end_matches('\\'));
            cand.path.starts_with(&prefix)
        });
        if !is_nested {
            // S04 & Reparse point check
            let p = Path::new(&cand.path);
            if matches!(
                evaluate_path_safety(p, None, true, None),
                GuardVerdict::Blocked { .. }
            ) {
                continue;
            }
            if fs::symlink_metadata(p)
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false)
            {
                continue;
            }
            accepted_candidates.push(cand);
        }
    }

    // Group candidates by project root (parent directory)
    // Map: parent_id -> (project_root_path, marker_file, parent_files, Vec<(DirCandidate, &'static RuleDefinition)>)
    let mut projects_map: HashMap<i64, ProjectMapEntry> = HashMap::new();
    let mut parent_cache: HashMap<i64, (String, Vec<String>)> = HashMap::new();

    for cand in accepted_candidates {
        if cancel.is_cancelled() {
            return Err(DevError::Cancelled);
        }

        // Fetch parent info
        let (parent_path, parent_files) = match parent_cache.get(&cand.parent_id) {
            Some(entry) => entry.clone(),
            None => {
                let p_path: String = match conn.query_row(
                    "SELECT path FROM dir WHERE id = ?1",
                    params![cand.parent_id],
                    |r| r.get::<_, String>(0),
                ) {
                    Ok(p) => normalize_path_str(&p),
                    Err(_) => continue,
                };

                let mut p_files: Vec<String> = Vec::new();
                let mut e_stmt = conn.prepare("SELECT name FROM entry WHERE dir_id = ?1")?;
                let mut e_rows = e_stmt.query(params![cand.parent_id])?;
                while let Some(erow) = e_rows.next()? {
                    p_files.push(erow.get(0)?);
                }

                parent_cache.insert(cand.parent_id, (p_path.clone(), p_files.clone()));
                (p_path, p_files)
            }
        };

        // Match against ecosystem rules
        if let Some((rule, matched_marker)) = find_rule_for_target(&cand.name, &parent_files) {
            let cand_path = Path::new(&cand.path);

            // Special condition: requires_pyvenv_cfg
            if rule.requires_pyvenv_cfg {
                let has_pyvenv_in_db: bool = conn
                    .query_row(
                        "SELECT 1 FROM entry WHERE dir_id = ?1 AND LOWER(name) = 'pyvenv.cfg' LIMIT 1",
                        params![cand.id],
                        |_| Ok(true),
                    )
                    .unwrap_or(false);
                let has_pyvenv_on_disk = cand_path.join("pyvenv.cfg").exists();
                if !has_pyvenv_in_db && !has_pyvenv_on_disk {
                    continue; // Skip: not a valid venv
                }
            }

            // Special condition: requires_gitignore
            if rule.requires_gitignore {
                let parent_dir = Path::new(&parent_path);
                let gitignore_path = parent_dir.join(".gitignore");
                let is_ignored = if gitignore_path.exists() {
                    match fs::read_to_string(&gitignore_path) {
                        Ok(content) => is_name_in_gitignore(&content, &cand.name),
                        Err(_) => false,
                    }
                } else {
                    false
                };
                if !is_ignored {
                    continue; // Skip: build output not in .gitignore
                }
            }

            let entry = projects_map.entry(cand.parent_id).or_insert_with(|| {
                (
                    parent_path.clone(),
                    matched_marker.clone(),
                    parent_files.clone(),
                    Vec::new(),
                )
            });
            entry.3.push((cand, rule));
        }
    }

    on_progress(DevProgress {
        run_id,
        phase: "activity".to_string(),
        projects_found: projects_map.len(),
        done: 0,
        total: projects_map.len(),
    });

    let now_epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    let mut dev_projects: Vec<DevProject> = Vec::new();
    let mut proj_counter: i64 = 1;

    for (_parent_id, (proj_root, marker_file, parent_files, cands)) in projects_map {
        if cancel.is_cancelled() {
            return Err(DevError::Cancelled);
        }

        let proj_root_path = Path::new(&proj_root);

        // Calculate latest activity
        // Query max modified_at from index excluding candidate directories and .git/objects
        let mut max_modified: u64 = 0;

        let root_pattern = format!("{}%", proj_root.trim_end_matches('\\'));
        let git_obj_pattern = format!("{}\\.git\\objects%", proj_root.trim_end_matches('\\'));

        let query_sql = "SELECT COALESCE(MAX(e.modified_at), 0)
                         FROM entry e
                         JOIN dir d ON e.dir_id = d.id
                         WHERE (d.path = ?1 OR d.path LIKE ?2)
                           AND d.path NOT LIKE ?3";

        let db_max_mtime: i64 = conn
            .query_row(
                query_sql,
                params![proj_root, root_pattern, git_obj_pattern],
                |r| r.get(0),
            )
            .unwrap_or(0);
        max_modified = max_modified.max(db_max_mtime.max(0) as u64);

        // Check marker file on disk
        if let Ok(meta) = fs::metadata(proj_root_path.join(&marker_file)) {
            if let Ok(mtime) = meta.modified() {
                if let Ok(dur) = mtime.duration_since(UNIX_EPOCH) {
                    max_modified = max_modified.max(dur.as_secs());
                }
            }
        }

        // Check .git/logs/HEAD on disk
        let git_head_log = proj_root_path.join(".git").join("logs").join("HEAD");
        if let Ok(meta) = fs::metadata(&git_head_log) {
            if let Ok(mtime) = meta.modified() {
                if let Ok(dur) = mtime.duration_since(UNIX_EPOCH) {
                    max_modified = max_modified.max(dur.as_secs());
                }
            }
        }

        let inactive_secs = now_epoch.saturating_sub(max_modified);
        let inactive_days = (inactive_secs / 86400) as u32;

        let primary_ecosystem = cands.first().map(|c| c.1.ecosystem).unwrap_or("unknown");

        let mut artifacts: Vec<DevArtifact> = Vec::new();
        let mut total_bytes: u64 = 0;
        let mut total_files: u64 = 0;

        for (cand, rule) in cands {
            let mut warnings = Vec::new();
            let mut confidence = rule.default_confidence;
            let cand_abs = proj_root_path.join(&cand.name);

            // G02: Skip symlinks / NTFS junctions
            if is_reparse_point(&cand_abs) {
                continue;
            }

            let level = classify_artifact_level(rule.ecosystem, &cand.name);
            let (lock_strength, exact_restore_cmd) = if level == 2 {
                detect_lockfile_info(rule.ecosystem, proj_root_path, &parent_files)
            } else {
                ("n/a", rule.restore_cmd)
            };

            let restore_cmd = if !exact_restore_cmd.is_empty() {
                exact_restore_cmd.to_string()
            } else {
                rule.restore_cmd.to_string()
            };

            // Specific confidence adjustments & warnings (B5 Lockfile Guard)
            if level == 2
                && (rule.ecosystem == "node"
                    || rule.ecosystem == "python"
                    || rule.ecosystem == "rust")
            {
                match lock_strength {
                    "strong" => {
                        confidence = DevConfidence::High;
                    }
                    "weak" => {
                        confidence = DevConfidence::Medium;
                        warnings.push(
                            "Lockfile yếu (chưa ghim đầy đủ phiên bản gián tiếp); cài lại có thể lệch phiên bản"
                                .to_string(),
                        );
                    }
                    "none" => {
                        confidence = DevConfidence::Medium;
                        warnings.push(
                            "Không tìm thấy lockfile; không khuyến nghị tự động đóng băng"
                                .to_string(),
                        );
                    }
                    _ => {}
                }
            }

            // G04: Check if directory contains release artifacts (.exe/.msi/.whl)
            let has_release_artifacts = if level == 2 {
                detect_release_artifacts(rule.ecosystem, &cand_abs)
            } else {
                false
            };
            if has_release_artifacts {
                warnings.push(
                    "Phát hiện tệp thành phẩm (.exe/.msi/.whl/bundle) bên trong — cần sao lưu trước khi xóa"
                        .to_string(),
                );
            }

            // G03: Check if protected files (.env, keys, db, tfstate) exist inside
            if let Some(prot) = find_protected_inside(&cand_abs, 3) {
                warnings.push(format!(
                    "Bị khóa bảo vệ (G03): phát hiện '{}' bên trong",
                    prot
                ));
                confidence = DevConfidence::Low;
            }

            // Fallback for bytes/files if index has 0
            let mut bytes = cand.total_size;
            let mut files = cand.total_files;
            if bytes == 0 && files == 0 {
                let (sum_size, count): (i64, i64) = conn
                    .query_row(
                        "SELECT COALESCE(SUM(size), 0), COUNT(*) FROM entry WHERE dir_id = ?1",
                        params![cand.id],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .unwrap_or((0, 0));
                bytes = sum_size.max(0) as u64;
                files = count.max(0) as u64;
            }

            total_bytes += bytes;
            total_files += files;

            // Rust Level 1: expose `target/debug/incremental` separately for active dev trimming
            if rule.ecosystem == "rust" && cand.name.eq_ignore_ascii_case("target") {
                let inc_rel = "target/debug/incremental";
                let inc_abs = proj_root_path.join(inc_rel);
                if inc_abs.is_dir() && !is_reparse_point(&inc_abs) {
                    let (inc_bytes, inc_files) = dir_size_no_reparse(&inc_abs);
                    if inc_bytes > 0 {
                        artifacts.push(DevArtifact {
                            rel_path: inc_rel.to_string(),
                            bytes: inc_bytes,
                            files: inc_files,
                            confidence: DevConfidence::High,
                            restore_cmd: "Tự động tạo lại khi cargo build".to_string(),
                            warnings: Vec::new(),
                            level: 1,
                            lock_strength: "n/a".to_string(),
                            has_release_artifacts: false,
                        });
                    }
                }
            }

            artifacts.push(DevArtifact {
                rel_path: cand.name,
                bytes,
                files,
                confidence,
                restore_cmd,
                warnings,
                level,
                lock_strength: lock_strength.to_string(),
                has_release_artifacts,
            });
        }

        dev_projects.push(DevProject {
            id: proj_counter,
            root: proj_root,
            ecosystem: primary_ecosystem.to_string(),
            last_activity: max_modified,
            inactive_days,
            git_state: DevGitState::Clean,
            artifacts,
            total_bytes,
            total_files,
            marker_file,
        });

        proj_counter += 1;
    }

    // Phase 3: Git inspection
    on_progress(DevProgress {
        run_id,
        phase: "git".to_string(),
        projects_found: dev_projects.len(),
        done: 0,
        total: dev_projects.len(),
    });

    let mut final_projects: Vec<DevProject> = Vec::new();
    let mut cleanable_count = 0;
    let mut total_reclaimable = 0;

    let proj_total = dev_projects.len();
    for (idx, mut proj) in dev_projects.into_iter().enumerate() {
        if cancel.is_cancelled() {
            return Err(DevError::Cancelled);
        }

        let p_root = Path::new(&proj.root);

        if opts.check_git {
            // Verify project root directory exists on disk
            if !p_root.exists() {
                continue;
            }

            // Retain only artifacts that still exist on physical disk
            proj.artifacts
                .retain(|art| p_root.join(&art.rel_path).exists());

            if proj.artifacts.is_empty() {
                continue;
            }

            proj.total_bytes = proj.artifacts.iter().map(|a| a.bytes).sum();
            proj.total_files = proj.artifacts.iter().map(|a| a.files).sum();

            let gstate = check_git_status(p_root);
            proj.git_state = gstate;

            match gstate {
                DevGitState::NoGit | DevGitState::Timeout => {
                    // Demote confidence by 1 tier
                    for art in &mut proj.artifacts {
                        art.confidence = match art.confidence {
                            DevConfidence::High => DevConfidence::Medium,
                            DevConfidence::Medium | DevConfidence::Low => DevConfidence::Low,
                        };
                    }
                    // Filter out ambiguous names without git
                    proj.artifacts.retain(|art| {
                        let n = art.rel_path.to_lowercase();
                        n == "node_modules"
                            || n == "target"
                            || n == "target/debug/incremental"
                            || n == "__pycache__"
                            || n == ".venv"
                            || n == "venv"
                    });
                }
                DevGitState::Clean | DevGitState::Dirty => {
                    // S06-AC-04: Exclude target folders that have any tracked files
                    proj.artifacts
                        .retain(|art| !has_tracked_files(p_root, &art.rel_path));
                }
            }
        }

        // Recalculate totals after artifact filtering (avoid double-counting target/debug/incremental when target is present)
        let has_full_target = proj
            .artifacts
            .iter()
            .any(|a| a.rel_path.eq_ignore_ascii_case("target"));
        proj.total_bytes = proj
            .artifacts
            .iter()
            .filter(|a| {
                !(has_full_target && a.rel_path.eq_ignore_ascii_case("target/debug/incremental"))
            })
            .map(|a| a.bytes)
            .sum();
        proj.total_files = proj
            .artifacts
            .iter()
            .filter(|a| {
                !(has_full_target && a.rel_path.eq_ignore_ascii_case("target/debug/incremental"))
            })
            .map(|a| a.files)
            .sum();

        if proj.artifacts.is_empty() {
            continue;
        }

        let is_cleanable = !proj.artifacts.is_empty()
            && (opts.include_active
                || (proj.inactive_days >= opts.inactive_days
                    && proj.git_state != DevGitState::Dirty));

        if is_cleanable {
            cleanable_count += 1;
            total_reclaimable += proj.total_bytes;
        }

        final_projects.push(proj);

        on_progress(DevProgress {
            run_id,
            phase: "git".to_string(),
            projects_found: proj_total,
            done: idx + 1,
            total: proj_total,
        });
    }

    // Sort default by total_bytes descending
    final_projects.sort_by_key(|project| std::cmp::Reverse(project.total_bytes));

    let projects_found = final_projects.len();

    // Store in session map
    let mut runs = get_dev_runs().write().map_err(|e| {
        DevError::Internal(format!("Failed to acquire write lock on dev runs: {}", e))
    })?;
    runs.insert(run_id, final_projects);

    on_progress(DevProgress {
        run_id,
        phase: "complete".to_string(),
        projects_found,
        done: projects_found,
        total: projects_found,
    });

    Ok(DevRunSummary {
        run_id,
        volume_key: volume_key.to_string(),
        projects_found,
        cleanable_projects: cleanable_count,
        total_reclaimable_bytes: total_reclaimable,
        state: "complete".to_string(),
    })
}

pub fn devclean_projects(
    run_id: i64,
    page: u32,
    page_size: u32,
    sort: DevSort,
) -> Result<Vec<DevProject>, DevError> {
    let runs = get_dev_runs().read().map_err(|e| {
        DevError::Internal(format!("Failed to acquire read lock on dev runs: {}", e))
    })?;

    let list = runs.get(&run_id).ok_or(DevError::RunNotFound { run_id })?;

    let mut sorted = list.clone();
    match sort {
        DevSort::BytesDesc => sorted.sort_by_key(|project| std::cmp::Reverse(project.total_bytes)),
        DevSort::BytesAsc => sorted.sort_by_key(|project| project.total_bytes),
        DevSort::AgeDesc => sorted.sort_by_key(|project| std::cmp::Reverse(project.inactive_days)),
        DevSort::AgeAsc => sorted.sort_by_key(|project| project.inactive_days),
        DevSort::NameAsc => sorted.sort_by_key(|project| project.root.to_lowercase()),
    }

    let actual_page_size = if page_size == 0 {
        20
    } else {
        page_size as usize
    };
    let start = (page as usize) * actual_page_size;
    if start >= sorted.len() {
        return Ok(Vec::new());
    }
    let end = (start + actual_page_size).min(sorted.len());
    Ok(sorted[start..end].to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[allow(clippy::disallowed_methods)]
    fn remove_test_sandbox(path: &std::path::Path) {
        let _ = fs::remove_dir_all(path);
    }

    fn test_sandbox(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("myoffice_devclean_{}_{}", tag, nanos));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn test_s06_ac_01_02_05_06_devclean_scan_and_projects() {
        let root = test_sandbox("s06_scan");
        let gdb = crate::open_global(&root).expect("open_global");
        let rec = gdb.ensure_volume_record("C:", "ntfs").expect("ensure vol");
        let (new_path, mut conn) = gdb.create_new_volume_db(rec.id).expect("create vol db");

        {
            let tx = conn.transaction().expect("tx");
            // Root
            tx.execute(
                "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags, total_size, total_files)
                 VALUES (1, 0, 'C:', 'C:\\', 0, 1000, 0, 0, 0)",
                [],
            ).unwrap();

            // 1. Node high (with package-lock.json)
            tx.execute(
                "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags, total_size, total_files)
                 VALUES (10, 1, 'node_high', 'C:\\Projects\\node_high', 1, 1000, 0, 0, 0)",
                [],
            ).unwrap();
            tx.execute(
                "INSERT INTO entry (id, dir_id, name, size, created_at, modified_at, ext, kind, flags, state)
                 VALUES (101, 10, 'package.json', 100, 1000, 1000, 'json', 'file', 0, 'live')",
                [],
            ).unwrap();
            tx.execute(
                "INSERT INTO entry (id, dir_id, name, size, created_at, modified_at, ext, kind, flags, state)
                 VALUES (102, 10, 'package-lock.json', 500, 1000, 1000, 'json', 'file', 0, 'live')",
                [],
            ).unwrap();
            tx.execute(
                "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags, total_size, total_files)
                 VALUES (11, 10, 'node_modules', 'C:\\Projects\\node_high\\node_modules', 2, 1000, 0, 50000000, 1200)",
                [],
            ).unwrap();

            // 2. Node mid (without lockfile)
            tx.execute(
                "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags, total_size, total_files)
                 VALUES (20, 1, 'node_mid', 'C:\\Projects\\node_mid', 1, 1000, 0, 0, 0)",
                [],
            ).unwrap();
            tx.execute(
                "INSERT INTO entry (id, dir_id, name, size, created_at, modified_at, ext, kind, flags, state)
                 VALUES (201, 20, 'package.json', 100, 1000, 1000, 'json', 'file', 0, 'live')",
                [],
            ).unwrap();
            tx.execute(
                "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags, total_size, total_files)
                 VALUES (21, 20, 'node_modules', 'C:\\Projects\\node_mid\\node_modules', 2, 1000, 0, 30000000, 800)",
                [],
            ).unwrap();

            // 3. Rust project + nested build dir (Outermost filter test AC-05)
            tx.execute(
                "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags, total_size, total_files)
                 VALUES (30, 1, 'rust_proj', 'C:\\Projects\\rust_proj', 1, 1000, 0, 0, 0)",
                [],
            ).unwrap();
            tx.execute(
                "INSERT INTO entry (id, dir_id, name, size, created_at, modified_at, ext, kind, flags, state)
                 VALUES (301, 30, 'Cargo.toml', 150, 1000, 1000, 'toml', 'file', 0, 'live')",
                [],
            ).unwrap();
            tx.execute(
                "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags, total_size, total_files)
                 VALUES (31, 30, 'target', 'C:\\Projects\\rust_proj\\target', 2, 1000, 0, 100000000, 500)",
                [],
            ).unwrap();
            // Nested build dir inside target
            tx.execute(
                "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags, total_size, total_files)
                 VALUES (32, 31, 'build', 'C:\\Projects\\rust_proj\\target\\build', 3, 1000, 0, 20000000, 100)",
                [],
            ).unwrap();

            // 4. Orphan target folder (no marker file in parent dir - AC-02 negative)
            tx.execute(
                "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags, total_size, total_files)
                 VALUES (40, 1, 'orphan', 'C:\\Projects\\orphan', 1, 1000, 0, 0, 0)",
                [],
            ).unwrap();
            tx.execute(
                "INSERT INTO entry (id, dir_id, name, size, created_at, modified_at, ext, kind, flags, state)
                 VALUES (401, 40, 'notes.txt', 50, 1000, 1000, 'txt', 'file', 0, 'live')",
                [],
            ).unwrap();
            tx.execute(
                "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags, total_size, total_files)
                 VALUES (41, 40, 'target', 'C:\\Projects\\orphan\\target', 2, 1000, 0, 5000000, 50)",
                [],
            ).unwrap();

            // 5. Python valid (.venv with pyvenv.cfg inside)
            tx.execute(
                "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags, total_size, total_files)
                 VALUES (50, 1, 'py_valid', 'C:\\Projects\\py_valid', 1, 1000, 0, 0, 0)",
                [],
            ).unwrap();
            tx.execute(
                "INSERT INTO entry (id, dir_id, name, size, created_at, modified_at, ext, kind, flags, state)
                 VALUES (501, 50, 'requirements.txt', 80, 1000, 1000, 'txt', 'file', 0, 'live')",
                [],
            ).unwrap();
            tx.execute(
                "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags, total_size, total_files)
                 VALUES (51, 50, '.venv', 'C:\\Projects\\py_valid\\.venv', 2, 1000, 0, 20000000, 300)",
                [],
            ).unwrap();
            tx.execute(
                "INSERT INTO entry (id, dir_id, name, size, created_at, modified_at, ext, kind, flags, state)
                 VALUES (511, 51, 'pyvenv.cfg', 40, 1000, 1000, 'cfg', 'file', 0, 'live')",
                [],
            ).unwrap();

            // 6. Python invalid (.venv WITHOUT pyvenv.cfg inside - AC-02 negative)
            tx.execute(
                "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags, total_size, total_files)
                 VALUES (60, 1, 'py_invalid', 'C:\\Projects\\py_invalid', 1, 1000, 0, 0, 0)",
                [],
            ).unwrap();
            tx.execute(
                "INSERT INTO entry (id, dir_id, name, size, created_at, modified_at, ext, kind, flags, state)
                 VALUES (601, 60, 'requirements.txt', 80, 1000, 1000, 'txt', 'file', 0, 'live')",
                [],
            ).unwrap();
            tx.execute(
                "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags, total_size, total_files)
                 VALUES (61, 60, '.venv', 'C:\\Projects\\py_invalid\\.venv', 2, 1000, 0, 10000000, 100)",
                [],
            ).unwrap();

            // 7. Monorepo (Root package.json + packages/sub1 package.json - AC-05)
            tx.execute(
                "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags, total_size, total_files)
                 VALUES (70, 1, 'mono', 'C:\\Projects\\mono', 1, 1000, 0, 0, 0)",
                [],
            ).unwrap();
            tx.execute(
                "INSERT INTO entry (id, dir_id, name, size, created_at, modified_at, ext, kind, flags, state)
                 VALUES (701, 70, 'package.json', 100, 1000, 1000, 'json', 'file', 0, 'live')",
                [],
            ).unwrap();
            tx.execute(
                "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags, total_size, total_files)
                 VALUES (71, 70, 'node_modules', 'C:\\Projects\\mono\\node_modules', 2, 1000, 0, 40000000, 900)",
                [],
            ).unwrap();
            tx.execute(
                "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags, total_size, total_files)
                 VALUES (72, 70, 'sub1', 'C:\\Projects\\mono\\packages\\sub1', 3, 1000, 0, 0, 0)",
                [],
            ).unwrap();
            tx.execute(
                "INSERT INTO entry (id, dir_id, name, size, created_at, modified_at, ext, kind, flags, state)
                 VALUES (721, 72, 'package.json', 100, 1000, 1000, 'json', 'file', 0, 'live')",
                [],
            ).unwrap();
            tx.execute(
                "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags, total_size, total_files)
                 VALUES (73, 72, 'node_modules', 'C:\\Projects\\mono\\packages\\sub1\\node_modules', 4, 1000, 0, 15000000, 400)",
                [],
            ).unwrap();

            tx.commit().unwrap();
        }

        gdb.swap_new_volume_db(&rec, &new_path, conn).expect("swap");
        gdb.set_volume_scan_state("C:", "complete", Some(100))
            .expect("complete");

        let cancel = CancelToken::new();
        let opts = DevOptions {
            inactive_days: 90,
            ecosystems: vec![],
            include_active: true, // test all discovered
            check_git: false,     // synthetic DB without real git disk
        };

        let summary =
            devclean_scan_internal(&root, "C:", opts, &cancel, &|_| {}).expect("scan success");

        // We expect exactly 6 valid projects:
        // 1. node_high
        // 2. node_mid
        // 3. rust_proj
        // 4. py_valid
        // 5. mono (root)
        // 6. mono\\packages\\sub1 (subproject)
        // Rejected: orphan (no marker), py_invalid (no pyvenv.cfg)
        assert_eq!(summary.projects_found, 6, "Expected 6 recognized projects");

        let projects =
            devclean_projects(summary.run_id, 0, 10, DevSort::BytesDesc).expect("fetch projects");
        assert_eq!(projects.len(), 6);

        // Verify sorted by BytesDesc: rust_proj (100MB) must be first!
        assert_eq!(projects[0].root, "C:\\Projects\\rust_proj");
        assert_eq!(projects[0].total_bytes, 100_000_000);
        // Outermost check: rust_proj has ONLY 1 artifact 'target', the nested 'build' was NOT added as candidate
        assert_eq!(projects[0].artifacts.len(), 1);
        assert_eq!(projects[0].artifacts[0].rel_path, "target");

        // Verify node_high has package-lock -> confidence High
        let node_high = projects
            .iter()
            .find(|p| p.root == "C:\\Projects\\node_high")
            .unwrap();
        assert_eq!(node_high.artifacts[0].confidence, DevConfidence::High);

        // Verify node_mid without lockfile -> confidence Medium
        let node_mid = projects
            .iter()
            .find(|p| p.root == "C:\\Projects\\node_mid")
            .unwrap();
        assert_eq!(node_mid.artifacts[0].confidence, DevConfidence::Medium);
        assert!(!node_mid.artifacts[0].warnings.is_empty());

        // Verify monorepo: both root and sub1 exist independently
        assert!(projects.iter().any(|p| p.root == "C:\\Projects\\mono"));
        assert!(projects
            .iter()
            .any(|p| p.root == "C:\\Projects\\mono\\packages\\sub1"));

        // Test pagination: page 0, size 2 -> 2 items; page 1, size 2 -> 2 items; page 3, size 2 -> 0 items
        let page0 = devclean_projects(summary.run_id, 0, 2, DevSort::BytesDesc).unwrap();
        assert_eq!(page0.len(), 2);
        let page1 = devclean_projects(summary.run_id, 1, 2, DevSort::BytesDesc).unwrap();
        assert_eq!(page1.len(), 2);
        assert_ne!(page0[0].root, page1[0].root);

        remove_test_sandbox(&root);
    }

    #[test]
    fn test_s06_ac_03_inactivity_calculation() {
        let root = test_sandbox("s06_inactivity");
        let gdb = crate::open_global(&root).expect("open_global");
        let rec = gdb.ensure_volume_record("C:", "ntfs").expect("ensure vol");
        let (new_path, mut conn) = gdb.create_new_volume_db(rec.id).expect("create vol db");

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let days_10_ago = now - (10 * 86400);
        let days_100_ago = now - (100 * 86400);

        {
            let tx = conn.transaction().expect("tx");
            tx.execute(
                "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags, total_size, total_files)
                 VALUES (1, 0, 'C:', 'C:\\', 0, 1000, 0, 0, 0)",
                [],
            ).unwrap();

            // Project 1: Recent activity (10 days ago) -> should NOT be cleanable when threshold is 90 days
            tx.execute(
                "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags, total_size, total_files)
                 VALUES (10, 1, 'recent_proj', 'C:\\Projects\\recent_proj', 1, ?1, 0, 0, 0)",
                params![days_10_ago as i64],
            ).unwrap();
            tx.execute(
                "INSERT INTO entry (id, dir_id, name, size, created_at, modified_at, ext, kind, flags, state)
                 VALUES (101, 10, 'Cargo.toml', 100, 1000, ?1, 'toml', 'file', 0, 'live')",
                params![days_10_ago as i64],
            ).unwrap();
            tx.execute(
                "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags, total_size, total_files)
                 VALUES (11, 10, 'target', 'C:\\Projects\\recent_proj\\target', 2, 1000, 0, 50000000, 100)",
                [],
            ).unwrap();

            // Project 2: Old activity (100 days ago) -> SHOULD be cleanable when threshold is 90 days
            tx.execute(
                "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags, total_size, total_files)
                 VALUES (20, 1, 'old_proj', 'C:\\Projects\\old_proj', 1, ?1, 0, 0, 0)",
                params![days_100_ago as i64],
            ).unwrap();
            tx.execute(
                "INSERT INTO entry (id, dir_id, name, size, created_at, modified_at, ext, kind, flags, state)
                 VALUES (201, 20, 'Cargo.toml', 100, 1000, ?1, 'toml', 'file', 0, 'live')",
                params![days_100_ago as i64],
            ).unwrap();
            tx.execute(
                "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags, total_size, total_files)
                 VALUES (21, 20, 'target', 'C:\\Projects\\old_proj\\target', 2, 1000, 0, 60000000, 100)",
                [],
            ).unwrap();

            tx.commit().unwrap();
        }

        gdb.swap_new_volume_db(&rec, &new_path, conn).expect("swap");
        gdb.set_volume_scan_state("C:", "complete", Some(100))
            .expect("complete");

        let cancel = CancelToken::new();

        // 1. Scan with include_active: false (Default 90 days inactivity threshold)
        let opts = DevOptions {
            inactive_days: 90,
            ecosystems: vec![],
            include_active: false,
            check_git: false,
        };
        let summary = devclean_scan_internal(&root, "C:", opts, &cancel, &|_| {}).expect("scan");
        assert_eq!(summary.projects_found, 2);
        // Only old_proj is cleanable!
        assert_eq!(summary.cleanable_projects, 1);
        assert_eq!(summary.total_reclaimable_bytes, 60_000_000);

        // 2. Scan with include_active: true
        let opts_active = DevOptions {
            inactive_days: 90,
            ecosystems: vec![],
            include_active: true,
            check_git: false,
        };
        let summary_active =
            devclean_scan_internal(&root, "C:", opts_active, &cancel, &|_| {}).expect("scan");
        assert_eq!(summary_active.cleanable_projects, 2);
        assert_eq!(summary_active.total_reclaimable_bytes, 110_000_000);

        remove_test_sandbox(&root);
    }

    #[test]
    fn test_s06_ac_04_git_safety_and_no_mutation() {
        let repo_dir = test_sandbox("s06_git_safe");

        // Initialize a real Git repository
        let run_cmd = |args: &[&str]| {
            let mut cmd = std::process::Command::new("git");
            cmd.args(args)
                .current_dir(&repo_dir)
                .env("GIT_OPTIONAL_LOCKS", "0");
            let _ = cmd.output();
        };

        run_cmd(&["init"]);
        run_cmd(&["config", "user.name", "DevClean Test"]);
        run_cmd(&["config", "user.email", "test@devclean.local"]);

        // Create Cargo.toml and commit it
        let cargo_toml = repo_dir.join("Cargo.toml");
        fs::write(
            &cargo_toml,
            "[package]\nname = \"git_safe\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        let gitignore = repo_dir.join(".gitignore");
        fs::write(&gitignore, "target/\n").unwrap();

        run_cmd(&["add", "Cargo.toml", ".gitignore"]);
        run_cmd(&["commit", "-m", "Initial commit"]);

        // Create target directory (ignored)
        let target_dir = repo_dir.join("target");
        fs::create_dir_all(&target_dir).unwrap();
        fs::write(target_dir.join("binary.exe"), "dummy binary").unwrap();

        let git_index_path = repo_dir.join(".git").join("index");
        assert!(
            git_index_path.exists(),
            ".git/index must exist after commit"
        );

        let hash_before = blake3::hash(&fs::read(&git_index_path).unwrap());

        // Check git status
        let state = check_git_status(&repo_dir);
        assert_eq!(state, DevGitState::Clean, "Repository should be Clean");

        // Verify index hash was NOT modified
        let hash_after = blake3::hash(&fs::read(&git_index_path).unwrap());
        assert_eq!(
            hash_before, hash_after,
            "GIT_OPTIONAL_LOCKS=0 must preserve .git/index hash"
        );

        // Check has_tracked_files on target (it is ignored, so no tracked files)
        assert!(!has_tracked_files(&repo_dir, "target"));

        // Now track a file inside target and verify it gets detected
        let tracked_file = target_dir.join("tracked.txt");
        fs::write(&tracked_file, "accidentally tracked").unwrap();
        run_cmd(&["add", "-f", "target/tracked.txt"]);

        assert!(
            has_tracked_files(&repo_dir, "target"),
            "target has tracked file now"
        );

        // Repo is now dirty because of staged change
        let dirty_state = check_git_status(&repo_dir);
        assert_eq!(dirty_state, DevGitState::Dirty);

        remove_test_sandbox(&repo_dir);
    }
}
