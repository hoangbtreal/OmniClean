//! High-level coordination engine, pagination, and cancel/estimate control for cross-volume deduplication.

use std::path::Path;

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use super::db::open_cross_db;
use super::rules::apply_and_persist_run_rules;
use super::scan::{
    collect_candidates_from_dir, execute_cross_dedupe_scan, validate_volumes_for_scan,
    CrossCandidate,
};
use super::volume::VolumeProvider;
use super::{DupxOptions, DupxProgress, DupxRunSummary};
use crate::error::DupxError;
use crate::scan::CancelToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DupxSort {
    ReclaimableDesc,
    SizeDesc,
    MembersDesc,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DupxGroupDto {
    pub group_id: i64,
    pub size: u64,
    pub full_blake3_hex: String,
    pub members_count: usize,
    pub volumes_count: usize,
    pub reclaimable_bytes: u64,
    pub needs_choice: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DupxMemberDto {
    pub group_id: i64,
    pub seq: u32,
    pub volume_key: String,
    pub path: String,
    pub size: u64,
    pub created_at: u64,
    pub modified_at: u64,
    pub flags: u32,
    pub keep: bool,
}

/// Runs full cross-volume deduplication pipeline on selected volumes.
pub fn dupx_scan(
    cross_db_path: &Path,
    provider: &dyn VolumeProvider,
    volumes: &[String],
    opts: DupxOptions,
    hash_db_dir: &Path,
    cancel: &CancelToken,
    on_progress: Option<&dyn Fn(DupxProgress)>,
) -> Result<DupxRunSummary, DupxError> {
    let mut conn = open_cross_db(cross_db_path)?;

    // 1. Pre-flight volume validation
    let valid_vols = validate_volumes_for_scan(provider, volumes, opts.include_removable)?;

    // 2. Collect candidates per volume
    let mut volume_candidates = std::collections::HashMap::new();
    let mut removable_set = std::collections::HashSet::new();

    for v in &valid_vols {
        if v.drive_kind.is_removable() {
            removable_set.insert(v.volume_key.to_uppercase());
        }

        // For mock provider or testing: check mount path
        let candidates = if let Some(mp) = provider.get_mount_path(&v.volume_key) {
            collect_candidates_from_dir(&mp, &v.volume_key, opts.min_size, &opts.exclude)
        } else {
            // Load from SQLite index if available
            load_candidates_from_volume_index(
                &v.volume_key,
                hash_db_dir,
                opts.min_size,
                &opts.exclude,
            )
        };

        volume_candidates.insert(v.volume_key.clone(), candidates);
    }

    // 3. Execute 3-tier scan
    let mut summary = execute_cross_dedupe_scan(
        &mut conn,
        provider,
        &valid_vols,
        &opts,
        volume_candidates,
        hash_db_dir,
        cancel,
        on_progress,
    )?;

    // 4. Apply 7 deterministic keep rules
    apply_and_persist_run_rules(
        &conn,
        summary.run_id,
        &opts.prefer_volumes,
        &opts.keep_folders,
        &removable_set,
    )?;

    // Recalculate summary metrics from database
    let (reclaim, needs_choice): (i64, i64) = conn
        .query_row(
            "SELECT COALESCE(SUM(reclaimable), 0), COALESCE(SUM(needs_choice), 0)
             FROM dupx_group WHERE run_id = ?1;",
            params![summary.run_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or((0, 0));

    summary.reclaimable_bytes = reclaim as u64;
    summary.needs_choice_groups = needs_choice as usize;

    Ok(summary)
}

fn load_candidates_from_entry_table(
    conn: &Connection,
    volume_root: &str,
    min_size: u64,
    exclude: &[String],
) -> Vec<CrossCandidate> {
    let dir_cache = match crate::dedupe::candidate::build_dir_path_cache(conn, volume_root) {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };

    let mut stmt = match conn.prepare(
        "SELECT id, dir_id, name, size, created_at, modified_at, flags
         FROM entry
         WHERE size >= ?1 AND size > 0 AND (flags & 19) = 0
         ORDER BY size DESC;",
    ) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };

    let mut list = Vec::new();
    if let Ok(mut rows) = stmt.query([min_size as i64]) {
        while let Ok(Some(row)) = rows.next() {
            let dir_id: i64 = match row.get(1) {
                Ok(id) => id,
                Err(_) => continue,
            };
            let name: String = match row.get(2) {
                Ok(n) => n,
                Err(_) => continue,
            };
            let size: i64 = match row.get(3) {
                Ok(s) => s,
                Err(_) => continue,
            };
            let created_at: i64 = match row.get(4) {
                Ok(c) => c,
                Err(_) => continue,
            };
            let modified_at: i64 = match row.get(5) {
                Ok(m) => m,
                Err(_) => continue,
            };
            let flags: u32 = row.get::<_, i64>(6).unwrap_or(0) as u32;

            let dir_path = dir_cache.get(&dir_id).map(|s| s.as_str()).unwrap_or("");
            let full_path = if dir_path.ends_with('\\') {
                format!("{}{}", dir_path, name)
            } else {
                format!("{}\\{}", dir_path, name)
            };

            let file_name = Path::new(&full_path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("");

            if !exclude.iter().any(|ex| file_name.eq_ignore_ascii_case(ex)) {
                list.push(CrossCandidate {
                    volume_key: volume_root.to_string(),
                    path: full_path,
                    size: size as u64,
                    created_at: created_at as u64,
                    modified_at: modified_at as u64,
                    flags,
                    file_id: 0,
                });
            }
        }
    }
    list
}

/// Helper to load candidates from an index SQLite DB (`vol_<id>.db` or `myoffice.db`).
fn load_candidates_from_volume_index(
    volume_key: &str,
    data_dir: &Path,
    min_size: u64,
    exclude: &[String],
) -> Vec<CrossCandidate> {
    let norm_key = match crate::db::normalize_volume_key(volume_key) {
        Ok(k) => k,
        Err(_) => return Vec::new(),
    };

    // 1. Authoritative check via GlobalDb
    if let Ok(gdb) = crate::open_global(data_dir) {
        if let Ok(Some(rec)) = gdb.get_volume(&norm_key) {
            let db_path = data_dir.join(&rec.db_file);
            if db_path.exists() {
                if let Ok(conn) = Connection::open(&db_path) {
                    let candidates =
                        load_candidates_from_entry_table(&conn, &norm_key, min_size, exclude);
                    if !candidates.is_empty() {
                        return candidates;
                    }
                }
            }
        }
    }

    // 2. Fallback to candidate file paths (for fixtures/standalone tests)
    let clean_key = norm_key.trim_end_matches(':').to_uppercase();
    let candidates = [
        data_dir.join(format!("vol_{}.db", clean_key)),
        data_dir.join(format!("vol_{}.db", clean_key.to_lowercase())),
        data_dir.join("myoffice.db"),
    ];

    for db_path in &candidates {
        if !db_path.exists() {
            continue;
        }

        if let Ok(conn) = Connection::open(db_path) {
            let entry_candidates =
                load_candidates_from_entry_table(&conn, &norm_key, min_size, exclude);
            if !entry_candidates.is_empty() {
                return entry_candidates;
            }

            let mut list = Vec::new();
            let query = "SELECT name, size, created_at, modified_at, flags
                         FROM entry
                         WHERE size >= ?1 AND size > 0 AND (flags & 3) = 0;";
            if let Ok(mut stmt) = conn.prepare(query) {
                if let Ok(rows) = stmt.query_map(params![min_size as i64], |row| {
                    Ok(CrossCandidate {
                        volume_key: norm_key.clone(),
                        path: row.get(0)?,
                        size: row.get::<_, i64>(1)? as u64,
                        created_at: row.get::<_, i64>(2)? as u64,
                        modified_at: row.get::<_, i64>(3)? as u64,
                        flags: row.get(4)?,
                        file_id: 0,
                    })
                }) {
                    for r in rows.flatten() {
                        let file_name = Path::new(&r.path)
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("");
                        if !exclude.iter().any(|ex| file_name.eq_ignore_ascii_case(ex)) {
                            list.push(r);
                        }
                    }
                    if !list.is_empty() {
                        return list;
                    }
                }
            }
        }
    }

    Vec::new()
}

/// Queries the latest completed cross-volume dedupe run summary from `dup_cross.db`.
pub fn get_latest_dupx_run(conn: &Connection) -> Result<Option<DupxRunSummary>, DupxError> {
    let row: Option<(i64, String, i64)> = conn
        .query_row(
            "SELECT run_id, state, bytes_hashed FROM dupx_run WHERE state = 'complete' ORDER BY run_id DESC LIMIT 1;",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok();

    let (run_id, state, bytes_hashed) = match row {
        Some(r) => r,
        None => return Ok(None),
    };

    let mut vols = Vec::new();
    if let Ok(mut stmt) =
        conn.prepare("SELECT volume_key FROM dupx_volume WHERE run_id = ?1 ORDER BY volume_key;")
    {
        if let Ok(rows) = stmt.query_map(params![run_id], |r| r.get::<_, String>(0)) {
            for v in rows.flatten() {
                vols.push(v);
            }
        }
    }

    let (groups_found, members_found, reclaimable_bytes, needs_choice_groups): (i64, i64, i64, i64) = conn
        .query_row(
            "SELECT count(*), COALESCE(sum(members), 0), COALESCE(sum(reclaimable), 0), COALESCE(sum(needs_choice), 0)
             FROM dupx_group WHERE run_id = ?1;",
            params![run_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap_or((0, 0, 0, 0));

    Ok(Some(DupxRunSummary {
        run_id,
        volumes_scanned: vols,
        groups_found: groups_found as usize,
        members_found: members_found as usize,
        reclaimable_bytes: reclaimable_bytes as u64,
        bytes_hashed: bytes_hashed as u64,
        needs_choice_groups: needs_choice_groups as usize,
        state,
    }))
}

/// Queries paginated list of duplicate groups from `dup_cross.db` (keeps RAM constant).
pub fn query_dupx_groups_page(
    conn: &Connection,
    run_id: i64,
    offset: usize,
    limit: usize,
    sort: DupxSort,
) -> Result<Vec<DupxGroupDto>, DupxError> {
    let order_by = match sort {
        DupxSort::ReclaimableDesc => "reclaimable DESC, size DESC, group_id ASC",
        DupxSort::SizeDesc => "size DESC, reclaimable DESC, group_id ASC",
        DupxSort::MembersDesc => "members DESC, reclaimable DESC, group_id ASC",
    };

    let sql = format!(
        "SELECT group_id, size, full, members, volumes, reclaimable, needs_choice
         FROM dupx_group
         WHERE run_id = ?1
         ORDER BY {}
         LIMIT ?2 OFFSET ?3;",
        order_by
    );

    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| DupxError::Internal(e.to_string()))?;

    let rows = stmt
        .query_map(params![run_id, limit as i64, offset as i64], |row| {
            let full_bytes: Vec<u8> = row.get(2)?;
            let hex_hash = full_bytes
                .iter()
                .map(|b| format!("{:02x}", b))
                .collect::<String>();

            Ok(DupxGroupDto {
                group_id: row.get(0)?,
                size: row.get::<_, i64>(1)? as u64,
                full_blake3_hex: hex_hash,
                members_count: row.get::<_, i64>(3)? as usize,
                volumes_count: row.get::<_, i64>(4)? as usize,
                reclaimable_bytes: row.get::<_, i64>(5)? as u64,
                needs_choice: row.get::<_, i64>(6)? != 0,
            })
        })
        .map_err(|e| DupxError::Internal(e.to_string()))?;

    let mut result = Vec::new();
    for r in rows.flatten() {
        result.push(r);
    }

    Ok(result)
}

/// Queries all members belonging to a duplicate group from `dup_cross.db`.
pub fn query_dupx_members(
    conn: &Connection,
    run_id: i64,
    group_id: i64,
) -> Result<Vec<DupxMemberDto>, DupxError> {
    let mut stmt = conn
        .prepare(
            "SELECT group_id, seq, volume_key, path, size, created_at, modified_at, flags, keep
             FROM dupx_member
             WHERE run_id = ?1 AND group_id = ?2
             ORDER BY seq ASC;",
        )
        .map_err(|e| DupxError::Internal(e.to_string()))?;

    let rows = stmt
        .query_map(params![run_id, group_id], |row| {
            Ok(DupxMemberDto {
                group_id: row.get(0)?,
                seq: row.get::<_, i64>(1)? as u32,
                volume_key: row.get(2)?,
                path: row.get(3)?,
                size: row.get::<_, i64>(4)? as u64,
                created_at: row.get::<_, i64>(5)? as u64,
                modified_at: row.get::<_, i64>(6)? as u64,
                flags: row.get(7)?,
                keep: row.get::<_, i64>(8)? != 0,
            })
        })
        .map_err(|e| DupxError::Internal(e.to_string()))?;

    let mut members = Vec::new();
    for r in rows.flatten() {
        members.push(r);
    }

    Ok(members)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dedupe_cross::volume::{DriveKind, MockVolumeProvider, VolumeInfo};

    #[test]
    fn test_s05b_ac_09_cancel_stops_promptly() {
        let temp_dir = std::env::temp_dir().join(format!(
            "myoffice_engine_cancel_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&temp_dir);
        let cross_db_path = temp_dir.join("dup_cross.db");

        let mock_c = temp_dir.join("mock_c");
        let _ = std::fs::create_dir_all(&mock_c);

        let provider = MockVolumeProvider::new();
        let vol_c = VolumeInfo {
            volume_key: "C:".to_string(),
            root_path: mock_c.to_string_lossy().to_string(),
            label: "OS".to_string(),
            file_system: "NTFS".to_string(),
            serial: "1111".to_string(),
            drive_kind: DriveKind::Fixed,
            has_complete_index: true,
            total_bytes: 1000,
            free_bytes: 500,
        };
        provider.add_volume(vol_c, Some(mock_c));

        let cancel = CancelToken::new();
        cancel.cancel(); // Pre-cancelled

        let res = dupx_scan(
            &cross_db_path,
            &provider,
            &["C:".to_string()],
            DupxOptions::default(),
            &temp_dir,
            &cancel,
            None,
        );

        assert!(res.is_err());
        assert!(matches!(res.unwrap_err(), DupxError::Cancelled));
    }

    #[test]
    fn test_s05b_ac_10_paginated_queries_keep_ram_constant() {
        let temp_dir = std::env::temp_dir().join(format!(
            "myoffice_engine_page_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&temp_dir);
        let cross_db_path = temp_dir.join("dup_cross.db");
        let conn = open_cross_db(&cross_db_path).unwrap();

        // Insert 100 mock groups
        for gid in 1..=100 {
            conn.execute(
                "INSERT INTO dupx_group (run_id, group_id, size, full, members, volumes, reclaimable, needs_choice)
                 VALUES (1, ?1, ?2, X'01020304', 2, 2, ?2, 0);",
                params![gid as i64, (gid * 1000) as i64],
            ).unwrap();
        }

        // Query page 1 (size 10)
        let page1 = query_dupx_groups_page(&conn, 1, 0, 10, DupxSort::ReclaimableDesc).unwrap();
        assert_eq!(page1.len(), 10);
        // Largest reclaimable first (group 100 with 100_000)
        assert_eq!(page1[0].group_id, 100);
        assert_eq!(page1[0].reclaimable_bytes, 100_000);

        // Query page 2 (size 10, offset 10)
        let page2 = query_dupx_groups_page(&conn, 1, 10, 10, DupxSort::ReclaimableDesc).unwrap();
        assert_eq!(page2.len(), 10);
        assert_eq!(page2[0].group_id, 90);
    }
}
