//! 3-Tier cross-volume duplicate scanning engine.
//!
//! Orchestrates:
//! - Tier 0: SQL size filtering across all selected volumes.
//! - Tier 1: 3-Sample xxh3 hashing run sequentially per volume using each volume's hash cache.
//! - Tier 2: BLAKE3 full hashing run sequentially per volume with hardlink coalescing.
//! - Populates `dupx_group` and `dupx_member` in `dup_cross.db`.

use std::collections::HashMap;
use std::path::Path;

use rayon::prelude::*;
use rusqlite::{params, Connection};

use super::db::{create_dupx_run, record_dupx_volume, update_dupx_run_state};
use super::volume::{DriveKind, VolumeInfo, VolumeProvider};
use super::{DupxOptions, DupxProgress, DupxRunSummary};
use crate::dedupe::{
    compute_3sample_hash, compute_blake3_and_file_id, compute_path_key, current_epoch_secs,
    get_cached_hash, open_file_read_shared, open_hash_db, upsert_full_hash, upsert_partial_hash,
    CURRENT_HASH_VER,
};
use crate::error::DupxError;
use crate::scan::CancelToken;

pub const TIER2_CONFIRM_THRESHOLD_BYTES: u64 = 2 * 1024 * 1024 * 1024; // 2 GiB

#[derive(Debug, Clone)]
pub struct CrossCandidate {
    pub volume_key: String,
    pub path: String,
    pub size: u64,
    pub created_at: u64,
    pub modified_at: u64,
    pub flags: u32,
    pub file_id: u64,
}

#[derive(Debug, Clone)]
pub struct CrossGroup {
    pub group_id: u32,
    pub size: u64,
    pub full_blake3: [u8; 32],
    pub members: Vec<CrossCandidate>,
}

/// Pre-flight validation of requested volumes against the VolumeProvider.
pub fn validate_volumes_for_scan(
    provider: &dyn VolumeProvider,
    volume_keys: &[String],
    include_removable: bool,
) -> Result<Vec<VolumeInfo>, DupxError> {
    if volume_keys.is_empty() {
        return Err(DupxError::Internal(
            "no volumes specified for scan".to_string(),
        ));
    }

    let mut validated = Vec::new();
    for key in volume_keys {
        let info = provider.get_volume_info(key)?;

        if info.drive_kind.is_network() {
            return Err(DupxError::VolumeRejected {
                volume_key: key.clone(),
                detail: "network drives (DRIVE_REMOTE) are strictly rejected".to_string(),
            });
        }

        if info.drive_kind.is_removable() && !include_removable {
            return Err(DupxError::VolumeRejected {
                volume_key: key.clone(),
                detail: "removable volume requires explicit include_removable option".to_string(),
            });
        }

        if !info.has_complete_index {
            return Err(DupxError::IndexNotReady {
                volume_key: key.clone(),
                detail: "volume does not have a complete and valid index ready".to_string(),
            });
        }

        validated.push(info);
    }

    Ok(validated)
}

/// Scans a local directory recursively for mock / testing fixtures.
pub fn collect_candidates_from_dir(
    dir: &Path,
    volume_key: &str,
    min_size: u64,
    exclude: &[String],
) -> Vec<CrossCandidate> {
    let mut candidates = Vec::new();
    let mut dirs_to_visit = vec![dir.to_path_buf()];

    while let Some(current_dir) = dirs_to_visit.pop() {
        let entries = match std::fs::read_dir(&current_dir) {
            Ok(e) => e,
            Err(_) => continue,
        };

        for entry in entries.flatten() {
            let path = entry.path();
            let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");

            // Check exclusion
            if exclude.iter().any(|ex| file_name.eq_ignore_ascii_case(ex)) {
                continue;
            }

            if let Ok(meta) = entry.metadata() {
                if meta.is_dir() {
                    dirs_to_visit.push(path);
                } else if meta.is_file() {
                    let size = meta.len();
                    if size >= min_size && size > 0 {
                        let mtime = meta
                            .modified()
                            .ok()
                            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                            .map(|d| d.as_secs())
                            .unwrap_or(0);
                        let ctime = meta
                            .created()
                            .ok()
                            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                            .map(|d| d.as_secs())
                            .unwrap_or(mtime);

                        candidates.push(CrossCandidate {
                            volume_key: volume_key.to_string(),
                            path: path.to_string_lossy().to_string(),
                            size,
                            created_at: ctime,
                            modified_at: mtime,
                            flags: 0,
                            file_id: 0,
                        });
                    }
                }
            }
        }
    }

    candidates
}

/// Obtains file identity (device, inode/file_id) for hardlink coalescing.
pub fn get_file_identity(path: &Path) -> (u32, u64) {
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::Storage::FileSystem::{
            GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
        };

        if let Ok(file) = open_file_read_shared(path) {
            let raw_handle = file.as_raw_handle();
            let mut info = BY_HANDLE_FILE_INFORMATION::default();
            let ok = unsafe { GetFileInformationByHandle(HANDLE(raw_handle), &mut info) };
            if ok.is_ok() {
                let file_id = ((info.nFileIndexHigh as u64) << 32) | (info.nFileIndexLow as u64);
                return (info.dwVolumeSerialNumber, file_id);
            }
        }
    }

    #[cfg(not(windows))]
    {
        use std::os::unix::fs::MetadataExt;
        if let Ok(meta) = std::fs::metadata(path) {
            return (meta.dev() as u32, meta.ino());
        }
    }

    (0, 0)
}

/// Executes the core cross-volume 3-tier deduplication scan pipeline.
#[allow(clippy::too_many_arguments)]
pub fn execute_cross_dedupe_scan(
    cross_conn: &mut Connection,
    _provider: &dyn VolumeProvider,
    volumes: &[VolumeInfo],
    opts: &DupxOptions,
    volume_candidates: HashMap<String, Vec<CrossCandidate>>,
    hash_db_dir: &Path,
    cancel: &CancelToken,
    on_progress: Option<&dyn Fn(DupxProgress)>,
) -> Result<DupxRunSummary, DupxError> {
    let t0 = std::time::Instant::now();
    let params_json = serde_json::to_string(opts).unwrap_or_else(|_| "{}".to_string());
    let run_id = create_dupx_run(cross_conn, &params_json)?;

    let num_threads = if opts.threads > 0 {
        opts.threads
    } else {
        std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(8)
    };

    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(num_threads)
        .build()
        .map_err(|e| {
            DupxError::Internal(format!(
                "create rayon pool ({} threads): {}",
                num_threads, e
            ))
        })?;

    for v in volumes {
        record_dupx_volume(
            cross_conn,
            run_id,
            &v.volume_key,
            &v.serial,
            match v.drive_kind {
                DriveKind::Fixed => "fixed",
                DriveKind::Removable => "removable",
                DriveKind::Remote => "remote",
                _ => "other",
            },
        )?;
    }

    if cancel.is_cancelled() {
        update_dupx_run_state(cross_conn, run_id, "cancelled", 0)?;
        return Err(DupxError::Cancelled);
    }

    // -------------------------------------------------------------------------
    // Phase 1: Tier 0 Candidate Insertion & SQL Size Filter
    // -------------------------------------------------------------------------
    {
        let tx = cross_conn
            .transaction()
            .map_err(|e| DupxError::Internal(e.to_string()))?;
        {
            let mut stmt = tx
                .prepare_cached(
                    "INSERT OR IGNORE INTO dupx_cand (run_id, volume_key, path, size, created_at, modified_at, flags)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7);",
                )
                .map_err(|e| DupxError::Internal(e.to_string()))?;

            for (vol_key, cands) in &volume_candidates {
                for c in cands {
                    stmt.execute(params![
                        run_id,
                        vol_key,
                        c.path,
                        c.size as i64,
                        c.created_at as i64,
                        c.modified_at as i64,
                        c.flags
                    ])
                    .map_err(|e| DupxError::Internal(e.to_string()))?;
                }
            }
        }
        tx.commit()
            .map_err(|e| DupxError::Internal(e.to_string()))?;

        // Keep only sizes that appear at least twice across all volumes
        cross_conn
            .execute(
                "DELETE FROM dupx_cand
                 WHERE run_id = ?1
                   AND size NOT IN (
                     SELECT size FROM dupx_cand WHERE run_id = ?1 GROUP BY size HAVING count(*) >= 2
                   );",
                params![run_id],
            )
            .map_err(|e| DupxError::Internal(e.to_string()))?;
    }

    if let Some(cb) = on_progress {
        cb(DupxProgress {
            run_id,
            volume: "all".to_string(),
            phase: "tier0".to_string(),
            files_done: 0,
            files_total: 0,
            bytes_done: 0,
            bytes_total: 0,
            elapsed_ms: t0.elapsed().as_millis() as u64,
        });
    }

    if cancel.is_cancelled() {
        update_dupx_run_state(cross_conn, run_id, "cancelled", 0)?;
        return Err(DupxError::Cancelled);
    }

    // Load survived Tier 0 candidates from dupx_cand
    let mut tier0_by_vol: HashMap<String, Vec<CrossCandidate>> = HashMap::new();
    {
        let mut stmt = cross_conn
            .prepare(
                "SELECT volume_key, path, size, created_at, modified_at, flags
                 FROM dupx_cand WHERE run_id = ?1 ORDER BY volume_key, size DESC;",
            )
            .map_err(|e| DupxError::Internal(e.to_string()))?;

        let rows = stmt
            .query_map(params![run_id], |row| {
                Ok(CrossCandidate {
                    volume_key: row.get(0)?,
                    path: row.get(1)?,
                    size: row.get::<_, i64>(2)? as u64,
                    created_at: row.get::<_, i64>(3)? as u64,
                    modified_at: row.get::<_, i64>(4)? as u64,
                    flags: row.get(5)?,
                    file_id: 0,
                })
            })
            .map_err(|e| DupxError::Internal(e.to_string()))?;

        for r in rows.flatten() {
            tier0_by_vol
                .entry(r.volume_key.clone())
                .or_default()
                .push(r);
        }
    }

    // -------------------------------------------------------------------------
    // Phase 2: Tier 1 (3-Sample xxh3) Sequential per Volume
    // -------------------------------------------------------------------------
    let mut tier1_candidates_with_hash: Vec<(CrossCandidate, i64)> = Vec::new();
    let mut total_bytes_hashed = 0u64;

    for v in volumes {
        if cancel.is_cancelled() {
            update_dupx_run_state(cross_conn, run_id, "cancelled", total_bytes_hashed)?;
            return Err(DupxError::Cancelled);
        }

        let cands = match tier0_by_vol.get(&v.volume_key) {
            Some(c) => c,
            None => continue,
        };

        let clean_vol_key = v.volume_key.trim_end_matches(':').to_lowercase();
        let hash_db_path = hash_db_dir.join(format!("vol_{}.hash.db", clean_vol_key));
        let hash_conn = open_hash_db(&hash_db_path).map_err(|e| {
            DupxError::Internal(format!(
                "open volume hash db {}: {}",
                hash_db_path.display(),
                e
            ))
        })?;

        let now = current_epoch_secs();
        let vol_total = cands.len() as u64;
        let mut processed_in_vol = 0u64;
        let mut last_progress_tier1 = std::time::Instant::now();
        let mut uncommitted_tier1 = 0usize;
        let _ = hash_conn.execute_batch("BEGIN TRANSACTION;");

        const TIER1_CHUNK_SIZE: usize = 1024;
        for chunk in cands.chunks(TIER1_CHUNK_SIZE) {
            if cancel.is_cancelled() {
                let _ = hash_conn.execute_batch("COMMIT;");
                update_dupx_run_state(cross_conn, run_id, "cancelled", total_bytes_hashed)?;
                return Err(DupxError::Cancelled);
            }

            struct ItemWork1<'a> {
                cand: &'a CrossCandidate,
                path_key: [u8; 16],
                cached_partial: Option<i64>,
            }

            let mut work_items: Vec<ItemWork1> = Vec::with_capacity(chunk.len());
            for cand in chunk {
                let path_key = compute_path_key(&cand.path);
                let cached = get_cached_hash(
                    &hash_conn,
                    &path_key,
                    cand.size,
                    cand.modified_at,
                    CURRENT_HASH_VER,
                );
                let cached_partial = cached.ok().flatten().and_then(|c| c.partial);
                work_items.push(ItemWork1 {
                    cand,
                    path_key,
                    cached_partial,
                });
            }

            let parallel_results: Vec<Option<(i64, bool)>> = pool.install(|| {
                work_items
                    .par_iter()
                    .map(|item| {
                        if let Some(p) = item.cached_partial {
                            Some((p, false))
                        } else {
                            let path = Path::new(&item.cand.path);
                            match compute_3sample_hash(path, item.cand.size) {
                                Ok(p) => Some((p, true)),
                                Err(_) => None,
                            }
                        }
                    })
                    .collect()
            });

            for (item, res) in work_items.iter().zip(parallel_results) {
                if let Some((partial, newly_computed)) = res {
                    if newly_computed {
                        let _ = upsert_partial_hash(
                            &hash_conn,
                            &item.path_key,
                            item.cand.size,
                            item.cand.modified_at,
                            partial,
                            CURRENT_HASH_VER,
                            now,
                        );
                        uncommitted_tier1 += 1;
                        total_bytes_hashed += item.cand.size.min(49_152);
                    }
                    tier1_candidates_with_hash.push(((*item.cand).clone(), partial));
                }
                processed_in_vol += 1;
            }

            if uncommitted_tier1 >= 1000 {
                let _ = hash_conn.execute_batch("COMMIT; BEGIN TRANSACTION;");
                uncommitted_tier1 = 0;
            }

            if last_progress_tier1.elapsed().as_millis() >= 250 || processed_in_vol == vol_total {
                last_progress_tier1 = std::time::Instant::now();
                if let Some(cb) = on_progress {
                    cb(DupxProgress {
                        run_id,
                        volume: v.volume_key.clone(),
                        phase: "tier1".to_string(),
                        files_done: processed_in_vol,
                        files_total: vol_total,
                        bytes_done: total_bytes_hashed,
                        bytes_total: 0,
                        elapsed_ms: t0.elapsed().as_millis() as u64,
                    });
                }
            }
        }

        let _ = hash_conn.execute_batch("COMMIT;");

        if let Some(cb) = on_progress {
            cb(DupxProgress {
                run_id,
                volume: v.volume_key.clone(),
                phase: "tier1".to_string(),
                files_done: processed_in_vol,
                files_total: vol_total,
                bytes_done: total_bytes_hashed,
                bytes_total: 0,
                elapsed_ms: t0.elapsed().as_millis() as u64,
            });
        }
    }

    // Filter Tier 1 groups: (size, partial_hash) must have >= 2 files across all volumes
    let mut tier1_groups: HashMap<(u64, i64), Vec<CrossCandidate>> = HashMap::new();
    for (cand, partial) in tier1_candidates_with_hash {
        tier1_groups
            .entry((cand.size, partial))
            .or_default()
            .push(cand);
    }
    tier1_groups.retain(|_, members| members.len() >= 2);

    // -------------------------------------------------------------------------
    // Phase 3: Tier 2 (BLAKE3 full) Sequential per Volume
    // -------------------------------------------------------------------------
    let tier2_survivors: Vec<CrossCandidate> = tier1_groups.into_values().flatten().collect();
    let mut tier2_by_vol: HashMap<String, Vec<CrossCandidate>> = HashMap::new();
    for cand in tier2_survivors {
        tier2_by_vol
            .entry(cand.volume_key.clone())
            .or_default()
            .push(cand);
    }

    let mut full_hash_map: HashMap<(u64, [u8; 32]), Vec<CrossCandidate>> = HashMap::new();

    for v in volumes {
        if cancel.is_cancelled() {
            update_dupx_run_state(cross_conn, run_id, "cancelled", total_bytes_hashed)?;
            return Err(DupxError::Cancelled);
        }

        let cands = match tier2_by_vol.get(&v.volume_key) {
            Some(c) => c,
            None => continue,
        };

        let clean_vol_key = v.volume_key.trim_end_matches(':').to_lowercase();
        let hash_db_path = hash_db_dir.join(format!("vol_{}.hash.db", clean_vol_key));
        let hash_conn = open_hash_db(&hash_db_path).map_err(|e| {
            DupxError::Internal(format!(
                "open volume hash db {}: {}",
                hash_db_path.display(),
                e
            ))
        })?;

        let now = current_epoch_secs();
        let tier2_vol_total = cands.len() as u64;
        let mut tier2_vol_done = 0u64;
        let mut last_progress_tier2 = std::time::Instant::now();
        let mut uncommitted_tier2 = 0usize;
        let _ = hash_conn.execute_batch("BEGIN TRANSACTION;");

        // Emit initial Phase 2 progress immediately so UI updates title to Tier 2
        if let Some(cb) = on_progress {
            cb(DupxProgress {
                run_id,
                volume: v.volume_key.clone(),
                phase: "tier2".to_string(),
                files_done: 0,
                files_total: tier2_vol_total,
                bytes_done: total_bytes_hashed,
                bytes_total: 0,
                elapsed_ms: t0.elapsed().as_millis() as u64,
            });
        }

        const TIER2_CHUNK_SIZE: usize = 1024;
        for chunk in cands.chunks(TIER2_CHUNK_SIZE) {
            if cancel.is_cancelled() {
                let _ = hash_conn.execute_batch("COMMIT;");
                update_dupx_run_state(cross_conn, run_id, "cancelled", total_bytes_hashed)?;
                return Err(DupxError::Cancelled);
            }

            struct ItemWork2<'a> {
                cand: &'a CrossCandidate,
                path_key: [u8; 16],
                cached_full: Option<[u8; 32]>,
            }

            let mut work_items: Vec<ItemWork2> = Vec::with_capacity(chunk.len());
            for cand in chunk {
                let path_key = compute_path_key(&cand.path);
                let cached = get_cached_hash(
                    &hash_conn,
                    &path_key,
                    cand.size,
                    cand.modified_at,
                    CURRENT_HASH_VER,
                );
                let cached_full = cached.ok().flatten().and_then(|c| c.full);
                work_items.push(ItemWork2 {
                    cand,
                    path_key,
                    cached_full,
                });
            }

            let parallel_results: Vec<Option<([u8; 32], u64, bool)>> = pool.install(|| {
                work_items
                    .par_iter()
                    .map(|item| {
                        let path = Path::new(&item.cand.path);
                        if let Some(h) = item.cached_full {
                            let (_, file_id) = get_file_identity(path);
                            Some((h, file_id, false))
                        } else {
                            match compute_blake3_and_file_id(
                                path,
                                item.cand.size,
                                item.cand.modified_at,
                            ) {
                                Ok((h, file_id)) => Some((h, file_id, true)),
                                Err(_) => None,
                            }
                        }
                    })
                    .collect()
            });

            for (item, res) in work_items.iter().zip(parallel_results) {
                if let Some((full_hash, file_id, newly_computed)) = res {
                    if newly_computed {
                        let _ = upsert_full_hash(
                            &hash_conn,
                            &item.path_key,
                            item.cand.size,
                            item.cand.modified_at,
                            &full_hash,
                            CURRENT_HASH_VER,
                            now,
                        );
                        uncommitted_tier2 += 1;
                        total_bytes_hashed += item.cand.size;
                    }

                    let mut cand_with_id = (*item.cand).clone();
                    cand_with_id.file_id = file_id;

                    full_hash_map
                        .entry((item.cand.size, full_hash))
                        .or_default()
                        .push(cand_with_id);
                }

                tier2_vol_done += 1;
            }

            if uncommitted_tier2 >= 1000 {
                let _ = hash_conn.execute_batch("COMMIT; BEGIN TRANSACTION;");
                uncommitted_tier2 = 0;
            }

            if last_progress_tier2.elapsed().as_millis() >= 250 || tier2_vol_done == tier2_vol_total
            {
                last_progress_tier2 = std::time::Instant::now();
                if let Some(cb) = on_progress {
                    cb(DupxProgress {
                        run_id,
                        volume: v.volume_key.clone(),
                        phase: "tier2".to_string(),
                        files_done: tier2_vol_done,
                        files_total: tier2_vol_total,
                        bytes_done: total_bytes_hashed,
                        bytes_total: 0,
                        elapsed_ms: t0.elapsed().as_millis() as u64,
                    });
                }
            }
        }

        let _ = hash_conn.execute_batch("COMMIT;");

        if let Some(cb) = on_progress {
            cb(DupxProgress {
                run_id,
                volume: v.volume_key.clone(),
                phase: "tier2".to_string(),
                files_done: tier2_vol_done,
                files_total: tier2_vol_total,
                bytes_done: total_bytes_hashed,
                bytes_total: 0,
                elapsed_ms: t0.elapsed().as_millis() as u64,
            });
        }
    }

    // -------------------------------------------------------------------------
    // Phase 4: Hardlink Coalescing & Group Construction
    // -------------------------------------------------------------------------
    if let Some(cb) = on_progress {
        cb(DupxProgress {
            run_id,
            volume: "all".to_string(),
            phase: "rules".to_string(),
            files_done: 0,
            files_total: 0,
            bytes_done: total_bytes_hashed,
            bytes_total: 0,
            elapsed_ms: t0.elapsed().as_millis() as u64,
        });
    }

    let mut final_groups = Vec::new();
    let mut next_group_id = 1u32;

    for ((size, full_hash), candidates) in full_hash_map {
        // Coalesce hardlinks within the same volume:
        // Group by (volume_key, file_id) if file_id != 0
        let mut distinct_physical_files: HashMap<(String, u64), CrossCandidate> = HashMap::new();
        let mut all_members = Vec::new();

        for c in candidates {
            if c.file_id != 0 {
                distinct_physical_files.insert((c.volume_key.clone(), c.file_id), c.clone());
            }
            all_members.push(c);
        }

        // To form a valid duplicate group, there must be at least 2 distinct physical files
        // (or if file_id is 0 on mock systems, at least 2 distinct paths)
        let has_duplicates = if distinct_physical_files.is_empty() {
            all_members.len() >= 2
        } else {
            distinct_physical_files.len() >= 2
        };

        if has_duplicates {
            final_groups.push(CrossGroup {
                group_id: next_group_id,
                size,
                full_blake3: full_hash,
                members: all_members,
            });
            next_group_id += 1;
        }
    }

    // -------------------------------------------------------------------------
    // Phase 5: Persist Groups and Members to dup_cross.db
    // -------------------------------------------------------------------------
    let mut total_members_count = 0usize;
    let mut total_reclaimable = 0u64;

    {
        let tx = cross_conn
            .transaction()
            .map_err(|e| DupxError::Internal(e.to_string()))?;
        {
            let mut group_stmt = tx
                .prepare_cached(
                    "INSERT INTO dupx_group (run_id, group_id, size, full, members, volumes, reclaimable, needs_choice)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0);",
                )
                .map_err(|e| DupxError::Internal(e.to_string()))?;

            let mut member_stmt = tx
                .prepare_cached(
                    "INSERT INTO dupx_member (run_id, group_id, seq, volume_key, path, size, created_at, modified_at, flags, keep)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0);",
                )
                .map_err(|e| DupxError::Internal(e.to_string()))?;

            for g in &final_groups {
                let mut distinct_vols = std::collections::HashSet::new();
                for m in &g.members {
                    distinct_vols.insert(m.volume_key.clone());
                }

                // Initial reclaimable estimate: size * (members - 1)
                let reclaim = g
                    .size
                    .saturating_mul(g.members.len().saturating_sub(1) as u64);
                total_reclaimable += reclaim;

                group_stmt
                    .execute(params![
                        run_id,
                        g.group_id as i64,
                        g.size as i64,
                        g.full_blake3.as_slice(),
                        g.members.len() as i64,
                        distinct_vols.len() as i64,
                        reclaim as i64
                    ])
                    .map_err(|e| DupxError::Internal(e.to_string()))?;

                for (seq, m) in g.members.iter().enumerate() {
                    member_stmt
                        .execute(params![
                            run_id,
                            g.group_id as i64,
                            (seq + 1) as i64,
                            m.volume_key,
                            m.path,
                            m.size as i64,
                            m.created_at as i64,
                            m.modified_at as i64,
                            m.flags as i64
                        ])
                        .map_err(|e| DupxError::Internal(e.to_string()))?;
                    total_members_count += 1;
                }
            }
        }
        tx.commit()
            .map_err(|e| DupxError::Internal(e.to_string()))?;

        // Clean up temporary candidate table
        cross_conn
            .execute("DELETE FROM dupx_cand WHERE run_id = ?1;", params![run_id])
            .map_err(|e| DupxError::Internal(e.to_string()))?;
    }

    update_dupx_run_state(cross_conn, run_id, "complete", total_bytes_hashed)?;

    if let Some(cb) = on_progress {
        cb(DupxProgress {
            run_id,
            volume: "all".to_string(),
            phase: "complete".to_string(),
            files_done: total_members_count as u64,
            files_total: total_members_count as u64,
            bytes_done: total_bytes_hashed,
            bytes_total: 0,
            elapsed_ms: t0.elapsed().as_millis() as u64,
        });
    }

    let summary = DupxRunSummary {
        run_id,
        volumes_scanned: volumes.iter().map(|v| v.volume_key.clone()).collect(),
        groups_found: final_groups.len(),
        members_found: total_members_count,
        reclaimable_bytes: total_reclaimable,
        bytes_hashed: total_bytes_hashed,
        needs_choice_groups: 0,
        state: "complete".to_string(),
    };

    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dedupe_cross::volume::MockVolumeProvider;

    #[test]
    fn test_s05b_ac_01_validation_rejects_remote_and_missing_index() {
        let provider = MockVolumeProvider::new();

        // 1. Remote volume
        let v_net = VolumeInfo {
            volume_key: "Z:".to_string(),
            root_path: "Z:\\".to_string(),
            label: "Shared".to_string(),
            file_system: "NTFS".to_string(),
            serial: "1111-2222".to_string(),
            drive_kind: DriveKind::Remote,
            has_complete_index: true,
            total_bytes: 1000,
            free_bytes: 500,
        };
        provider.add_volume(v_net, None);

        let res_net = validate_volumes_for_scan(&provider, &["Z:".to_string()], true);
        assert!(res_net.is_err());
        assert_eq!(res_net.unwrap_err().code(), "E-DUPX-001");

        // 2. Removable volume without explicit include_removable
        let v_usb = VolumeInfo {
            volume_key: "U:".to_string(),
            root_path: "U:\\".to_string(),
            label: "USB".to_string(),
            file_system: "FAT32".to_string(),
            serial: "3333-4444".to_string(),
            drive_kind: DriveKind::Removable,
            has_complete_index: true,
            total_bytes: 1000,
            free_bytes: 500,
        };
        provider.add_volume(v_usb, None);

        let res_usb = validate_volumes_for_scan(&provider, &["U:".to_string()], false);
        assert!(res_usb.is_err());
        assert_eq!(res_usb.unwrap_err().code(), "E-DUPX-001");

        // With include_removable: true it should pass validation
        let res_usb_ok = validate_volumes_for_scan(&provider, &["U:".to_string()], true);
        assert!(res_usb_ok.is_ok());

        // 3. Volume with incomplete index
        let v_no_idx = VolumeInfo {
            volume_key: "D:".to_string(),
            root_path: "D:\\".to_string(),
            label: "Data".to_string(),
            file_system: "NTFS".to_string(),
            serial: "5555-6666".to_string(),
            drive_kind: DriveKind::Fixed,
            has_complete_index: false,
            total_bytes: 1000,
            free_bytes: 500,
        };
        provider.add_volume(v_no_idx, None);

        let res_idx = validate_volumes_for_scan(&provider, &["D:".to_string()], false);
        assert!(res_idx.is_err());
        assert_eq!(res_idx.unwrap_err().code(), "E-DUPX-003");
    }

    #[test]
    fn test_s05b_ac_02_and_03_cross_volume_detection_and_cache_reuse() {
        let temp_dir = std::env::temp_dir().join(format!(
            "myoffice_dupx_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&temp_dir);

        let cross_db_path = temp_dir.join("dup_cross.db");
        let mut cross_conn =
            super::super::db::open_cross_db(&cross_db_path).expect("open cross db");

        let vol_c_dir = temp_dir.join("vol_C");
        let vol_d_dir = temp_dir.join("vol_D");
        let _ = std::fs::create_dir_all(&vol_c_dir);
        let _ = std::fs::create_dir_all(&vol_d_dir);

        // Group 1: 1 file in C, 1 file in D (identical content)
        let content_g1 = vec![0xABu8; 65536];
        let file_c = vol_c_dir.join("photo1.jpg");
        let file_d = vol_d_dir.join("photo1_backup.jpg");
        std::fs::write(&file_c, &content_g1).unwrap();
        std::fs::write(&file_d, &content_g1).unwrap();

        // Unique file in C
        let file_unique = vol_c_dir.join("unique.txt");
        std::fs::write(&file_unique, b"unique content here").unwrap();

        let provider = MockVolumeProvider::new();
        let vol_c_info = VolumeInfo {
            volume_key: "C:".to_string(),
            root_path: "C:\\".to_string(),
            label: "OS".to_string(),
            file_system: "NTFS".to_string(),
            serial: "1111-C".to_string(),
            drive_kind: DriveKind::Fixed,
            has_complete_index: true,
            total_bytes: 1000,
            free_bytes: 500,
        };
        let vol_d_info = VolumeInfo {
            volume_key: "D:".to_string(),
            root_path: "D:\\".to_string(),
            label: "Data".to_string(),
            file_system: "NTFS".to_string(),
            serial: "2222-D".to_string(),
            drive_kind: DriveKind::Fixed,
            has_complete_index: true,
            total_bytes: 1000,
            free_bytes: 500,
        };
        provider.add_volume(vol_c_info.clone(), Some(vol_c_dir.clone()));
        provider.add_volume(vol_d_info.clone(), Some(vol_d_dir.clone()));

        let mut cands: HashMap<String, Vec<CrossCandidate>> = HashMap::new();
        cands.insert(
            "C:".to_string(),
            collect_candidates_from_dir(&vol_c_dir, "C:", 1024, &[]),
        );
        cands.insert(
            "D:".to_string(),
            collect_candidates_from_dir(&vol_d_dir, "D:", 1024, &[]),
        );

        let opts = DupxOptions::default();
        let cancel = CancelToken::new();

        // Run 1: First scan (cold cache)
        let summary1 = execute_cross_dedupe_scan(
            &mut cross_conn,
            &provider,
            &[vol_c_info.clone(), vol_d_info.clone()],
            &opts,
            cands.clone(),
            &temp_dir,
            &cancel,
            None,
        )
        .expect("scan run 1");

        // Verify AC-02: Exactly 1 cross-volume duplicate group found with 2 members
        assert_eq!(summary1.groups_found, 1);
        assert_eq!(summary1.members_found, 2);
        assert_eq!(summary1.reclaimable_bytes, 65536);
        assert!(summary1.bytes_hashed > 0);

        // Run 2: Second scan with same files (warm cache)
        let summary2 = execute_cross_dedupe_scan(
            &mut cross_conn,
            &provider,
            &[vol_c_info, vol_d_info],
            &opts,
            cands,
            &temp_dir,
            &cancel,
            None,
        )
        .expect("scan run 2");

        // Verify AC-03: Cache reuse, bytes_hashed is 0!
        assert_eq!(summary2.groups_found, 1);
        assert_eq!(summary2.bytes_hashed, 0);
    }
}
