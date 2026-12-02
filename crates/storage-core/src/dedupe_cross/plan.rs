//! Action plan construction for cross-volume deduplication.
//!
//! Generates one S04 Action Plan per volume containing targeted items to delete,
//! with cross-volume preconditions guaranteeing the integrity of kept members.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection};

use super::volume::VolumeProvider;
use crate::action::manifest::BatchKind;
use crate::action::plan::{create_plan, Plan, PlanRequest, PreconditionItem};
use crate::error::DupxError;

#[derive(Debug, Clone)]
struct DbMemberInfo {
    _seq: u32,
    volume_key: String,
    path: String,
    size: u64,
    modified_at: u64,
    keep: bool,
}

#[derive(Debug, Clone)]
struct DbGroupInfo {
    group_id: i64,
    _size: u64,
    needs_choice: bool,
    members: Vec<DbMemberInfo>,
}

/// Builds independent S04 Action Plans per volume for a cross-volume dedupe run.
pub fn dupx_make_plans(
    conn: &Connection,
    provider: &dyn VolumeProvider,
    run_id: i64,
    group_ids_filter: Option<&[i64]>,
    custom_quarantine_base: Option<PathBuf>,
) -> Result<Vec<Plan>, DupxError> {
    // -------------------------------------------------------------------------
    // Step 1: Verify volume serial numbers (S05b-AC-07)
    // -------------------------------------------------------------------------
    let mut recorded_volumes: Vec<(String, String)> = Vec::new();
    {
        let mut stmt = conn
            .prepare("SELECT volume_key, serial FROM dupx_volume WHERE run_id = ?1;")
            .map_err(|e| DupxError::Internal(e.to_string()))?;
        let rows = stmt
            .query_map(params![run_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| DupxError::Internal(e.to_string()))?;
        for r in rows.flatten() {
            recorded_volumes.push(r);
        }
    }

    let mut invalid_volumes = HashSet::new();
    for (vol_key, expected_serial) in &recorded_volumes {
        match provider.get_volume_serial(vol_key) {
            Ok(current_serial) => {
                if !current_serial.eq_ignore_ascii_case(expected_serial) {
                    invalid_volumes.insert(vol_key.to_uppercase());
                }
            }
            Err(_) => {
                invalid_volumes.insert(vol_key.to_uppercase());
            }
        }
    }

    // -------------------------------------------------------------------------
    // Step 2: Load groups and members (fast indexed lookup or single-pass batch)
    // -------------------------------------------------------------------------
    let mut groups: Vec<DbGroupInfo> = Vec::new();
    if let Some(ids) = group_ids_filter {
        if ids.len() <= 100 {
            let mut g_stmt = conn
                .prepare("SELECT size, needs_choice FROM dupx_group WHERE run_id = ?1 AND group_id = ?2;")
                .map_err(|e| DupxError::Internal(e.to_string()))?;
            let mut m_stmt = conn
                .prepare(
                    "SELECT seq, volume_key, path, size, modified_at, keep
                     FROM dupx_member WHERE run_id = ?1 AND group_id = ?2 ORDER BY seq ASC;",
                )
                .map_err(|e| DupxError::Internal(e.to_string()))?;

            for &gid in ids {
                if let Ok((size, needs_choice)) = g_stmt.query_row(params![run_id, gid], |r| {
                    Ok((r.get::<_, i64>(0)? as u64, r.get::<_, i64>(1)? != 0))
                }) {
                    let mut members = Vec::new();
                    if let Ok(rows) = m_stmt.query_map(params![run_id, gid], |row| {
                        Ok(DbMemberInfo {
                            _seq: row.get::<_, i64>(0)? as u32,
                            volume_key: row.get(1)?,
                            path: row.get(2)?,
                            size: row.get::<_, i64>(3)? as u64,
                            modified_at: row.get::<_, i64>(4)? as u64,
                            keep: row.get::<_, i64>(5)? != 0,
                        })
                    }) {
                        for m in rows.flatten() {
                            members.push(m);
                        }
                    }
                    groups.push(DbGroupInfo {
                        group_id: gid,
                        _size: size,
                        needs_choice,
                        members,
                    });
                }
            }
        }
    }

    if groups.is_empty() && group_ids_filter.map(|ids| ids.len() > 100).unwrap_or(true) {
        let filter_set: Option<HashSet<i64>> =
            group_ids_filter.map(|ids| ids.iter().copied().collect());

        let mut members_by_group: HashMap<i64, Vec<DbMemberInfo>> = HashMap::new();
        {
            let mut member_stmt = conn
                .prepare(
                    "SELECT group_id, seq, volume_key, path, size, modified_at, keep
                     FROM dupx_member WHERE run_id = ?1 ORDER BY group_id ASC, seq ASC;",
                )
                .map_err(|e| DupxError::Internal(e.to_string()))?;

            let mem_rows = member_stmt
                .query_map(params![run_id], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        DbMemberInfo {
                            _seq: row.get::<_, i64>(1)? as u32,
                            volume_key: row.get(2)?,
                            path: row.get(3)?,
                            size: row.get::<_, i64>(4)? as u64,
                            modified_at: row.get::<_, i64>(5)? as u64,
                            keep: row.get::<_, i64>(6)? != 0,
                        },
                    ))
                })
                .map_err(|e| DupxError::Internal(e.to_string()))?;

            for (gid, m) in mem_rows.flatten() {
                if let Some(ref set) = filter_set {
                    if !set.contains(&gid) {
                        continue;
                    }
                }
                members_by_group.entry(gid).or_default().push(m);
            }
        }

        let mut group_stmt = conn
            .prepare("SELECT group_id, size, needs_choice FROM dupx_group WHERE run_id = ?1;")
            .map_err(|e| DupxError::Internal(e.to_string()))?;

        let group_rows = group_stmt
            .query_map(params![run_id], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)? as u64,
                    r.get::<_, i64>(2)? != 0,
                ))
            })
            .map_err(|e| DupxError::Internal(e.to_string()))?;

        for (gid, size, needs_choice) in group_rows.flatten() {
            if let Some(ref set) = filter_set {
                if !set.contains(&gid) {
                    continue;
                }
            }
            let members = members_by_group.remove(&gid).unwrap_or_default();
            groups.push(DbGroupInfo {
                group_id: gid,
                _size: size,
                needs_choice,
                members,
            });
        }
    }

    // -------------------------------------------------------------------------
    // Step 3: Validate groups (AC-05, AC-06, AC-07, E-DUP-002)
    // -------------------------------------------------------------------------
    let mut plans_by_volume: HashMap<String, Vec<PathBuf>> = HashMap::new();
    let mut preconditions_by_volume: HashMap<String, Vec<PreconditionItem>> = HashMap::new();
    let mut precond_seen_by_volume: HashMap<String, HashSet<PathBuf>> = HashMap::new();
    let is_bulk_all = group_ids_filter.is_none();

    for g in &groups {
        // Skip groups affected by invalid/changed volumes (AC-07)
        let touches_invalid_vol = g
            .members
            .iter()
            .any(|m| invalid_volumes.contains(&m.volume_key.to_uppercase()));
        if touches_invalid_vol {
            continue;
        }

        // AC-06: Reject unresolved needs_choice groups
        if g.needs_choice {
            return Err(DupxError::NeedsChoiceRemovable {
                group_id: g.group_id,
            });
        }

        // AC-05: Invariant check -> at least 1 kept member
        let kept_members: Vec<&DbMemberInfo> = g.members.iter().filter(|m| m.keep).collect();
        if kept_members.is_empty() {
            return Err(DupxError::AllMembersDeleted {
                group_id: g.group_id,
            });
        }

        // Verify physical presence and timestamps of all members (E-DUP-002)
        let mut group_member_changed = false;
        for m in &g.members {
            let p = Path::new(&m.path);
            let meta = match std::fs::metadata(p) {
                Ok(meta) => meta,
                Err(_) => {
                    if is_bulk_all {
                        group_member_changed = true;
                        break;
                    }
                    return Err(DupxError::MemberChangedOrMissing {
                        path: m.path.clone(),
                    });
                }
            };
            let current_mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);

            if meta.len() != m.size || (m.modified_at > 0 && current_mtime != m.modified_at) {
                if is_bulk_all {
                    group_member_changed = true;
                    break;
                }
                return Err(DupxError::MemberChangedOrMissing {
                    path: m.path.clone(),
                });
            }
        }
        if group_member_changed {
            continue;
        }

        // Collect delete items and cross-volume preconditions
        let unkept_members: Vec<&DbMemberInfo> = g.members.iter().filter(|m| !m.keep).collect();
        if unkept_members.is_empty() {
            continue; // No deletions in this group
        }

        // Build preconditions for this group (all kept members, regardless of volume)
        let group_preconds: Vec<PreconditionItem> = kept_members
            .iter()
            .map(|km| PreconditionItem {
                path: PathBuf::from(&km.path),
                size_bytes: km.size,
                modified_at: km.modified_at as i64,
            })
            .collect();

        for um in unkept_members {
            let vol = um.volume_key.clone();
            plans_by_volume
                .entry(vol.clone())
                .or_default()
                .push(PathBuf::from(&um.path));

            // Attach all kept preconditions to the plan of volume `vol` in O(1)
            let seen_set = precond_seen_by_volume.entry(vol.clone()).or_default();
            let precond_list = preconditions_by_volume.entry(vol).or_default();
            for pc in &group_preconds {
                if seen_set.insert(pc.path.clone()) {
                    precond_list.push(pc.clone());
                }
            }
        }
    }

    // -------------------------------------------------------------------------
    // Step 4: Construct S04 Plans per Volume
    // -------------------------------------------------------------------------
    let mut created_plans = Vec::new();
    let mut sorted_vols: Vec<String> = plans_by_volume.keys().cloned().collect();
    sorted_vols.sort();

    for vol in sorted_vols {
        let items = plans_by_volume.remove(&vol).unwrap_or_default();
        if items.is_empty() {
            continue;
        }

        let preconditions = preconditions_by_volume.remove(&vol).unwrap_or_default();

        let req = PlanRequest {
            kind: BatchKind::Dedupe,
            paths: items,
            policy: Some("auto".to_string()),
            custom_base: custom_quarantine_base.clone(),
            preconditions: Some(preconditions),
        };

        let plan = create_plan(req).map_err(DupxError::Action)?;

        created_plans.push(plan);
    }

    // If there was an invalid volume and no plans could be created at all, return E-DUPX-002
    if created_plans.is_empty() && !invalid_volumes.is_empty() {
        let bad_vol = invalid_volumes.into_iter().next().unwrap_or_default();
        return Err(DupxError::VolumeChanged {
            volume_key: bad_vol,
            detail: "volume serial mismatch or volume removed".to_string(),
        });
    }

    Ok(created_plans)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::execute::execute_plan;
    use crate::dedupe_cross::db::{open_cross_db, record_dupx_volume};
    use crate::dedupe_cross::volume::{DriveKind, MockVolumeProvider, VolumeInfo};

    #[test]
    fn test_s05b_ac_07_serial_mismatch_detected_e_dupx_002() {
        let temp_dir = std::env::temp_dir().join(format!(
            "myoffice_plan_ac07_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&temp_dir);
        let cross_conn = open_cross_db(&temp_dir.join("dup_cross.db")).unwrap();

        let provider = MockVolumeProvider::new();
        let vol_c = VolumeInfo {
            volume_key: "C:".to_string(),
            root_path: "C:\\".to_string(),
            label: "OS".to_string(),
            file_system: "NTFS".to_string(),
            serial: "ORIGINAL_SERIAL".to_string(),
            drive_kind: DriveKind::Fixed,
            has_complete_index: true,
            total_bytes: 1000,
            free_bytes: 500,
        };
        provider.add_volume(vol_c, None);

        // Record volume with "ORIGINAL_SERIAL" in database
        record_dupx_volume(&cross_conn, 1, "C:", "ORIGINAL_SERIAL", "fixed").unwrap();

        // Simulate serial changed before plan
        provider.set_serial("C:", "CHANGED_SERIAL");

        let res = dupx_make_plans(&cross_conn, &provider, 1, None, None);
        assert!(res.is_err());
        assert_eq!(res.unwrap_err().code(), "E-DUPX-002");
    }

    #[test]
    fn test_s05b_ac_08_cross_preconditions_prevent_deletion_when_kept_member_changed() {
        let temp_dir = std::env::temp_dir().join(format!(
            "myoffice_plan_ac08_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&temp_dir);

        let cross_conn = open_cross_db(&temp_dir.join("dup_cross.db")).unwrap();
        let provider = MockVolumeProvider::new();

        let vol_c_dir = temp_dir.join("vol_C");
        let vol_d_dir = temp_dir.join("vol_D");
        let _ = std::fs::create_dir_all(&vol_c_dir);
        let _ = std::fs::create_dir_all(&vol_d_dir);

        let file_c = vol_c_dir.join("file_c.txt");
        let file_d = vol_d_dir.join("file_d_kept.txt");
        std::fs::write(&file_c, b"identical content 12345").unwrap();
        std::fs::write(&file_d, b"identical content 12345").unwrap();

        let meta_c = std::fs::metadata(&file_c).unwrap();
        let meta_d = std::fs::metadata(&file_d).unwrap();
        let mtime_c = meta_c
            .modified()
            .unwrap()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let mtime_d = meta_d
            .modified()
            .unwrap()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();

        let vol_c = VolumeInfo {
            volume_key: "C:".to_string(),
            root_path: "C:\\".to_string(),
            label: "OS".to_string(),
            file_system: "NTFS".to_string(),
            serial: "SERIAL_C".to_string(),
            drive_kind: DriveKind::Fixed,
            has_complete_index: true,
            total_bytes: 1000,
            free_bytes: 500,
        };
        let vol_d = VolumeInfo {
            volume_key: "D:".to_string(),
            root_path: "D:\\".to_string(),
            label: "Data".to_string(),
            file_system: "NTFS".to_string(),
            serial: "SERIAL_D".to_string(),
            drive_kind: DriveKind::Fixed,
            has_complete_index: true,
            total_bytes: 1000,
            free_bytes: 500,
        };
        provider.add_volume(vol_c, None);
        provider.add_volume(vol_d, None);

        record_dupx_volume(&cross_conn, 1, "C:", "SERIAL_C", "fixed").unwrap();
        record_dupx_volume(&cross_conn, 1, "D:", "SERIAL_D", "fixed").unwrap();

        // Insert group: file_c (keep=0, delete), file_d (keep=1, keep)
        cross_conn.execute(
            "INSERT INTO dupx_group (run_id, group_id, size, full, members, volumes, reclaimable, needs_choice)
             VALUES (1, 10, ?1, X'0102030405060708', 2, 2, ?1, 0);",
            params![meta_c.len() as i64],
        ).unwrap();

        cross_conn.execute(
            "INSERT INTO dupx_member (run_id, group_id, seq, volume_key, path, size, created_at, modified_at, flags, keep)
             VALUES (1, 10, 1, 'C:', ?1, ?2, ?3, ?4, 0, 0);",
            params![file_c.to_string_lossy().to_string(), meta_c.len() as i64, mtime_c as i64, mtime_c as i64],
        ).unwrap();

        cross_conn.execute(
            "INSERT INTO dupx_member (run_id, group_id, seq, volume_key, path, size, created_at, modified_at, flags, keep)
             VALUES (1, 10, 2, 'D:', ?1, ?2, ?3, ?4, 0, 1);",
            params![file_d.to_string_lossy().to_string(), meta_d.len() as i64, mtime_d as i64, mtime_d as i64],
        ).unwrap();

        // Build plans
        let custom_q = temp_dir.join("vault");
        let plans = dupx_make_plans(&cross_conn, &provider, 1, None, Some(custom_q.clone()))
            .expect("make plans");

        // Exactly 1 plan for volume C:
        assert_eq!(plans.len(), 1);
        let plan_c = &plans[0];
        assert_eq!(plan_c.volume_key, "C:");
        assert_eq!(plan_c.items.len(), 1);

        // Preconditions MUST contain the kept file on volume D:!
        assert_eq!(plan_c.preconditions.len(), 1);
        assert_eq!(plan_c.preconditions[0].path, file_d);

        // Now modify the kept file on volume D:
        std::fs::write(&file_d, b"TAMPERED_CONTENT_NEW_SIZE").unwrap();

        // Execute plan for C: -> Must fail with E-QUA-011 because precondition on D: failed!
        let cancel = crate::scan::CancelToken::new();
        let exec_res = execute_plan(
            &plan_c.plan_id,
            &plan_c.plan_hash,
            true,
            &cancel,
            Some(&custom_q),
            None,
        );
        assert!(exec_res.is_err());
        assert_eq!(exec_res.unwrap_err().code(), "E-QUA-011");

        // File on C: must be safely preserved!
        assert!(file_c.exists());
    }
}
