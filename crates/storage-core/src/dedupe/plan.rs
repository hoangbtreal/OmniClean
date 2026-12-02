//! Safe deduplication action planning integrating with S04 Action Engine.

use std::path::{Path, PathBuf};

use super::candidate::CandidateFile;
use super::scan::{DupGroupRecord, DupMemberRecord};
use crate::action::manifest::BatchKind;
use crate::action::plan::{create_plan, Plan, PlanRequest, PreconditionItem};
use crate::error::DupError;

/// Overrides the keep selection for a group. Rejects with E-DUP-001 if all members
/// would be deleted (no member kept).
pub fn set_group_keep(
    members: &mut [DupMemberRecord],
    keep_indices: &[usize],
    group_id: i64,
) -> Result<(), DupError> {
    if keep_indices.is_empty() {
        return Err(DupError::AllMembersDeleted { group_id });
    }

    let mut kept_count = 0;
    for (i, m) in members.iter_mut().enumerate() {
        if keep_indices.contains(&i) {
            m.keep = true;
            kept_count += 1;
        } else {
            m.keep = false;
        }
    }

    if kept_count == 0 {
        return Err(DupError::AllMembersDeleted { group_id });
    }

    Ok(())
}

/// Builds an S04 Action `Plan` for deduplication.
/// - Sets `kind = BatchKind::Dedupe`.
/// - `items`: all unkept members (`keep == false`) targeted for safe move to quarantine.
/// - `preconditions`: `{path, size_bytes, modified_at}` for EVERY kept member in each group.
/// - Verifies on-disk size and mtime for all group members before planning (rejects with E-DUP-002 if modified).
/// - Rejects with E-DUP-001 if any group has 0 kept members.
pub fn build_dedupe_plan(
    groups: &[DupGroupRecord],
    custom_quarantine_base: Option<PathBuf>,
) -> Result<Plan, DupError> {
    let mut unkept_paths = Vec::new();
    let mut preconditions = Vec::new();

    for g in groups {
        let kept_members: Vec<&DupMemberRecord> = g.members.iter().filter(|m| m.keep).collect();
        if kept_members.is_empty() {
            return Err(DupError::AllMembersDeleted {
                group_id: g.group_id as i64,
            });
        }

        // Verify kept members on disk and collect preconditions
        for kept in kept_members {
            let path = Path::new(&kept.candidate.path);
            let meta = std::fs::metadata(path).map_err(|_| DupError::MemberChangedOrMissing {
                path: kept.candidate.path.clone(),
            })?;

            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);

            if meta.len() != kept.candidate.size
                || (kept.candidate.modified_at > 0 && mtime != kept.candidate.modified_at)
            {
                return Err(DupError::MemberChangedOrMissing {
                    path: kept.candidate.path.clone(),
                });
            }

            preconditions.push(PreconditionItem {
                path: PathBuf::from(&kept.candidate.path),
                size_bytes: kept.candidate.size,
                modified_at: mtime as i64,
            });
        }

        // Verify unkept members on disk and collect for deletion
        for unkept in g.members.iter().filter(|m| !m.keep) {
            let path = Path::new(&unkept.candidate.path);
            let meta = std::fs::metadata(path).map_err(|_| DupError::MemberChangedOrMissing {
                path: unkept.candidate.path.clone(),
            })?;

            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);

            if meta.len() != unkept.candidate.size
                || (unkept.candidate.modified_at > 0 && mtime != unkept.candidate.modified_at)
            {
                return Err(DupError::MemberChangedOrMissing {
                    path: unkept.candidate.path.clone(),
                });
            }

            unkept_paths.push(PathBuf::from(&unkept.candidate.path));
        }
    }

    let req = PlanRequest {
        kind: BatchKind::Dedupe,
        paths: unkept_paths,
        policy: Some("vault".to_string()),
        custom_base: custom_quarantine_base,
        preconditions: Some(preconditions),
    };

    create_plan(req).map_err(DupError::Action)
}

/// Loads duplicate groups and their members from SQLite for planning.
pub fn load_dup_groups_from_db(
    hash_conn: &rusqlite::Connection,
    run_id: i64,
    filter_group_ids: Option<&[i64]>,
) -> Result<Vec<DupGroupRecord>, DupError> {
    let mut stmt = hash_conn
        .prepare(
            "SELECT group_id, size, blake3_hex, members_count, reclaimable_bytes
             FROM dup_group
             WHERE run_id = ?1
             ORDER BY group_id ASC;",
        )
        .map_err(|e| DupError::Internal(format!("prepare load dup groups: {}", e)))?;

    let group_rows = stmt
        .query_map([run_id], |row| {
            Ok((
                row.get::<_, u32>(0)?,
                row.get::<_, u64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, u32>(3)?,
                row.get::<_, u64>(4)?,
            ))
        })
        .map_err(|e| DupError::Internal(format!("query load dup groups: {}", e)))?;

    let mut groups = Vec::new();

    let mut member_stmt = hash_conn
        .prepare(
            "SELECT seq, path, mtime, keep, is_hardlink_primary, link_count
             FROM dup_member
             WHERE run_id = ?1 AND group_id = ?2
             ORDER BY seq ASC;",
        )
        .map_err(|e| DupError::Internal(format!("prepare load dup members: {}", e)))?;

    for gr in group_rows {
        let (group_id, size, blake3_hex, _, reclaimable_bytes) =
            gr.map_err(|e| DupError::Internal(format!("read dup group row: {}", e)))?;

        if let Some(filters) = filter_group_ids {
            if !filters.contains(&(group_id as i64)) {
                continue;
            }
        }

        let member_rows = member_stmt
            .query_map([run_id, group_id as i64], |row| {
                Ok(DupMemberRecord {
                    candidate: CandidateFile {
                        entry_id: 0,
                        path: row.get(1)?,
                        size,
                        created_at: 0,
                        modified_at: row.get::<_, i64>(2)? as u64,
                        flags: 0,
                        file_id: None,
                    },
                    is_hardlink: row.get::<_, i64>(4)? != 0,
                    keep: row.get::<_, i64>(3)? != 0,
                })
            })
            .map_err(|e| DupError::Internal(format!("query load dup members: {}", e)))?;

        let mut members = Vec::new();
        for mr in member_rows {
            members.push(mr.map_err(|e| DupError::Internal(format!("read member row: {}", e)))?);
        }

        let mut blake3_hash = [0u8; 32];
        let h_bytes = blake3_hex.as_bytes();
        if h_bytes.len() == 64 {
            for i in 0..32 {
                let parse_nibble = |b: u8| match b {
                    b'0'..=b'9' => b - b'0',
                    b'a'..=b'f' => b - b'a' + 10,
                    b'A'..=b'F' => b - b'A' + 10,
                    _ => 0,
                };
                blake3_hash[i] =
                    (parse_nibble(h_bytes[i * 2]) << 4) | parse_nibble(h_bytes[i * 2 + 1]);
            }
        }

        groups.push(DupGroupRecord {
            group_id,
            size,
            blake3_hash,
            members,
            reclaimable_bytes,
        });
    }

    Ok(groups)
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)]
mod tests {
    use super::*;
    use crate::dedupe::cache::current_epoch_secs;
    use crate::dedupe::candidate::CandidateFile;
    use std::fs::File;
    use std::io::Write;

    fn temp_test_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "myoffice_s05_plan_{}_{}",
            tag,
            current_epoch_secs()
        ));
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn s05_ac_07_rejects_empty_keep_selection_with_e_dup_001() {
        let mut members = vec![
            DupMemberRecord {
                candidate: CandidateFile {
                    entry_id: 1,
                    path: r"C:\a.txt".to_string(),
                    size: 100,
                    modified_at: 100,
                    created_at: 50,
                    flags: 0,
                    file_id: None,
                },
                is_hardlink: false,
                keep: true,
            },
            DupMemberRecord {
                candidate: CandidateFile {
                    entry_id: 2,
                    path: r"C:\b.txt".to_string(),
                    size: 100,
                    modified_at: 100,
                    created_at: 50,
                    flags: 0,
                    file_id: None,
                },
                is_hardlink: false,
                keep: false,
            },
        ];

        let err = set_group_keep(&mut members, &[], 42).unwrap_err();
        assert_eq!(err.code(), "E-DUP-001");

        set_group_keep(&mut members, &[1], 42).expect("valid keep override");
        assert!(!members[0].keep);
        assert!(members[1].keep);
    }

    #[test]
    fn s05_ac_10_plan_has_dedupe_kind_and_preconditions() {
        let dir = temp_test_dir("plan_preconditions");
        let f1 = dir.join("keep.bin");
        let f2 = dir.join("delete.bin");

        File::create(&f1).unwrap().write_all(b"identical").unwrap();
        File::create(&f2).unwrap().write_all(b"identical").unwrap();

        let m1 = std::fs::metadata(&f1).unwrap();
        let mtime1 = m1
            .modified()
            .unwrap()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();

        let m2 = std::fs::metadata(&f2).unwrap();
        let mtime2 = m2
            .modified()
            .unwrap()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();

        let group = DupGroupRecord {
            group_id: 1,
            size: 9,
            blake3_hash: [0u8; 32],
            members: vec![
                DupMemberRecord {
                    candidate: CandidateFile {
                        entry_id: 1,
                        path: f1.to_string_lossy().to_string(),
                        size: 9,
                        modified_at: mtime1,
                        created_at: 0,
                        flags: 0,
                        file_id: None,
                    },
                    is_hardlink: false,
                    keep: true,
                },
                DupMemberRecord {
                    candidate: CandidateFile {
                        entry_id: 2,
                        path: f2.to_string_lossy().to_string(),
                        size: 9,
                        modified_at: mtime2,
                        created_at: 0,
                        flags: 0,
                        file_id: None,
                    },
                    is_hardlink: false,
                    keep: false,
                },
            ],
            reclaimable_bytes: 9,
        };

        let q_root = dir.join(".quarantine");
        let plan = build_dedupe_plan(&[group], Some(q_root)).expect("build dedupe plan");

        assert_eq!(plan.kind, BatchKind::Dedupe);
        assert_eq!(plan.items.len(), 1);
        assert_eq!(plan.items[0].path, f2);

        assert_eq!(plan.preconditions.len(), 1);
        assert_eq!(plan.preconditions[0].path, f1);
        assert_eq!(plan.preconditions[0].size_bytes, 9);
        assert_eq!(plan.preconditions[0].modified_at, mtime1 as i64);
    }
}
