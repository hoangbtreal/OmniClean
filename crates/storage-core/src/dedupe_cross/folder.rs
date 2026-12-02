//! Cross-volume exact duplicate folder detection and cleanup (Merkle-tree bottom-up).
//!
//! Computes 100% identical folders from existing `dupx_member` results in `dup_cross.db`
//! without re-hashing any files, using a bottom-up BLAKE3 Merkle tree verified against
//! direct filesystem entries so zero false positives can ever occur.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use rayon::prelude::*;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::action::manifest::BatchKind;
use crate::action::plan::{create_plan, Plan, PlanRequest};
use crate::error::DupxError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DupxFolderCopy {
    pub seq: u32,
    pub volume_key: String,
    pub path: String,
    pub file_count: u64,
    pub total_bytes: u64,
    pub keep: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DupxFolderGroup {
    pub folder_group_id: usize,
    pub folder_name: String,
    pub total_bytes: u64,
    pub file_count: u64,
    pub reclaimable_bytes: u64,
    pub copies: Vec<DupxFolderCopy>,
}

#[derive(Debug, Clone)]
struct DirDirectFile {
    name_lower: String,
    group_id: i64,
    size: u64,
}

#[derive(Debug, Clone)]
struct FolderMerkle {
    hash: [u8; 32],
    file_count: u64,
    total_bytes: u64,
    volume_key: String,
}

fn path_depth(p: &str) -> usize {
    Path::new(p).components().count()
}

fn normalize_dir_key(p: &Path) -> String {
    let s = p.to_string_lossy().to_string();
    if s.len() > 3 && (s.ends_with('\\') || s.ends_with('/')) {
        s.trim_end_matches(['\\', '/']).to_string()
    } else {
        s
    }
}

/// Scans `dup_cross.db` for a completed run and identifies 100% identical folders.
pub fn query_dupx_duplicate_folders(
    conn: &Connection,
    run_id: i64,
    prefer_volumes: &[String],
) -> Result<Vec<DupxFolderGroup>, DupxError> {
    // 1. Load all duplicate members for this run in a single query
    let mut dir_files: HashMap<String, Vec<DirDirectFile>> = HashMap::new();
    let mut dir_volume: HashMap<String, String> = HashMap::new();
    let mut all_dirs: HashSet<String> = HashSet::new();

    {
        let mut stmt = conn
            .prepare(
                "SELECT group_id, volume_key, path, size
                 FROM dupx_member WHERE run_id = ?1;",
            )
            .map_err(|e| DupxError::Internal(e.to_string()))?;

        let rows = stmt
            .query_map(params![run_id], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)? as u64,
                ))
            })
            .map_err(|e| DupxError::Internal(e.to_string()))?;

        for (gid, vol_key, path_str, size) in rows.flatten() {
            let p = Path::new(&path_str);
            let file_name = match p.file_name().and_then(|n| n.to_str()) {
                Some(n) => n.to_lowercase(),
                None => continue,
            };
            let parent = match p.parent() {
                Some(par) => par,
                None => continue,
            };

            let dir_key = normalize_dir_key(parent);
            // Skip volume roots like "C:\"
            if dir_key.len() <= 3 {
                continue;
            }

            dir_volume
                .entry(dir_key.clone())
                .or_insert_with(|| vol_key.clone());
            dir_files
                .entry(dir_key.clone())
                .or_default()
                .push(DirDirectFile {
                    name_lower: file_name,
                    group_id: gid,
                    size,
                });

            // Also register ancestor directories up to volume root so nested folder trees can roll up
            let mut cur = parent;
            while let Some(anc) = cur.parent() {
                let anc_key = normalize_dir_key(anc);
                if anc_key.len() <= 3 {
                    break;
                }
                dir_volume
                    .entry(anc_key.clone())
                    .or_insert_with(|| vol_key.clone());
                all_dirs.insert(anc_key);
                cur = anc;
            }
            all_dirs.insert(dir_key);
        }
    }

    if all_dirs.is_empty() {
        return Ok(Vec::new());
    }

    // 2. Bucket directories by depth descending (bottom-up Merkle computation)
    let mut by_depth: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for d in all_dirs {
        let depth = path_depth(&d);
        by_depth.entry(depth).or_default().push(d);
    }

    let mut merkle_map: HashMap<String, FolderMerkle> = HashMap::new();

    for (_depth, dirs_at_depth) in by_depth.into_iter().rev() {
        // Compute Merkle hashes in parallel across directories at this depth
        let computed: Vec<(String, FolderMerkle)> = dirs_at_depth
            .par_iter()
            .filter_map(|dir_key| {
                let dir_path = Path::new(dir_key);
                let entries = fs::read_dir(dir_path).ok()?;

                let mut actual_files: Vec<String> = Vec::new();
                let mut actual_subdirs: Vec<String> = Vec::new();

                for entry in entries.flatten() {
                    let ft = match entry.file_type() {
                        Ok(t) => t,
                        Err(_) => return None,
                    };
                    if ft.is_symlink() {
                        // Never fold symlinked directories into exact folder duplicates
                        return None;
                    }
                    let name_lower = entry.file_name().to_string_lossy().to_lowercase();
                    if ft.is_dir() {
                        actual_subdirs.push(name_lower);
                    } else if ft.is_file() {
                        actual_files.push(name_lower);
                    }
                }

                // Empty folders are not deduplicated here
                if actual_files.is_empty() && actual_subdirs.is_empty() {
                    return None;
                }

                // Verify 100% of direct files are in `dir_files`
                let known_files = dir_files.get(dir_key);
                let mut matched_file_entries: Vec<(&str, i64, u64)> = Vec::new();
                let mut total_bytes = 0u64;
                let mut total_file_count = 0u64;

                if !actual_files.is_empty() {
                    let kf = known_files?;
                    if kf.len() != actual_files.len() {
                        return None;
                    }
                    let mut map_by_name: HashMap<&str, (i64, u64)> =
                        HashMap::with_capacity(kf.len());
                    for f in kf {
                        map_by_name.insert(&f.name_lower, (f.group_id, f.size));
                    }
                    for af in &actual_files {
                        let &(gid, sz) = map_by_name.get(af.as_str())?;
                        matched_file_entries.push((af.as_str(), gid, sz));
                        total_bytes += sz;
                        total_file_count += 1;
                    }
                }

                // Verify 100% of direct subdirectories already have a FolderMerkle
                let mut matched_subdir_entries: Vec<(String, FolderMerkle)> =
                    Vec::with_capacity(actual_subdirs.len());
                for sub_name in &actual_subdirs {
                    let sub_path = dir_path.join(sub_name);
                    let sub_key = normalize_dir_key(&sub_path);
                    let sub_merkle = merkle_map.get(&sub_key)?;
                    total_bytes += sub_merkle.total_bytes;
                    total_file_count += sub_merkle.file_count;
                    matched_subdir_entries.push((sub_name.clone(), sub_merkle.clone()));
                }

                if total_file_count == 0 || total_bytes == 0 {
                    return None;
                }

                // Compute deterministic BLAKE3 Merkle hash for this folder
                matched_file_entries.sort_by(|a, b| a.0.cmp(b.0));
                matched_subdir_entries.sort_by(|a, b| a.0.cmp(&b.0));

                let mut hasher = blake3::Hasher::new();
                hasher.update(b"OMNICLEAN_FOLDER_V1");
                for (fname, gid, sz) in matched_file_entries {
                    hasher.update(b"F");
                    hasher.update(fname.as_bytes());
                    hasher.update(&gid.to_le_bytes());
                    hasher.update(&sz.to_le_bytes());
                }
                for (dname, dm) in matched_subdir_entries {
                    hasher.update(b"D");
                    hasher.update(dname.as_bytes());
                    hasher.update(&dm.hash);
                }
                let hash = *hasher.finalize().as_bytes();
                let vol_key = dir_volume.get(dir_key)?.clone();

                Some((
                    dir_key.clone(),
                    FolderMerkle {
                        hash,
                        file_count: total_file_count,
                        total_bytes,
                        volume_key: vol_key,
                    },
                ))
            })
            .collect();

        for (k, v) in computed {
            merkle_map.insert(k, v);
        }
    }

    // 3. Group directories with identical Merkle hash
    let mut groups_by_hash: HashMap<[u8; 32], Vec<(String, FolderMerkle)>> = HashMap::new();
    for (dir_key, merkle) in &merkle_map {
        groups_by_hash
            .entry(merkle.hash)
            .or_default()
            .push((dir_key.clone(), merkle.clone()));
    }

    // Keep only hashes with >= 2 duplicate folders
    let mut dup_dir_set: HashSet<String> = HashSet::new();
    let mut raw_groups: Vec<Vec<(String, FolderMerkle)>> = Vec::new();
    for (_h, list) in groups_by_hash {
        if list.len() >= 2 {
            for (d, _) in &list {
                dup_dir_set.insert(d.clone());
            }
            raw_groups.push(list);
        }
    }

    // 4. Outermost filtering: skip groups whose copies all have a parent in `dup_dir_set`
    let prefer_upper: Vec<String> = prefer_volumes.iter().map(|v| v.to_uppercase()).collect();
    let mut result_groups: Vec<DupxFolderGroup> = Vec::new();

    for mut copies_raw in raw_groups {
        let all_have_dup_parent = copies_raw.iter().all(|(d, _)| {
            if let Some(par) = Path::new(d).parent() {
                let par_key = normalize_dir_key(par);
                dup_dir_set.contains(&par_key)
            } else {
                false
            }
        });
        if all_have_dup_parent {
            continue;
        }

        copies_raw.sort_by(|a, b| a.0.cmp(&b.0));

        // Determine which copy to keep
        let mut keep_idx = 0usize;
        if !prefer_upper.is_empty() {
            if let Some(pos) = copies_raw
                .iter()
                .position(|(_, m)| prefer_upper.contains(&m.volume_key.to_uppercase()))
            {
                keep_idx = pos;
            }
        }

        let first_m = &copies_raw[0].1;
        let total_bytes = first_m.total_bytes;
        let file_count = first_m.file_count;
        let folder_name = Path::new(&copies_raw[0].0)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| copies_raw[0].0.clone());

        let copies: Vec<DupxFolderCopy> = copies_raw
            .into_iter()
            .enumerate()
            .map(|(i, (path, m))| DupxFolderCopy {
                seq: i as u32,
                volume_key: m.volume_key,
                path,
                file_count: m.file_count,
                total_bytes: m.total_bytes,
                keep: i == keep_idx,
            })
            .collect();

        let delete_count = copies.iter().filter(|c| !c.keep).count() as u64;
        let reclaimable_bytes = total_bytes * delete_count;

        result_groups.push(DupxFolderGroup {
            folder_group_id: 0, // assigned after sorting
            folder_name,
            total_bytes,
            file_count,
            reclaimable_bytes,
            copies,
        });
    }

    // Sort by reclaimable_bytes DESC
    result_groups.sort_by_key(|group| std::cmp::Reverse(group.reclaimable_bytes));
    for (idx, g) in result_groups.iter_mut().enumerate() {
        g.folder_group_id = idx + 1;
    }

    Ok(result_groups)
}

/// Builds S04 Action Plans (using `vault` policy for instant folder move) for selected duplicate folder paths.
pub fn dupx_make_folder_plans(
    delete_paths: &[String],
    custom_quarantine_base: Option<PathBuf>,
) -> Result<Vec<Plan>, DupxError> {
    let mut by_vol: HashMap<String, Vec<PathBuf>> = HashMap::new();

    for p_str in delete_paths {
        let p = Path::new(p_str);
        if !p.is_dir() {
            return Err(DupxError::MemberChangedOrMissing {
                path: p_str.clone(),
            });
        }
        let vol_key = p_str
            .get(0..2)
            .map(|s| s.to_uppercase())
            .unwrap_or_else(|| "C:".to_string());
        by_vol
            .entry(vol_key)
            .or_default()
            .push(PathBuf::from(p_str));
    }

    let mut plans = Vec::new();
    let mut sorted_vols: Vec<String> = by_vol.keys().cloned().collect();
    sorted_vols.sort();

    for vol in sorted_vols {
        let paths = by_vol.remove(&vol).unwrap_or_default();
        if paths.is_empty() {
            continue;
        }
        let req = PlanRequest {
            kind: BatchKind::Dedupe,
            paths,
            policy: Some("vault".to_string()),
            custom_base: custom_quarantine_base.clone(),
            preconditions: None,
        };
        let plan = create_plan(req).map_err(DupxError::Action)?;
        plans.push(plan);
    }

    Ok(plans)
}

/// Removes files inside deleted folders from `dup_cross.db` so the file-level view stays clean.
pub fn dupx_prune_deleted_folders(
    conn: &mut Connection,
    run_id: i64,
    deleted_folder_paths: &[String],
) -> Result<usize, DupxError> {
    if deleted_folder_paths.is_empty() {
        return Ok(0);
    }

    let prefixes: Vec<String> = deleted_folder_paths
        .iter()
        .map(|p| {
            let trimmed = p.trim_end_matches(['\\', '/']).to_lowercase();
            format!("{}\\", trimmed)
        })
        .collect();

    let tx = conn
        .transaction()
        .map_err(|e| DupxError::Internal(e.to_string()))?;

    let mut to_delete: Vec<(i64, u32)> = Vec::new();
    let mut affected_groups: HashSet<i64> = HashSet::new();

    {
        let mut stmt = tx
            .prepare("SELECT group_id, seq, path FROM dupx_member WHERE run_id = ?1;")
            .map_err(|e| DupxError::Internal(e.to_string()))?;
        let rows = stmt
            .query_map(params![run_id], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)? as u32,
                    r.get::<_, String>(2)?,
                ))
            })
            .map_err(|e| DupxError::Internal(e.to_string()))?;

        for (gid, seq, path) in rows.flatten() {
            let p_lower = path.to_lowercase();
            if prefixes.iter().any(|pref| p_lower.starts_with(pref)) {
                to_delete.push((gid, seq));
                affected_groups.insert(gid);
            }
        }
    }

    let pruned_count = to_delete.len();
    if pruned_count > 0 {
        {
            let mut del_stmt = tx
                .prepare(
                    "DELETE FROM dupx_member WHERE run_id = ?1 AND group_id = ?2 AND seq = ?3;",
                )
                .map_err(|e| DupxError::Internal(e.to_string()))?;
            for (gid, seq) in &to_delete {
                del_stmt
                    .execute(params![run_id, gid, *seq as i64])
                    .map_err(|e| DupxError::Internal(e.to_string()))?;
            }
        }

        // Recompute member counts / reclaimable for affected groups, or delete if < 2 members remain
        for gid in affected_groups {
            let (remaining, unkept, size): (i64, i64, i64) = tx
                .query_row(
                    "SELECT count(*), COALESCE(sum(CASE WHEN keep = 0 THEN 1 ELSE 0 END), 0), COALESCE(max(size), 0)
                     FROM dupx_member WHERE run_id = ?1 AND group_id = ?2;",
                    params![run_id, gid],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .unwrap_or((0, 0, 0));

            if remaining < 2 {
                let _ = tx.execute(
                    "DELETE FROM dupx_member WHERE run_id = ?1 AND group_id = ?2;",
                    params![run_id, gid],
                );
                let _ = tx.execute(
                    "DELETE FROM dupx_group WHERE run_id = ?1 AND group_id = ?2;",
                    params![run_id, gid],
                );
            } else {
                let new_reclaim = unkept * size;
                let _ = tx.execute(
                    "UPDATE dupx_group SET members = ?1, reclaimable = ?2 WHERE run_id = ?3 AND group_id = ?4;",
                    params![remaining, new_reclaim, run_id, gid],
                );
            }
        }
    }

    tx.commit()
        .map_err(|e| DupxError::Internal(e.to_string()))?;

    Ok(pruned_count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dedupe_cross::db::{create_dupx_run, open_cross_db};
    use std::fs::File;
    use std::io::Write;

    #[allow(clippy::disallowed_methods)]
    fn remove_test_sandbox(path: &std::path::Path) {
        let _ = fs::remove_dir_all(path);
    }

    #[test]
    fn test_exact_duplicate_folder_merkle_detection_and_prune() {
        let base = std::env::temp_dir().join(format!("s05b_folder_test_{}", std::process::id()));
        remove_test_sandbox(&base);

        // Folder A (2 files + 1 subdir)
        let dir_a = base.join("E_drive/Project_A");
        let dir_a_sub = dir_a.join("docs");
        fs::create_dir_all(&dir_a_sub).unwrap();
        File::create(dir_a.join("main.pdf"))
            .unwrap()
            .write_all(b"pdf_data")
            .unwrap();
        File::create(dir_a_sub.join("spec.txt"))
            .unwrap()
            .write_all(b"spec_data")
            .unwrap();

        // Folder B (100% identical to Folder A)
        let dir_b = base.join("D_drive/Backup_Project_A");
        let dir_b_sub = dir_b.join("docs");
        fs::create_dir_all(&dir_b_sub).unwrap();
        File::create(dir_b.join("main.pdf"))
            .unwrap()
            .write_all(b"pdf_data")
            .unwrap();
        File::create(dir_b_sub.join("spec.txt"))
            .unwrap()
            .write_all(b"spec_data")
            .unwrap();

        // Folder C (has 1 extra unique file -> MUST NOT match A/B!)
        let dir_c = base.join("D_drive/Modified_Project_A");
        let dir_c_sub = dir_c.join("docs");
        fs::create_dir_all(&dir_c_sub).unwrap();
        File::create(dir_c.join("main.pdf"))
            .unwrap()
            .write_all(b"pdf_data")
            .unwrap();
        File::create(dir_c_sub.join("spec.txt"))
            .unwrap()
            .write_all(b"spec_data")
            .unwrap();
        File::create(dir_c.join("extra_unique.txt"))
            .unwrap()
            .write_all(b"unique")
            .unwrap();

        let mut conn = open_cross_db(&base.join("dup_cross.db")).unwrap();
        let run_id = create_dupx_run(&conn, "{}").unwrap();

        // Insert dupx_group and dupx_member for main.pdf (group 1) and spec.txt (group 2)
        conn.execute(
            "INSERT INTO dupx_group (run_id, group_id, size, full, members, volumes, reclaimable) VALUES (?1, 1, 8, zeroblob(32), 3, 2, 16);",
            params![run_id],
        ).unwrap();
        conn.execute(
            "INSERT INTO dupx_group (run_id, group_id, size, full, members, volumes, reclaimable) VALUES (?1, 2, 9, zeroblob(32), 3, 2, 18);",
            params![run_id],
        ).unwrap();

        let members = [
            (1, 0, "E:", dir_a.join("main.pdf"), 8, 1),
            (1, 1, "D:", dir_b.join("main.pdf"), 8, 0),
            (1, 2, "D:", dir_c.join("main.pdf"), 8, 0),
            (2, 0, "E:", dir_a_sub.join("spec.txt"), 9, 1),
            (2, 1, "D:", dir_b_sub.join("spec.txt"), 9, 0),
            (2, 2, "D:", dir_c_sub.join("spec.txt"), 9, 0),
        ];

        for (gid, seq, vol, p, sz, keep) in members {
            conn.execute(
                "INSERT INTO dupx_member (run_id, group_id, seq, volume_key, path, size, created_at, modified_at, flags, keep)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, 0, 0, ?7);",
                params![run_id, gid, seq, vol, p.to_string_lossy().to_string(), sz, keep],
            ).unwrap();
        }

        let folder_groups =
            query_dupx_duplicate_folders(&conn, run_id, &["E:".to_string()]).unwrap();
        // Top-level Project_A and Backup_Project_A must match! Modified_Project_A must NOT!
        // Note: docs subfolder in Modified_Project_A IS identical to docs in A & B, so docs group has 3 copies, while A & B parent group has 2 copies.
        let top_group = folder_groups
            .iter()
            .find(|g| g.file_count == 2 && g.total_bytes == 17)
            .expect("Outermost Project_A <-> Backup_Project_A group found");
        assert_eq!(top_group.copies.len(), 2);
        assert!(top_group
            .copies
            .iter()
            .any(|c| c.volume_key == "E:" && c.keep));
        assert!(top_group
            .copies
            .iter()
            .any(|c| c.volume_key == "D:" && !c.keep));

        // Prune Backup_Project_A
        let pruned =
            dupx_prune_deleted_folders(&mut conn, run_id, &[dir_b.to_string_lossy().to_string()])
                .unwrap();
        assert_eq!(pruned, 2);

        remove_test_sandbox(&base);
    }
}
