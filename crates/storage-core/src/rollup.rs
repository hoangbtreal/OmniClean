//! Bottom-up directory size rollup and transactional `apply_size_delta`.

use rusqlite::{params, Connection, OptionalExtension};

use crate::db::GlobalDb;
use crate::error::IndexError;

/// Recompute `own_size`, `own_files`, `total_size`, `total_files`, and `total_dirs`
/// across all directories from deepest `depth` up to root (`depth = 0`).
///
/// Reparse-point directories (`flags & 1 != 0`) and entries with `flags & 3 != 0`
/// (reparse point or cloud-only placeholder) are excluded from size and file totals.
pub fn compute_full_rollup(conn: &mut Connection) -> Result<(), IndexError> {
    let tx = conn.transaction()?;

    tx.execute_batch(
        "
        UPDATE dir
        SET own_size = 0, own_files = 0, total_size = 0, total_files = 0, total_dirs = 0
        WHERE (flags & 1) != 0;

        UPDATE dir
        SET own_size = COALESCE((
                SELECT SUM(entry.size)
                FROM entry
                WHERE entry.dir_id = dir.id
                  AND entry.state = 'live'
                  AND (entry.flags & 19) = 0
            ), 0),
            own_files = COALESCE((
                SELECT COUNT(*)
                FROM entry
                WHERE entry.dir_id = dir.id
                  AND entry.state = 'live'
                  AND (entry.flags & 19) = 0
            ), 0)
        WHERE (flags & 1) = 0;
        ",
    )?;

    let max_depth: i64 =
        tx.query_row("SELECT COALESCE(MAX(depth), 0) FROM dir", [], |r| r.get(0))?;

    {
        let mut depth_stmt = tx.prepare_cached(
            "
            UPDATE dir
            SET total_size = CASE WHEN (flags & 1) = 0 THEN
                    own_size + COALESCE((SELECT SUM(c.total_size) FROM dir c WHERE c.parent_id = dir.id), 0)
                ELSE 0 END,
                total_files = CASE WHEN (flags & 1) = 0 THEN
                    own_files + COALESCE((SELECT SUM(c.total_files) FROM dir c WHERE c.parent_id = dir.id), 0)
                ELSE 0 END,
                total_dirs = CASE WHEN (flags & 1) = 0 THEN
                    COALESCE((SELECT COUNT(*) + SUM(c.total_dirs) FROM dir c WHERE c.parent_id = dir.id), 0)
                ELSE 0 END
            WHERE depth = ?1
            ",
        )?;

        for depth in (0..=max_depth).rev() {
            depth_stmt.execute(params![depth])?;
        }
    }

    tx.commit()?;
    Ok(())
}

/// Apply incremental `(d_size, d_files)` changes to `dir_id` (`own_*` and `total_*`)
/// and propagate `(d_size, d_files)` up through all ancestors in one transaction.
pub fn apply_size_delta(
    db: &GlobalDb,
    volume_key: &str,
    dir_id: i64,
    d_size: i64,
    d_files: i64,
) -> Result<(), IndexError> {
    let (_rec, mut conn) = db.open_volume_db(volume_key)?;
    apply_size_delta_conn(&mut conn, dir_id, d_size, d_files)
}

pub fn apply_size_delta_conn(
    conn: &mut Connection,
    dir_id: i64,
    d_size: i64,
    d_files: i64,
) -> Result<(), IndexError> {
    let tx = conn.transaction()?;

    let start_row: Option<(i64, i64)> = tx
        .query_row(
            "SELECT parent_id, flags FROM dir WHERE id = ?1",
            params![dir_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;

    let Some((first_parent, flags)) = start_row else {
        return Err(IndexError::DbWrite {
            detail: format!("apply_size_delta target dir_id {} does not exist", dir_id),
        });
    };

    if (flags & 1) != 0 {
        tx.commit()?;
        return Ok(());
    }

    tx.execute(
        "UPDATE dir
         SET own_size = own_size + ?1,
             own_files = own_files + ?2,
             total_size = total_size + ?1,
             total_files = total_files + ?2
         WHERE id = ?3",
        params![d_size, d_files, dir_id],
    )?;

    let mut cur_parent = first_parent;
    let mut visited = 0usize;
    while cur_parent > 0 {
        visited += 1;
        if visited > 4096 {
            return Err(IndexError::DbWrite {
                detail: "directory parent chain exceeded safety depth limit".to_string(),
            });
        }
        let next_parent: Option<i64> = tx
            .query_row(
                "SELECT parent_id FROM dir WHERE id = ?1",
                params![cur_parent],
                |r| r.get(0),
            )
            .optional()?;
        let Some(next_id) = next_parent else {
            break;
        };
        tx.execute(
            "UPDATE dir
             SET total_size = total_size + ?1,
                 total_files = total_files + ?2
             WHERE id = ?3 AND (flags & 1) = 0",
            params![d_size, d_files, cur_parent],
        )?;
        cur_parent = next_id;
    }

    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_global;
    use crate::scan::{scan_volume_with_source, CancelToken, ScanOptions, TraversalSource};
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn sandbox(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("myoffice_rollup_{}_{}", tag, nanos));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    struct SplitMix64(u64);
    impl SplitMix64 {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }
        fn range(&mut self, max_excl: u64) -> u64 {
            self.next() % max_excl.max(1)
        }
    }

    #[test]
    fn s01_ac_04_rollup_satisfies_tree_invariant_and_excludes_cloud_and_reparse() {
        let root = sandbox("ac04");
        let data_dir = root.join("data");
        let tree = root.join("tree");
        let sub_a = tree.join("a");
        let sub_b = sub_a.join("b");
        fs::create_dir_all(&sub_b).expect("create sub_b");
        fs::write(tree.join("r.bin"), vec![1u8; 100]).expect("write r.bin");
        fs::write(sub_a.join("a1.bin"), vec![1u8; 250]).expect("write a1.bin");
        fs::write(sub_b.join("b1.bin"), vec![1u8; 400]).expect("write b1.bin");

        let gdb = open_global(&data_dir).expect("open_global");
        let src = TraversalSource::for_root(&tree);
        let summary = scan_volume_with_source(
            &gdb,
            "C:",
            &src,
            ScanOptions::default(),
            &CancelToken::new(),
            &|_| {},
        )
        .expect("scan");

        let (_rec, mut conn) = gdb.open_volume_db("C:").expect("open vol db");
        // Add flagged cloud placeholder (flag 2) and reparse file (flag 1) + reparse dir (flag 1)
        conn.execute(
            "INSERT INTO entry (dir_id, name, size, created_at, modified_at, ext, kind, flags, state)
             VALUES (1, 'cloud.docx', 999999, 10, 10, 'docx', 'doc', 2, 'live')",
            [],
        )
        .expect("insert cloud entry");
        conn.execute(
            "INSERT INTO entry (dir_id, name, size, created_at, modified_at, ext, kind, flags, state)
             VALUES (1, 'link.dat', 888888, 10, 10, 'dat', 'other', 1, 'live')",
            [],
        )
        .expect("insert symlink entry");
        conn.execute(
            "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags)
             VALUES (99, 1, 'junc', 'tree\\junc', 1, 10, 1)",
            [],
        )
        .expect("insert reparse dir");

        compute_full_rollup(&mut conn).expect("re-rollup");

        let (root_size, root_files, root_dirs): (i64, i64, i64) = conn
            .query_row(
                "SELECT total_size, total_files, total_dirs FROM dir WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .expect("query root");

        assert_eq!(root_size, 750);
        assert_eq!(summary.bytes, 750);
        assert_eq!(root_files, 3);
        // 2 real subdirs (a, b) + 1 reparse child dir (junc) = 3 child dirs
        assert_eq!(root_dirs, 3);

        // Zero invariant violations across every directory in tree
        let violations: i64 = conn
            .query_row(
                "
                SELECT COUNT(*) FROM dir d
                WHERE (d.flags & 1) = 0 AND (
                    d.total_size != d.own_size + COALESCE((SELECT SUM(c.total_size) FROM dir c WHERE c.parent_id = d.id), 0)
                    OR d.total_files != d.own_files + COALESCE((SELECT SUM(c.total_files) FROM dir c WHERE c.parent_id = d.id), 0)
                    OR d.total_dirs != COALESCE((SELECT COUNT(*) + SUM(c.total_dirs) FROM dir c WHERE c.parent_id = d.id), 0)
                )
                ",
                [],
                |r| r.get(0),
            )
            .expect("check invariant");
        assert_eq!(violations, 0);
    }

    #[test]
    fn s01_ac_09_apply_size_delta_matches_full_recompute_property_test() {
        let root = sandbox("ac09");
        let gdb = open_global(&root).expect("open_global");
        let rec = gdb.ensure_volume_record("C:", "ntfs").expect("ensure vol");
        let (new_path, mut conn) = gdb.create_new_volume_db(rec.id).expect("create vol db");

        let mut rng = SplitMix64(0x5019_AC09_2026_u64);
        let dir_count = 40i64;
        {
            let tx = conn.transaction().expect("dir tx");
            tx.execute(
                "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags)
                 VALUES (1, 0, 'C:', 'C:\\', 0, 100, 0)",
                [],
            )
            .expect("insert root");
            let mut depths = vec![0i64; (dir_count + 1) as usize];
            let mut paths = vec![String::new(); (dir_count + 1) as usize];
            paths[1] = "C:\\".to_string();
            for id in 2..=dir_count {
                let parent_id = 1 + (rng.range((id - 1) as u64) as i64);
                let depth = depths[parent_id as usize] + 1;
                depths[id as usize] = depth;
                let path = format!("{}d_{}", paths[parent_id as usize], id);
                paths[id as usize] = format!("{}\\", path);
                tx.execute(
                    "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags)
                     VALUES (?1, ?2, ?3, ?4, ?5, 100, 0)",
                    params![id, parent_id, format!("d_{}", id), path, depth],
                )
                .expect("insert dir");
            }
            // Initial files
            for f in 0..80i64 {
                let d_id = 1 + (rng.range(dir_count as u64) as i64);
                let sz = (100 + rng.range(10_000)) as i64;
                tx.execute(
                    "INSERT INTO entry (dir_id, name, size, created_at, modified_at, ext, kind, flags, state)
                     VALUES (?1, ?2, ?3, 100, 100, 'bin', 'other', 0, 'live')",
                    params![d_id, format!("init_{}.bin", f), sz],
                )
                .expect("insert init entry");
            }
            tx.commit().expect("commit init");
        }
        compute_full_rollup(&mut conn).expect("initial rollup");
        gdb.swap_new_volume_db(&rec, &new_path, conn)
            .expect("swap db");
        gdb.set_volume_scan_state("C:", "complete", Some(100))
            .expect("set complete");

        // Apply 200 random delta mutations (create / resize / delete)
        let mut live_items: Vec<(i64, i64, i64)> = {
            let (_r, c) = gdb.open_volume_db("C:").expect("open for list");
            let mut stmt = c
                .prepare("SELECT id, dir_id, size FROM entry WHERE state = 'live'")
                .expect("prep list");
            let rows = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .expect("query list");
            rows.map(|r| r.expect("row")).collect()
        };

        for step in 0..200u64 {
            let op = rng.range(3);
            if op == 0 || live_items.is_empty() {
                let dir_id = 1 + (rng.range(dir_count as u64) as i64);
                let sz = (1 + rng.range(50_000)) as i64;
                let new_id: i64 = {
                    let (_r, c) = gdb.open_volume_db("C:").expect("open insert");
                    c.execute(
                        "INSERT INTO entry (dir_id, name, size, created_at, modified_at, ext, kind, flags, state)
                         VALUES (?1, ?2, ?3, 101, 101, 'dat', 'other', 0, 'live')",
                        params![dir_id, format!("mut_{}.dat", step), sz],
                    )
                    .expect("insert mut");
                    c.last_insert_rowid()
                };
                apply_size_delta(&gdb, "C:", dir_id, sz, 1).expect("delta add");
                live_items.push((new_id, dir_id, sz));
            } else if op == 1 {
                let idx = rng.range(live_items.len() as u64) as usize;
                let (eid, dir_id, old_sz) = live_items[idx];
                let new_sz = (1 + rng.range(80_000)) as i64;
                {
                    let (_r, c) = gdb.open_volume_db("C:").expect("open resize");
                    c.execute(
                        "UPDATE entry SET size = ?1 WHERE id = ?2",
                        params![new_sz, eid],
                    )
                    .expect("resize mut");
                }
                apply_size_delta(&gdb, "C:", dir_id, new_sz - old_sz, 0).expect("delta resize");
                live_items[idx].2 = new_sz;
            } else {
                let idx = rng.range(live_items.len() as u64) as usize;
                let (eid, dir_id, old_sz) = live_items.swap_remove(idx);
                {
                    let (_r, c) = gdb.open_volume_db("C:").expect("open delete");
                    c.execute(
                        "UPDATE entry SET state = 'deleted' WHERE id = ?1",
                        params![eid],
                    )
                    .expect("delete mut");
                }
                apply_size_delta(&gdb, "C:", dir_id, -old_sz, -1).expect("delta delete");
            }
        }

        // Snapshot incremental dir totals, recompute from scratch, assert exact equality for all 40 dirs
        let (_r, mut conn) = gdb.open_volume_db("C:").expect("open compare");
        let snapshot_before = |c: &Connection| -> Vec<(i64, i64, i64, i64, i64, i64)> {
            let mut st = c
                .prepare("SELECT id, own_size, own_files, total_size, total_files, total_dirs FROM dir ORDER BY id")
                .expect("prep snap");
            st.query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            })
            .expect("map snap")
            .map(|x| x.expect("row"))
            .collect()
        };

        let incremental_state = snapshot_before(&conn);
        compute_full_rollup(&mut conn).expect("recompute rollup from scratch");
        let recomputed_state = snapshot_before(&conn);
        assert_eq!(incremental_state, recomputed_state);
    }
}
