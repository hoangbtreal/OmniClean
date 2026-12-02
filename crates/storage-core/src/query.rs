//! Read-only index queries (`treemap_children`, `top_files`, `dir_summary`).

use rusqlite::{params, OptionalExtension};
use serde::Serialize;

use crate::db::GlobalDb;
use crate::error::IndexError;

pub const OTHER_BUCKET_NODE_ID: i64 = -1;
pub const OTHER_BUCKET_NODE_NAME: &str = "(các mục nhỏ khác)";

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct TreemapNode {
    pub id: i64,
    pub name: String,
    pub size: i64,
    pub files: i64,
    pub is_dir: bool,
    pub kind: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct FileHit {
    pub id: i64,
    pub dir_id: i64,
    pub name: String,
    pub dir_path: String,
    pub size: i64,
    pub ext: Option<String>,
    pub kind: Option<String>,
    pub modified_at: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DirSummary {
    pub id: i64,
    pub parent_id: i64,
    pub name: String,
    pub path: String,
    pub depth: i64,
    pub modified_at: i64,
    pub flags: i64,
    pub own_size: i64,
    pub own_files: i64,
    pub total_size: i64,
    pub total_files: i64,
    pub total_dirs: i64,
}

/// Return top `max_nodes` immediate children (subdirs + direct live files) sorted by
/// descending size, collapsing any remainder into a single `(các mục nhỏ khác)` node
/// (`id = -1`) so the sum of returned node sizes equals `total_size` of `dir_id` with zero error.
pub fn treemap_children(
    db: &GlobalDb,
    volume_key: &str,
    dir_id: Option<i64>,
    max_nodes: usize,
) -> Result<Vec<TreemapNode>, IndexError> {
    if max_nodes == 0 {
        return Ok(Vec::new());
    }

    let (_rec, conn) = db.open_volume_db(volume_key)?;

    let target_dir_id: i64 = match dir_id {
        Some(id) => id,
        None => conn
            .query_row("SELECT id FROM dir WHERE parent_id = 0 LIMIT 1", [], |r| {
                r.get(0)
            })
            .optional()?
            .ok_or_else(|| IndexError::IndexNotReady {
                volume_key: volume_key.to_string(),
            })?,
    };

    let (parent_total_size, parent_total_files): (i64, i64) = conn
        .query_row(
            "SELECT total_size, total_files FROM dir WHERE id = ?1",
            params![target_dir_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| IndexError::DbWrite {
            detail: format!("dir_id {} not found", target_dir_id),
        })?;

    let fetch_limit = max_nodes as i64;
    let mut nodes: Vec<TreemapNode> = Vec::with_capacity(max_nodes.min(512) * 2);

    {
        let mut dir_stmt = conn.prepare_cached(
            "SELECT id, name, total_size, total_files
             FROM dir
             WHERE parent_id = ?1 AND total_size > 0
             ORDER BY total_size DESC
             LIMIT ?2",
        )?;
        let rows = dir_stmt.query_map(params![target_dir_id, fetch_limit], |r| {
            Ok(TreemapNode {
                id: r.get(0)?,
                name: r.get(1)?,
                size: r.get(2)?,
                files: r.get(3)?,
                is_dir: true,
                kind: None,
            })
        })?;
        for row in rows {
            nodes.push(row?);
        }
    }

    {
        let mut entry_stmt = conn.prepare_cached(
            "SELECT id, name, size, kind
             FROM entry
             WHERE dir_id = ?1 AND state = 'live' AND (flags & 3) = 0 AND size > 0
             ORDER BY size DESC
             LIMIT ?2",
        )?;
        let rows = entry_stmt.query_map(params![target_dir_id, fetch_limit], |r| {
            Ok(TreemapNode {
                id: r.get(0)?,
                name: r.get(1)?,
                size: r.get(2)?,
                files: 1,
                is_dir: false,
                kind: r.get(3)?,
            })
        })?;
        for row in rows {
            nodes.push(row?);
        }
    }

    nodes.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));

    let sum_fetched: i64 = nodes.iter().map(|n| n.size).sum();
    if nodes.len() <= max_nodes && sum_fetched == parent_total_size {
        return Ok(nodes);
    }

    let keep_count = max_nodes.saturating_sub(1);
    if nodes.len() > keep_count {
        nodes.truncate(keep_count);
    }

    let kept_size: i64 = nodes.iter().map(|n| n.size).sum();
    let kept_files: i64 = nodes.iter().map(|n| n.files).sum();
    let rem_size = parent_total_size - kept_size;
    let rem_files = (parent_total_files - kept_files).max(0);

    if rem_size != 0 || nodes.is_empty() {
        nodes.push(TreemapNode {
            id: OTHER_BUCKET_NODE_ID,
            name: OTHER_BUCKET_NODE_NAME.to_string(),
            size: rem_size,
            files: rem_files,
            is_dir: false,
            kind: Some("other".to_string()),
        });
    }

    Ok(nodes)
}

/// Return top largest live non-placeholder, non-reparse files at or above `min_size`.
pub fn top_files(
    db: &GlobalDb,
    volume_key: &str,
    min_size: i64,
    limit: usize,
) -> Result<Vec<FileHit>, IndexError> {
    if limit == 0 {
        return Ok(Vec::new());
    }

    let (_rec, conn) = db.open_volume_db(volume_key)?;
    let threshold = min_size.max(0);
    let mut hits = Vec::with_capacity(limit.min(512));

    let mut stmt = if threshold >= 1_048_576 {
        // Aligns directly with partial index `idx_entry_big ON entry(size DESC) WHERE size > 1048576`
        conn.prepare_cached(
            "SELECT e.id, e.dir_id, e.name, d.path, e.size, e.ext, e.kind, e.modified_at
             FROM entry e
             JOIN dir d ON d.id = e.dir_id
             WHERE e.size > 1048576
               AND e.size >= ?1
               AND e.state = 'live'
               AND (e.flags & 3) = 0
             ORDER BY e.size DESC
             LIMIT ?2",
        )?
    } else {
        conn.prepare_cached(
            "SELECT e.id, e.dir_id, e.name, d.path, e.size, e.ext, e.kind, e.modified_at
             FROM entry e
             JOIN dir d ON d.id = e.dir_id
             WHERE e.size >= ?1
               AND e.state = 'live'
               AND (e.flags & 3) = 0
             ORDER BY e.size DESC
             LIMIT ?2",
        )?
    };

    let rows = stmt.query_map(params![threshold, limit as i64], |r| {
        Ok(FileHit {
            id: r.get(0)?,
            dir_id: r.get(1)?,
            name: r.get(2)?,
            dir_path: r.get(3)?,
            size: r.get(4)?,
            ext: r.get(5)?,
            kind: r.get(6)?,
            modified_at: r.get(7)?,
        })
    })?;

    for row in rows {
        hits.push(row?);
    }
    Ok(hits)
}

/// Return full metadata and rollup totals for a single directory.
pub fn dir_summary(db: &GlobalDb, volume_key: &str, dir_id: i64) -> Result<DirSummary, IndexError> {
    let (_rec, conn) = db.open_volume_db(volume_key)?;
    conn.query_row(
        "SELECT id, parent_id, name, path, depth, modified_at, flags,
                own_size, own_files, total_size, total_files, total_dirs
         FROM dir
         WHERE id = ?1",
        params![dir_id],
        |r| {
            Ok(DirSummary {
                id: r.get(0)?,
                parent_id: r.get(1)?,
                name: r.get(2)?,
                path: r.get(3)?,
                depth: r.get(4)?,
                modified_at: r.get(5)?,
                flags: r.get(6)?,
                own_size: r.get(7)?,
                own_files: r.get(8)?,
                total_size: r.get(9)?,
                total_files: r.get(10)?,
                total_dirs: r.get(11)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| IndexError::DbWrite {
        detail: format!("dir_id {} not found", dir_id),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_global;
    use crate::rollup::compute_full_rollup;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn sandbox(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("myoffice_query_{}_{}", tag, nanos));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn s01_ac_10_treemap_children_caps_max_nodes_and_sums_exact_total_size() {
        let root = sandbox("ac10");
        let gdb = open_global(&root).expect("open_global");
        let rec = gdb.ensure_volume_record("C:", "ntfs").expect("ensure vol");
        let (new_path, mut conn) = gdb.create_new_volume_db(rec.id).expect("create vol db");

        {
            let tx = conn.transaction().expect("seed tx");
            tx.execute(
                "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags)
                 VALUES (1, 0, 'C:', 'C:\\', 0, 100, 0)",
                [],
            )
            .expect("insert root");

            // 50 child directories under root, each with 1 file
            for d in 2..=51i64 {
                tx.execute(
                    "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags)
                     VALUES (?1, 1, ?2, ?3, 1, 100, 0)",
                    params![d, format!("sub_{:02}", d), format!("C:\\sub_{:02}", d)],
                )
                .expect("insert subdir");
                tx.execute(
                    "INSERT INTO entry (dir_id, name, size, created_at, modified_at, ext, kind, flags, state)
                     VALUES (?1, 'inner.dat', ?2, 100, 100, 'dat', 'other', 0, 'live')",
                    params![d, d * 10_000],
                )
                .expect("insert sub entry");
            }

            // 600 direct files under root (plus 1 big >2MB file)
            for f in 0..600i64 {
                let sz = if f == 0 { 5_000_000 } else { 1000 + f * 7 };
                tx.execute(
                    "INSERT INTO entry (dir_id, name, size, created_at, modified_at, ext, kind, flags, state)
                     VALUES (1, ?1, ?2, 100, 100, 'bin', 'other', 0, 'live')",
                    params![format!("root_f_{:04}.bin", f), sz],
                )
                .expect("insert root entry");
            }
            tx.commit().expect("commit seed");
        }

        compute_full_rollup(&mut conn).expect("rollup");
        gdb.swap_new_volume_db(&rec, &new_path, conn).expect("swap");
        gdb.set_volume_scan_state("C:", "complete", Some(100))
            .expect("set complete");

        let root_sum = dir_summary(&gdb, "C:", 1).expect("dir_summary root");
        let nodes = treemap_children(&gdb, "C:", None, 300).expect("treemap root");
        assert!(nodes.len() <= 300);
        assert_eq!(nodes.len(), 300);
        assert_eq!(nodes.last().map(|n| n.id), Some(OTHER_BUCKET_NODE_ID));
        assert_eq!(
            nodes.last().map(|n| n.name.as_str()),
            Some(OTHER_BUCKET_NODE_NAME)
        );
        let total_from_nodes: i64 = nodes.iter().map(|n| n.size).sum();
        assert_eq!(total_from_nodes, root_sum.total_size);

        // Check max_nodes = 1 edge case
        let single = treemap_children(&gdb, "C:", None, 1).expect("treemap max=1");
        assert_eq!(single.len(), 1);
        assert_eq!(single[0].size, root_sum.total_size);

        // Subdir with single item returns exact child with no summary bucket
        let sub_nodes = treemap_children(&gdb, "C:", Some(2), 300).expect("treemap sub 2");
        assert_eq!(sub_nodes.len(), 1);
        assert_eq!(sub_nodes[0].name, "inner.dat");
        assert_eq!(sub_nodes[0].size, 20_000);

        // Check top_files partial index query
        let big = top_files(&gdb, "C:", 1_048_576, 10).expect("top_files");
        assert_eq!(big.len(), 1);
        assert_eq!(big[0].size, 5_000_000);
        assert_eq!(big[0].dir_path, r"C:\");
    }
}
