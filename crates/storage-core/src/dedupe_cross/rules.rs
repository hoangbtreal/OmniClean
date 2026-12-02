//! 7-Step deterministic keep selection rules for cross-volume deduplication.
//!
//! Enforces:
//! 1. System guard / flag 1 & 2 protection -> keep = 1.
//! 2. Keep folders -> keep = 1.
//! 3. Ordered `prefer_volumes`: keeps copy on highest-priority volume, marks others for deletion.
//! 4. Intra-volume tie-breaking: earliest created_at, shortest path, alphabetical.
//! 5. No preferred volumes: KEEP ONE COPY PER VOLUME (never delete the last copy of any volume).
//! 6. Removable volume isolation: if only kept copy is on a removable drive, mark `needs_choice = 1`.
//! 7. Invariant: at least one copy is always kept (E-DUP-001).

use std::collections::{HashMap, HashSet};

use rusqlite::{params, Connection};

use crate::action::guard::{evaluate_path_safety, GuardVerdict};
use crate::error::DupxError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrossMemberRecord {
    pub seq: u32,
    pub volume_key: String,
    pub path: String,
    pub size: u64,
    pub created_at: u64,
    pub modified_at: u64,
    pub flags: u32,
    pub keep: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrossGroupRecord {
    pub group_id: u32,
    pub size: u64,
    pub full_blake3: [u8; 32],
    pub members: Vec<CrossMemberRecord>,
    pub needs_choice: bool,
    pub reclaimable: u64,
}

/// Applies the 7 deterministic rules to a list of members in a cross-volume group.
pub fn apply_cross_keep_rules(
    members: &mut [CrossMemberRecord],
    size: u64,
    prefer_volumes: &[String],
    keep_folders: &[String],
    removable_volumes: &HashSet<String>,
) -> (bool, u64) {
    if members.is_empty() {
        return (false, 0);
    }

    // Initialize all to false
    for m in members.iter_mut() {
        m.keep = false;
    }

    // Step 1: Guard or flags 1/2 protection
    for m in members.iter_mut() {
        let is_sys_guarded = matches!(
            evaluate_path_safety(std::path::Path::new(&m.path), None, false, None),
            GuardVerdict::Blocked { .. }
        );
        let has_flags = (m.flags & 1 != 0) || (m.flags & 2 != 0);
        if is_sys_guarded || has_flags {
            m.keep = true;
        }
    }

    // Step 2: Keep folders
    for m in members.iter_mut() {
        if !m.keep {
            let p_norm = m.path.replace('\\', "/").to_lowercase();
            if keep_folders.iter().any(|kf| {
                let kf_norm = kf.replace('\\', "/").to_lowercase();
                p_norm.starts_with(&kf_norm)
            }) {
                m.keep = true;
            }
        }
    }

    // Helper to find the "best" member index among a slice of indices using Step 4
    let find_best_idx = |indices: &[usize], mems: &[CrossMemberRecord]| -> usize {
        let mut best_idx = indices[0];
        for &idx in &indices[1..] {
            let a = &mems[best_idx];
            let b = &mems[idx];

            // 1. Earliest created_at
            if b.created_at < a.created_at {
                best_idx = idx;
            } else if b.created_at == a.created_at {
                // 2. Shortest path length
                if b.path.len() < a.path.len() {
                    best_idx = idx;
                } else if b.path.len() == a.path.len() {
                    // 3. Alphabetical comparison
                    if b.path.to_lowercase() < a.path.to_lowercase() {
                        best_idx = idx;
                    }
                }
            }
        }
        best_idx
    };

    // Step 3 & 5: Preferred volumes vs No preferred volumes
    let has_prefer_vols = !prefer_volumes.is_empty();

    if has_prefer_vols {
        // Step 3: Find first volume in prefer_volumes that exists in this group
        let mut chosen_vol: Option<&String> = None;
        for pref in prefer_volumes {
            if members
                .iter()
                .any(|m| m.volume_key.eq_ignore_ascii_case(pref))
            {
                chosen_vol = Some(pref);
                break;
            }
        }

        if let Some(pref_vol) = chosen_vol {
            let pref_indices: Vec<usize> = members
                .iter()
                .enumerate()
                .filter(|(_, m)| m.volume_key.eq_ignore_ascii_case(pref_vol))
                .map(|(i, _)| i)
                .collect();

            if !pref_indices.is_empty() {
                let best = find_best_idx(&pref_indices, members);
                members[best].keep = true;
            }
        } else {
            // Fallback if none of the preferred volumes match: keep one per volume
            let mut by_vol: HashMap<String, Vec<usize>> = HashMap::new();
            for (i, m) in members.iter().enumerate() {
                by_vol.entry(m.volume_key.clone()).or_default().push(i);
            }
            for indices in by_vol.values() {
                let best = find_best_idx(indices, members);
                members[best].keep = true;
            }
        }
    } else {
        // Step 5: NO PREFERRED VOLUMES -> KEEP EXACTLY ONE COPY PER VOLUME!
        let mut by_vol: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, m) in members.iter().enumerate() {
            by_vol.entry(m.volume_key.clone()).or_default().push(i);
        }
        for indices in by_vol.values() {
            let best = find_best_idx(indices, members);
            members[best].keep = true;
        }
    }

    // Step 7: Invariant -> at least one copy is kept
    if !members.iter().any(|m| m.keep) {
        let all_indices: Vec<usize> = (0..members.len()).collect();
        let best = find_best_idx(&all_indices, members);
        members[best].keep = true;
    }

    // Step 6: Removable volume check
    let keep_members: Vec<&CrossMemberRecord> = members.iter().filter(|m| m.keep).collect();
    let only_on_removable = !keep_members.is_empty()
        && keep_members
            .iter()
            .all(|m| removable_volumes.contains(&m.volume_key.to_uppercase()));

    let needs_choice = only_on_removable;

    // Calculate reclaimable: size * (members with keep == false)
    let delete_count = members.iter().filter(|m| !m.keep).count();
    let reclaimable = size.saturating_mul(delete_count as u64);

    (needs_choice, reclaimable)
}

/// Sets the explicit keep selection for a group and updates `dup_cross.db`.
pub fn dupx_set_keep(
    conn: &Connection,
    run_id: i64,
    group_id: i64,
    keep_seqs: &[u32],
) -> Result<(), DupxError> {
    if keep_seqs.is_empty() {
        return Err(DupxError::AllMembersDeleted { group_id });
    }

    let group_size: u64 = conn
        .query_row(
            "SELECT size FROM dupx_group WHERE run_id = ?1 AND group_id = ?2;",
            params![run_id, group_id],
            |r| Ok(r.get::<_, i64>(0)? as u64),
        )
        .map_err(|_| DupxError::GroupNotFound { group_id })?;

    // Update keep flags in dupx_member
    conn.execute(
        "UPDATE dupx_member SET keep = 0 WHERE run_id = ?1 AND group_id = ?2;",
        params![run_id, group_id],
    )
    .map_err(|e| DupxError::Internal(e.to_string()))?;

    for seq in keep_seqs {
        conn.execute(
            "UPDATE dupx_member SET keep = 1 WHERE run_id = ?1 AND group_id = ?2 AND seq = ?3;",
            params![run_id, group_id, *seq as i64],
        )
        .map_err(|e| DupxError::Internal(e.to_string()))?;
    }

    let deleted_count: i64 = conn
        .query_row(
            "SELECT count(*) FROM dupx_member WHERE run_id = ?1 AND group_id = ?2 AND keep = 0;",
            params![run_id, group_id],
            |r| r.get(0),
        )
        .unwrap_or(0);

    let new_reclaimable = group_size.saturating_mul(deleted_count as u64);

    // Explicit user choice resolves needs_choice to 0
    conn.execute(
        "UPDATE dupx_group SET reclaimable = ?1, needs_choice = 0 WHERE run_id = ?2 AND group_id = ?3;",
        params![new_reclaimable as i64, run_id, group_id],
    )
    .map_err(|e| DupxError::Internal(e.to_string()))?;

    Ok(())
}

/// Applies keep rules to all groups of a run in `dup_cross.db` and updates `dupx_group`.
pub fn apply_and_persist_run_rules(
    conn: &Connection,
    run_id: i64,
    prefer_volumes: &[String],
    keep_folders: &[String],
    removable_volumes: &HashSet<String>,
) -> Result<(), DupxError> {
    let mut group_ids: Vec<(i64, u64)> = Vec::new();
    {
        let mut stmt = conn
            .prepare("SELECT group_id, size FROM dupx_group WHERE run_id = ?1;")
            .map_err(|e| DupxError::Internal(e.to_string()))?;
        let rows = stmt
            .query_map(params![run_id], |r| {
                Ok((r.get(0)?, r.get::<_, i64>(1)? as u64))
            })
            .map_err(|e| DupxError::Internal(e.to_string()))?;
        for r in rows.flatten() {
            group_ids.push(r);
        }
    }

    for (gid, size) in group_ids {
        let mut members = Vec::new();
        {
            let mut stmt = conn
                .prepare(
                    "SELECT seq, volume_key, path, size, created_at, modified_at, flags, keep
                     FROM dupx_member WHERE run_id = ?1 AND group_id = ?2 ORDER BY seq ASC;",
                )
                .map_err(|e| DupxError::Internal(e.to_string()))?;

            let rows = stmt
                .query_map(params![run_id, gid], |r| {
                    Ok(CrossMemberRecord {
                        seq: r.get::<_, i64>(0)? as u32,
                        volume_key: r.get(1)?,
                        path: r.get(2)?,
                        size: r.get::<_, i64>(3)? as u64,
                        created_at: r.get::<_, i64>(4)? as u64,
                        modified_at: r.get::<_, i64>(5)? as u64,
                        flags: r.get(6)?,
                        keep: r.get::<_, i64>(7)? != 0,
                    })
                })
                .map_err(|e| DupxError::Internal(e.to_string()))?;

            for m in rows.flatten() {
                members.push(m);
            }
        }

        let (needs_choice, reclaimable) = apply_cross_keep_rules(
            &mut members,
            size,
            prefer_volumes,
            keep_folders,
            removable_volumes,
        );

        // Update database
        for m in &members {
            conn.execute(
                "UPDATE dupx_member SET keep = ?1 WHERE run_id = ?2 AND group_id = ?3 AND seq = ?4;",
                params![if m.keep { 1 } else { 0 }, run_id, gid, m.seq as i64],
            )
            .map_err(|e| DupxError::Internal(e.to_string()))?;
        }

        conn.execute(
            "UPDATE dupx_group SET reclaimable = ?1, needs_choice = ?2 WHERE run_id = ?3 AND group_id = ?4;",
            params![reclaimable as i64, if needs_choice { 1 } else { 0 }, run_id, gid],
        )
        .map_err(|e| DupxError::Internal(e.to_string()))?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_s05b_ac_04_no_prefer_volume_keeps_one_per_volume() {
        let mut members = vec![
            CrossMemberRecord {
                seq: 1,
                volume_key: "C:".to_string(),
                path: "C:\\photos\\a.jpg".to_string(),
                size: 1000,
                created_at: 100,
                modified_at: 100,
                flags: 0,
                keep: false,
            },
            CrossMemberRecord {
                seq: 2,
                volume_key: "C:".to_string(),
                path: "C:\\photos\\a_copy.jpg".to_string(),
                size: 1000,
                created_at: 200,
                modified_at: 200,
                flags: 0,
                keep: false,
            },
            CrossMemberRecord {
                seq: 3,
                volume_key: "D:".to_string(),
                path: "D:\\backup\\a.jpg".to_string(),
                size: 1000,
                created_at: 150,
                modified_at: 150,
                flags: 0,
                keep: false,
            },
        ];

        let removable = HashSet::new();

        // No prefer volumes set: Rule 5
        let (needs_choice, reclaim) =
            apply_cross_keep_rules(&mut members, 1000, &[], &[], &removable);

        assert!(!needs_choice);
        assert_eq!(reclaim, 1000); // 1 copy on C: deleted, 1 kept on C, 1 kept on D

        // C: seq 1 (earlier created_at) must be kept
        assert!(members[0].keep);
        // C: seq 2 deleted
        assert!(!members[1].keep);
        // D: seq 3 kept (one per volume rule!)
        assert!(members[2].keep);
    }

    #[test]
    fn test_s05b_ac_04_with_prefer_volume_proposes_deletion_on_others() {
        let mut members = vec![
            CrossMemberRecord {
                seq: 1,
                volume_key: "C:".to_string(),
                path: "C:\\photos\\a.jpg".to_string(),
                size: 1000,
                created_at: 100,
                modified_at: 100,
                flags: 0,
                keep: false,
            },
            CrossMemberRecord {
                seq: 2,
                volume_key: "D:".to_string(),
                path: "D:\\storage\\a.jpg".to_string(),
                size: 1000,
                created_at: 200,
                modified_at: 200,
                flags: 0,
                keep: false,
            },
        ];

        let removable = HashSet::new();
        let prefer = vec!["D:".to_string(), "C:".to_string()];

        // Prefer D: -> D: should be kept, C: proposed for deletion
        let (needs_choice, reclaim) =
            apply_cross_keep_rules(&mut members, 1000, &prefer, &[], &removable);

        assert!(!needs_choice);
        assert_eq!(reclaim, 1000);
        assert!(!members[0].keep); // C: deleted
        assert!(members[1].keep); // D: kept
    }

    #[test]
    fn test_s05b_ac_05_all_members_deleted_rejected_e_dup_001() {
        let temp_dir = std::env::temp_dir().join(format!(
            "myoffice_rules_ac05_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&temp_dir);
        let cross_conn = super::super::db::open_cross_db(&temp_dir.join("dup_cross.db")).unwrap();

        // Attempting to set empty keep_seqs must return E-DUP-001
        let err = dupx_set_keep(&cross_conn, 1, 1, &[]).unwrap_err();
        assert_eq!(err.code(), "E-DUP-001");
    }

    #[test]
    fn test_s05b_ac_06_removable_volume_triggers_needs_choice() {
        let mut members = vec![
            CrossMemberRecord {
                seq: 1,
                volume_key: "C:".to_string(),
                path: "C:\\docs\\doc.pdf".to_string(),
                size: 5000,
                created_at: 200,
                modified_at: 200,
                flags: 0,
                keep: false,
            },
            CrossMemberRecord {
                seq: 2,
                volume_key: "U:".to_string(),
                path: "U:\\usb_copy\\doc.pdf".to_string(),
                size: 5000,
                created_at: 100, // Older, but on removable volume!
                modified_at: 100,
                flags: 0,
                keep: false,
            },
        ];

        let mut removable = HashSet::new();
        removable.insert("U:".to_string());

        // If user set prefer = ["U:"] or only copy is on U:
        let prefer = vec!["U:".to_string()];
        let (needs_choice, _) =
            apply_cross_keep_rules(&mut members, 5000, &prefer, &[], &removable);

        // AC-06: Must be flagged as needs_choice because the only kept copy is on removable U:
        assert!(needs_choice);
    }
}
