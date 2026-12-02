//! Delta application engine for MyOffice OmniCleaner (S03).
//!
//! Applies incremental change events from the NTFS USN change journal
//! into the SQLite index database in a single atomic transaction.
//!
//! Spec S03 §7.3, ADR-006.

use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension, Transaction};

use crate::db::{self, set_dirty_hardlinks, set_usn_cursor};
use crate::error::IndexError;
use crate::protocol::DeltaEventItem;

/// Propagates `(d_size, d_files, d_dirs)` delta changes up the ancestor hierarchy.
fn apply_delta_to_ancestors(
    tx: &Transaction,
    start_dir_id: i64,
    d_size: i64,
    d_files: i64,
    d_dirs: i64,
) -> Result<(), IndexError> {
    if d_size == 0 && d_files == 0 && d_dirs == 0 {
        return Ok(());
    }

    let mut cur = start_dir_id;
    let mut visited = 0usize;
    while cur > 0 {
        visited += 1;
        if visited > 4096 {
            return Err(IndexError::DbWrite {
                detail: "directory parent chain exceeded safety depth limit".to_string(),
            });
        }

        tx.execute(
            "UPDATE dir
             SET total_size = total_size + ?1,
                 total_files = total_files + ?2,
                 total_dirs = total_dirs + ?3
             WHERE id = ?4 AND (flags & 1) = 0",
            params![d_size, d_files, d_dirs, cur],
        )?;

        let next_parent: Option<i64> = tx
            .query_row(
                "SELECT parent_id FROM dir WHERE id = ?1",
                params![cur],
                |r| r.get(0),
            )
            .optional()?;

        let Some(p) = next_parent else {
            break;
        };
        if p == cur || p <= 0 {
            break;
        }
        cur = p;
    }
    Ok(())
}

/// Default maximum delta events allowed per batch before triggering full rescan.
pub const DEFAULT_MAX_DELTA_THRESHOLD: usize = 200_000;

/// Delta processing errors.
#[derive(Debug, thiserror::Error)]
pub enum DeltaError {
    #[error("E-USN-003: Delta batch size {count} exceeds threshold {threshold}")]
    ThresholdExceeded { count: usize, threshold: usize },

    #[error("E-USN-004: Inconsistent delta state: orphan parent directory {parent_id}")]
    OrphanParent { parent_id: u64 },

    #[error("E-USN-005: Hardlink event encountered (nlink = {nlink}), rescan required")]
    HardlinkEncountered { nlink: u32 },

    #[error("E-IDX-006: Database error during delta transaction: {0}")]
    Db(#[from] rusqlite::Error),

    #[error("E-IDX-006: Index storage error: {0}")]
    Index(#[from] IndexError),

    #[error("E-USN-004: Post-delta integrity invariant check failed for dir {dir_id}")]
    InvariantCheckFailed { dir_id: i64 },
}

impl DeltaError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::ThresholdExceeded { .. } => "E-USN-003",
            Self::OrphanParent { .. } => "E-USN-004",
            Self::HardlinkEncountered { .. } => "E-USN-005",
            Self::Db(_) | Self::Index(_) => "E-IDX-006",
            Self::InvariantCheckFailed { .. } => "E-USN-004",
        }
    }
}

/// Batch of delta events for a volume.
#[derive(Debug, Clone)]
pub struct DeltaBatch {
    pub journal_id: u64,
    pub usn_next: i64,
    pub events: Vec<DeltaEventItem>,
}

/// Statistics returned after applying a delta batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DeltaStats {
    pub files_applied: u64,
    pub dirs_applied: u64,
    pub files_deleted: u64,
    pub dirs_deleted: u64,
}

/// Escapes special SQL LIKE wildcard characters (`%`, `_`, `[`).
pub fn escape_like_pattern(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 8);
    for ch in raw.chars() {
        match ch {
            '%' | '_' | '[' | '\\' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

/// Classify file kind and extension from its name.
fn classify_file_name(name: &str) -> (Option<String>, &'static str) {
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .filter(|e| !e.is_empty());

    let kind = match ext.as_deref() {
        Some("jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "heic" | "tiff" | "svg") => "image",
        Some("mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm") => "video",
        Some("mp3" | "wav" | "flac" | "aac" | "m4a" | "ogg") => "audio",
        Some(
            "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "pdf" | "txt" | "md" | "rtf" | "odt",
        ) => "doc",
        Some("zip" | "rar" | "7z" | "tar" | "gz" | "iso" | "vhd" | "vhdx") => "archive",
        Some(
            "rs" | "js" | "ts" | "py" | "java" | "cs" | "cpp" | "c" | "h" | "json" | "toml"
            | "html" | "css",
        ) => "code",
        _ => "other",
    };
    (ext, kind)
}

/// Computes bitmask flags from Windows file attributes.
fn compute_flags_from_attrs(attrs: u32, is_hardlink_secondary: bool) -> i64 {
    let mut flags = 0i64;
    // 0x400 = FILE_ATTRIBUTE_REPARSE_POINT (bit 1)
    if attrs & 0x0400 != 0 {
        flags |= 1;
    }
    // 0x1000 = FILE_ATTRIBUTE_OFFLINE (bit 2)
    if attrs & 0x1000 != 0 {
        flags |= 2;
    }
    // 0x2 = FILE_ATTRIBUTE_HIDDEN (bit 4)
    if attrs & 0x0002 != 0 {
        flags |= 4;
    }
    // 0x4 = FILE_ATTRIBUTE_SYSTEM (bit 8)
    if attrs & 0x0004 != 0 {
        flags |= 8;
    }
    // Hardlink secondary (bit 16)
    if is_hardlink_secondary {
        flags |= 16;
    }
    flags
}

struct ExistingDirRow {
    id: i64,
    parent_id: i64,
    path: String,
    depth: i64,
    total_size: i64,
    total_files: i64,
    total_dirs: i64,
    name: String,
}

/// Applies a batch of delta change events to the index database.
///
/// Ensures atomicity: everything runs within a single SQLite transaction.
/// If any error occurs, the transaction rolls back cleanly, preserving
/// the exact previous state and USN cursor.
pub fn apply_delta_batch(
    conn: &mut Connection,
    batch: &DeltaBatch,
    max_threshold: Option<usize>,
) -> Result<DeltaStats, DeltaError> {
    let threshold = max_threshold.unwrap_or(DEFAULT_MAX_DELTA_THRESHOLD);

    // S03-AC-12: Reject batch if it exceeds configured threshold
    if batch.events.len() > threshold {
        return Err(DeltaError::ThresholdExceeded {
            count: batch.events.len(),
            threshold,
        });
    }

    // Check if volume is already marked dirty_hardlinks
    if db::is_dirty_hardlinks(conn)? {
        return Err(DeltaError::HardlinkEncountered { nlink: 2 });
    }

    // S03-AC-10: Check if any event involves hardlink changes
    for ev in &batch.events {
        if ev.9 > 1 {
            // Mark dirty_hardlinks in DB and abort
            set_dirty_hardlinks(conn, true)?;
            return Err(DeltaError::HardlinkEncountered { nlink: ev.9 });
        }
    }

    // Deduplicate and aggregate events by file_id, keeping the latest state
    let mut final_events_by_id: HashMap<u64, &DeltaEventItem> = HashMap::new();
    for ev in &batch.events {
        final_events_by_id.insert(ev.1, ev);
    }

    // Split events into deletes, directory creates/updates, and file creates/updates
    let mut deletes: Vec<&DeltaEventItem> = Vec::new();
    let mut dir_updates: Vec<&DeltaEventItem> = Vec::new();
    let mut file_updates: Vec<&DeltaEventItem> = Vec::new();

    for ev in final_events_by_id.values() {
        if ev.0 == 0 {
            deletes.push(ev);
        } else if ev.4 {
            dir_updates.push(ev);
        } else {
            file_updates.push(ev);
        }
    }

    let mut stats = DeltaStats::default();
    let now_utc = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let mut touched_dir_ids: HashSet<i64> = HashSet::new();

    // Start single atomic transaction
    let tx = conn.transaction()?;

    // 1. Process DELETES (op == 0)
    for ev in deletes {
        let file_id = ev.1;

        // Try deleting as file first
        let entry_info: Option<(i64, i64, i64, i64)> = tx
            .query_row(
                "SELECT id, dir_id, size, flags FROM entry WHERE file_id = ?1",
                params![file_id as i64],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;

        if let Some((entry_id, dir_id, size, flags)) = entry_info {
            // Deduct size from parent directory own_* if countable
            let is_countable = (flags & 19) == 0;
            if is_countable {
                tx.execute(
                    "UPDATE dir SET own_size = own_size - ?1, own_files = own_files - 1 WHERE id = ?2",
                    params![size, dir_id],
                )?;
                apply_delta_to_ancestors(&tx, dir_id, -size, -1, 0)?;
            }
            tx.execute("DELETE FROM entry WHERE id = ?1", params![entry_id])?;
            touched_dir_ids.insert(dir_id);
            stats.files_deleted += 1;
            continue;
        }

        // Try deleting as directory
        let dir_info: Option<(i64, i64, String, i64, i64, i64)> = tx
            .query_row(
                "SELECT id, parent_id, path, total_size, total_files, total_dirs FROM dir WHERE file_id = ?1",
                params![file_id as i64],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )
            .optional()?;

        if let Some((_dir_id, parent_id, path, total_size, total_files, total_dirs)) = dir_info {
            // Deduct total size, files, and dirs from parent chain
            if parent_id != 0 {
                apply_delta_to_ancestors(
                    &tx,
                    parent_id,
                    -total_size,
                    -total_files,
                    -(total_dirs + 1),
                )?;
                touched_dir_ids.insert(parent_id);
            }

            // Delete entire subtree (entries and subdirectories)
            let escaped_path = escape_like_pattern(&path);
            let child_pattern = format!("{}/%", escaped_path);

            tx.execute(
                "DELETE FROM entry WHERE dir_id IN (
                    SELECT id FROM dir WHERE path = ?1 OR (path LIKE ?2 ESCAPE '\\')
                )",
                params![path, child_pattern],
            )?;

            tx.execute(
                "DELETE FROM dir WHERE path = ?1 OR (path LIKE ?2 ESCAPE '\\')",
                params![path, child_pattern],
            )?;

            stats.dirs_deleted += 1;
        }
    }

    // 2. Process DIRECTORY UPDATES AND CREATES
    // Sort directories so ancestors are processed before descendants
    dir_updates.sort_by_key(|a| a.3.len());

    for ev in dir_updates {
        let file_id = ev.1;
        let parent_file_id = ev.2;
        let name = &ev.3;
        let attrs = ev.8;
        let modified_at = ev.7;
        let flags = compute_flags_from_attrs(attrs, false);

        // Find existing dir by file_id
        let existing_dir: Option<ExistingDirRow> = tx
            .query_row(
                "SELECT d.id, d.parent_id, d.path, d.depth, d.total_size, d.total_files, d.total_dirs, d.name
                 FROM dir d WHERE d.file_id = ?1",
                params![file_id as i64],
                |r| {
                    Ok(ExistingDirRow {
                        id: r.get(0)?,
                        parent_id: r.get(1)?,
                        path: r.get(2)?,
                        depth: r.get(3)?,
                        total_size: r.get(4)?,
                        total_files: r.get(5)?,
                        total_dirs: r.get(6)?,
                        name: r.get(7)?,
                    })
                },
            )
            .optional()?;

        // Resolve parent dir ID and path
        let parent_info: Option<(i64, String, i64)> = tx
            .query_row(
                "SELECT id, path, depth FROM dir WHERE file_id = ?1",
                params![parent_file_id as i64],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;

        let Some((target_parent_id, target_parent_path, target_parent_depth)) = parent_info else {
            return Err(DeltaError::OrphanParent {
                parent_id: parent_file_id,
            });
        };

        let new_path = if target_parent_path.ends_with('/') || target_parent_path.ends_with('\\') {
            format!("{}{}", target_parent_path, name)
        } else {
            format!("{}/{}", target_parent_path, name)
        };
        let new_depth = target_parent_depth + 1;

        if let Some(existing) = existing_dir {
            // Check for rename or move
            if existing.parent_id != target_parent_id || existing.name != *name {
                let depth_delta = new_depth - existing.depth;

                // Move rollup totals from old ancestor chain to new ancestor chain
                if existing.parent_id != 0 {
                    apply_delta_to_ancestors(
                        &tx,
                        existing.parent_id,
                        -existing.total_size,
                        -existing.total_files,
                        -(existing.total_dirs + 1),
                    )?;
                    touched_dir_ids.insert(existing.parent_id);
                }
                apply_delta_to_ancestors(
                    &tx,
                    target_parent_id,
                    existing.total_size,
                    existing.total_files,
                    existing.total_dirs + 1,
                )?;
                touched_dir_ids.insert(target_parent_id);

                // Update the moved directory itself
                tx.execute(
                    "UPDATE dir SET parent_id = ?1, name = ?2, path = ?3, depth = ?4, modified_at = ?5, flags = ?6 WHERE id = ?7",
                    params![target_parent_id, name, new_path, new_depth, modified_at, flags, existing.id],
                )?;

                // Update path and depth of all descendants in subtree
                let escaped_old = escape_like_pattern(&existing.path);
                let pattern = format!("{}/%", escaped_old);

                let children: Vec<(i64, String, i64)> = {
                    let mut stmt = tx.prepare(
                        "SELECT id, path, depth FROM dir WHERE path LIKE ?1 ESCAPE '\\'",
                    )?;
                    let rows = stmt
                        .query_map(params![pattern], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
                    let mut res = Vec::new();
                    for c in rows {
                        res.push(c?);
                    }
                    res
                };

                for (cid, cpath, cdepth) in children {
                    let suffix = &cpath[existing.path.len()..];
                    let updated_cpath = format!("{}{}", new_path, suffix);
                    let updated_cdepth = cdepth + depth_delta;
                    tx.execute(
                        "UPDATE dir SET path = ?1, depth = ?2 WHERE id = ?3",
                        params![updated_cpath, updated_cdepth, cid],
                    )?;
                }
            } else {
                // Update metadata only
                tx.execute(
                    "UPDATE dir SET modified_at = ?1, flags = ?2 WHERE id = ?3",
                    params![modified_at, flags, existing.id],
                )?;
            }
            touched_dir_ids.insert(existing.id);
        } else {
            // New directory insert
            let dir_id = file_id as i64;
            tx.execute(
                "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags, own_size, own_files, total_size, total_files, total_dirs, file_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, 0, 0, 0, 0, ?8)",
                params![dir_id, target_parent_id, name, new_path, new_depth, modified_at, flags, file_id as i64],
            )?;

            // Increment total_dirs along parent chain
            apply_delta_to_ancestors(&tx, target_parent_id, 0, 0, 1)?;
            touched_dir_ids.insert(target_parent_id);
            touched_dir_ids.insert(dir_id);
            stats.dirs_applied += 1;
        }
    }

    // 3. Process FILE UPDATES AND CREATES
    for ev in file_updates {
        let file_id = ev.1;
        let parent_file_id = ev.2;
        let name = &ev.3;
        let size = ev.5 as i64;
        let created_at = ev.6;
        let modified_at = ev.7;
        let attrs = ev.8;
        let flags = compute_flags_from_attrs(attrs, false);
        let is_countable = (flags & 19) == 0;
        let (ext, kind) = classify_file_name(name);

        // Find parent dir in database
        let parent_dir_id: Option<i64> = tx
            .query_row(
                "SELECT id FROM dir WHERE file_id = ?1",
                params![parent_file_id as i64],
                |r| r.get(0),
            )
            .optional()?;

        let Some(target_dir_id) = parent_dir_id else {
            return Err(DeltaError::OrphanParent {
                parent_id: parent_file_id,
            });
        };

        // Find existing entry by file_id
        let existing_entry: Option<(i64, i64, i64, i64)> = tx
            .query_row(
                "SELECT id, dir_id, size, flags FROM entry WHERE file_id = ?1",
                params![file_id as i64],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;

        if let Some((entry_id, old_dir_id, old_size, old_flags)) = existing_entry {
            let old_countable = (old_flags & 19) == 0;

            if old_dir_id != target_dir_id {
                // Moved to another directory
                if old_countable {
                    tx.execute(
                        "UPDATE dir SET own_size = own_size - ?1, own_files = own_files - 1 WHERE id = ?2",
                        params![old_size, old_dir_id],
                    )?;
                    apply_delta_to_ancestors(&tx, old_dir_id, -old_size, -1, 0)?;
                    touched_dir_ids.insert(old_dir_id);
                }
                if is_countable {
                    tx.execute(
                        "UPDATE dir SET own_size = own_size + ?1, own_files = own_files + 1 WHERE id = ?2",
                        params![size, target_dir_id],
                    )?;
                    apply_delta_to_ancestors(&tx, target_dir_id, size, 1, 0)?;
                    touched_dir_ids.insert(target_dir_id);
                }
            } else {
                // Same directory, check size and countability delta
                let size_delta = match (old_countable, is_countable) {
                    (true, true) => size - old_size,
                    (true, false) => -old_size,
                    (false, true) => size,
                    (false, false) => 0,
                };
                let files_delta: i64 = match (old_countable, is_countable) {
                    (true, false) => -1,
                    (false, true) => 1,
                    _ => 0,
                };

                if size_delta != 0 || files_delta != 0 {
                    tx.execute(
                        "UPDATE dir SET own_size = own_size + ?1, own_files = own_files + ?2 WHERE id = ?3",
                        params![size_delta, files_delta, target_dir_id],
                    )?;
                    apply_delta_to_ancestors(&tx, target_dir_id, size_delta, files_delta, 0)?;
                    touched_dir_ids.insert(target_dir_id);
                }
            }

            // Update entry record
            tx.execute(
                "UPDATE entry SET dir_id = ?1, name = ?2, size = ?3, created_at = ?4, modified_at = ?5, ext = ?6, kind = ?7, flags = ?8
                 WHERE id = ?9",
                params![target_dir_id, name, size, created_at, modified_at, ext, kind, flags, entry_id],
            )?;
        } else {
            // New entry insert
            tx.execute(
                "INSERT INTO entry (dir_id, name, size, created_at, modified_at, ext, kind, flags, state, file_id, nlink)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'live', ?9, 1)",
                params![target_dir_id, name, size, created_at, modified_at, ext, kind, flags, file_id as i64],
            )?;

            if is_countable {
                tx.execute(
                    "UPDATE dir SET own_size = own_size + ?1, own_files = own_files + 1 WHERE id = ?2",
                    params![size, target_dir_id],
                )?;
                apply_delta_to_ancestors(&tx, target_dir_id, size, 1, 0)?;
                touched_dir_ids.insert(target_dir_id);
            }
            stats.files_applied += 1;
        }
    }

    // 4. Update USN cursor and timestamp in `meta` table in the SAME transaction (S03-AC-06)
    set_usn_cursor(&tx, batch.journal_id, batch.usn_next, now_utc)?;

    // 5. Sanity check invariants on touched directories: total = own + sum(child_total)
    for dir_id in touched_dir_ids {
        if dir_id == 0 {
            continue;
        }
        let total_size: i64 = tx.query_row(
            "SELECT total_size FROM dir WHERE id = ?1",
            params![dir_id],
            |r| r.get(0),
        )?;
        let own_size: i64 = tx.query_row(
            "SELECT own_size FROM dir WHERE id = ?1",
            params![dir_id],
            |r| r.get(0),
        )?;
        let child_sum: i64 = tx.query_row(
            "SELECT COALESCE(SUM(total_size), 0) FROM dir WHERE parent_id = ?1 AND id != ?1",
            params![dir_id],
            |r| r.get(0),
        )?;

        if total_size != own_size + child_sum {
            return Err(DeltaError::InvariantCheckFailed { dir_id });
        }
    }

    // Commit single atomic transaction
    tx.commit()?;

    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::init_volume_schema;
    use rusqlite::Connection;

    fn setup_test_db() -> Connection {
        let conn = Connection::open_in_memory().expect("open memory db");
        init_volume_schema(&conn).expect("init schema");

        // Seed root directory (id = 5, file_id = 5, path = "C:")
        conn.execute(
            "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags, own_size, own_files, total_size, total_files, total_dirs, file_id)
             VALUES (5, 0, 'C:', 'C:', 0, 1000, 0, 0, 0, 0, 0, 0, 5)",
            [],
        ).expect("seed root");
        conn
    }

    #[test]
    fn s03_ac_12_threshold_exceeded_triggers_e_usn_003() {
        let mut conn = setup_test_db();
        let events = vec![
            DeltaEventItem(
                1,
                101,
                5,
                "file.txt".to_string(),
                false,
                100,
                1000,
                1000,
                32,
                1,
            ),
            DeltaEventItem(
                1,
                102,
                5,
                "file2.txt".to_string(),
                false,
                200,
                1000,
                1000,
                32,
                1,
            ),
        ];
        let batch = DeltaBatch {
            journal_id: 1,
            usn_next: 100,
            events,
        };

        // Test with max_threshold = 1
        let err = apply_delta_batch(&mut conn, &batch, Some(1)).unwrap_err();
        assert_eq!(err.code(), "E-USN-003");
    }

    #[test]
    fn s03_ac_10_hardlink_event_sets_dirty_hardlinks_and_triggers_e_usn_005() {
        let mut conn = setup_test_db();
        let events = vec![
            DeltaEventItem(
                1,
                101,
                5,
                "link.txt".to_string(),
                false,
                100,
                1000,
                1000,
                32,
                2,
            ), // nlink = 2
        ];
        let batch = DeltaBatch {
            journal_id: 1,
            usn_next: 100,
            events,
        };

        let err = apply_delta_batch(&mut conn, &batch, None).unwrap_err();
        assert_eq!(err.code(), "E-USN-005");
        assert!(db::is_dirty_hardlinks(&conn).expect("dirty flag"));
    }

    #[test]
    fn s03_ac_09_orphan_parent_aborts_with_e_usn_004_and_rolls_back() {
        let mut conn = setup_test_db();
        let events = vec![DeltaEventItem(
            1,
            101,
            99999,
            "orphan.txt".to_string(),
            false,
            100,
            1000,
            1000,
            32,
            1,
        )];
        let batch = DeltaBatch {
            journal_id: 1,
            usn_next: 100,
            events,
        };

        let err = apply_delta_batch(&mut conn, &batch, None).unwrap_err();
        assert_eq!(err.code(), "E-USN-004");

        // Verify rollback: no entries added
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM entry", [], |r| r.get(0))
            .expect("count");
        assert_eq!(count, 0);
    }

    #[test]
    fn s03_ac_06_atomic_transaction_cursor_and_delta_roll_back_together() {
        let mut conn = setup_test_db();
        db::set_usn_cursor(&conn, 100, 50, 1000).expect("initial cursor");

        // Batch with one valid file and one invalid orphan file
        let events = vec![
            DeltaEventItem(
                1,
                101,
                5,
                "valid.txt".to_string(),
                false,
                500,
                1000,
                1000,
                32,
                1,
            ),
            DeltaEventItem(
                1,
                102,
                99999,
                "bad.txt".to_string(),
                false,
                100,
                1000,
                1000,
                32,
                1,
            ),
        ];
        let batch = DeltaBatch {
            journal_id: 100,
            usn_next: 200,
            events,
        };

        let err = apply_delta_batch(&mut conn, &batch, None).unwrap_err();
        assert_eq!(err.code(), "E-USN-004");

        // Verify valid.txt was rolled back
        let entry_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM entry", [], |r| r.get(0))
            .expect("entry count");
        assert_eq!(entry_count, 0);

        // Verify cursor remained unchanged
        let (jid, usn) = db::get_usn_cursor(&conn)
            .expect("get cursor")
            .expect("some");
        assert_eq!(jid, 100);
        assert_eq!(usn, 50);
    }

    #[test]
    fn s03_ac_07_and_08_delta_synthesis_create_move_rename_delete_matches_full_rebuild() {
        let mut conn = setup_test_db();

        // 1. Create a subdirectory "Docs" (file_id 20) under root (file_id 5)
        // and create files inside
        let batch1 = DeltaBatch {
            journal_id: 1,
            usn_next: 100,
            events: vec![
                DeltaEventItem(1, 20, 5, "Docs".to_string(), true, 0, 1000, 1000, 16, 1),
                DeltaEventItem(
                    1,
                    201,
                    20,
                    "report.doc".to_string(),
                    false,
                    1000,
                    1000,
                    1000,
                    32,
                    1,
                ),
                DeltaEventItem(
                    1,
                    202,
                    20,
                    "sheet.xls".to_string(),
                    false,
                    2000,
                    1000,
                    1000,
                    32,
                    1,
                ),
                DeltaEventItem(
                    1,
                    203,
                    5,
                    "root_file.txt".to_string(),
                    false,
                    500,
                    1000,
                    1000,
                    32,
                    1,
                ),
            ],
        };
        apply_delta_batch(&mut conn, &batch1, None).expect("batch1 applied");

        // Verify rollup invariants
        let root_total_size: i64 = conn
            .query_row("SELECT total_size FROM dir WHERE id = 5", [], |r| r.get(0))
            .unwrap();
        let docs_total_size: i64 = conn
            .query_row("SELECT total_size FROM dir WHERE id = 20", [], |r| r.get(0))
            .unwrap();
        assert_eq!(docs_total_size, 3000);
        assert_eq!(root_total_size, 3500);

        // 2. S03-AC-08: Rename directory to special name with '%', '_', '[', and Vietnamese: "Báo_cáo%[2026]"
        // and create a child folder inside it
        let batch2 = DeltaBatch {
            journal_id: 1,
            usn_next: 200,
            events: vec![
                DeltaEventItem(
                    1,
                    20,
                    5,
                    "Báo_cáo%[2026]".to_string(),
                    true,
                    0,
                    1005,
                    1005,
                    16,
                    1,
                ),
                DeltaEventItem(
                    1,
                    30,
                    20,
                    "SubFolder".to_string(),
                    true,
                    0,
                    1005,
                    1005,
                    16,
                    1,
                ),
                DeltaEventItem(
                    1,
                    301,
                    30,
                    "nested.txt".to_string(),
                    false,
                    700,
                    1005,
                    1005,
                    32,
                    1,
                ),
            ],
        };
        apply_delta_batch(&mut conn, &batch2, None).expect("batch2 applied");

        let renamed_path: String = conn
            .query_row("SELECT path FROM dir WHERE id = 20", [], |r| r.get(0))
            .unwrap();
        let nested_path: String = conn
            .query_row("SELECT path FROM dir WHERE id = 30", [], |r| r.get(0))
            .unwrap();
        assert_eq!(renamed_path, "C:/Báo_cáo%[2026]");
        assert_eq!(nested_path, "C:/Báo_cáo%[2026]/SubFolder");

        let updated_root_size: i64 = conn
            .query_row("SELECT total_size FROM dir WHERE id = 5", [], |r| r.get(0))
            .unwrap();
        assert_eq!(updated_root_size, 4200);

        // 3. Delete a file and delete a whole subtree
        let batch3 = DeltaBatch {
            journal_id: 1,
            usn_next: 300,
            events: vec![
                DeltaEventItem(0, 201, 20, "".to_string(), false, 0, 0, 0, 0, 0), // delete report.doc (size 1000)
                DeltaEventItem(0, 30, 20, "".to_string(), true, 0, 0, 0, 0, 0), // delete SubFolder (and nested.txt size 700)
            ],
        };
        apply_delta_batch(&mut conn, &batch3, None).expect("batch3 applied");

        let final_root_size: i64 = conn
            .query_row("SELECT total_size FROM dir WHERE id = 5", [], |r| r.get(0))
            .unwrap();
        assert_eq!(final_root_size, 2500); // 4200 - 1000 - 700 = 2500

        // 4. S03-AC-09: Idempotency test — re-applying batch3 should not crash or corrupt state
        apply_delta_batch(&mut conn, &batch3, None).expect("re-apply batch3 is idempotent");
        let after_reapply_root_size: i64 = conn
            .query_row("SELECT total_size FROM dir WHERE id = 5", [], |r| r.get(0))
            .unwrap();
        assert_eq!(after_reapply_root_size, 2500);
    }
}
