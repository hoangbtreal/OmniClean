use rusqlite::{params, OptionalExtension, Transaction};
use tracing::info;

use crate::error::IndexError;
use crate::protocol::DeltaEventItem;

type ExistingFileRow = (i64, String, u64, i64, Option<Vec<u8>>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UsnSyncDecision {
    ApplyDelta { current_next_usn: i64 },
    NeedFullScan { reason: String },
}

/// Validates whether an incremental USN delta can be applied safely,
/// or if a full MFT rescan is required according to Section 4.3.3.
pub fn evaluate_usn_preconditions(
    tx: &Transaction,
    volume_id: i64,
    live_journal_id: u64,
    lowest_valid_usn: i64,
) -> Result<UsnSyncDecision, IndexError> {
    let row: Option<(i64, i64)> = tx
        .query_row(
            "SELECT journal_id, next_usn FROM usn_state WHERE volume_id = ?1",
            params![volume_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| IndexError::DbWrite {
            detail: format!("Failed to read usn_state: {e}"),
        })?;

    let Some((saved_journal_id, saved_next_usn)) = row else {
        return Ok(UsnSyncDecision::NeedFullScan {
            reason: "No previous usn_state record exists for this volume".to_string(),
        });
    };

    if (saved_journal_id as u64) != live_journal_id {
        return Ok(UsnSyncDecision::NeedFullScan {
            reason: format!(
                "USN journal was recreated (saved journal_id={}, live journal_id={})",
                saved_journal_id, live_journal_id
            ),
        });
    }

    if saved_next_usn < lowest_valid_usn {
        return Ok(UsnSyncDecision::NeedFullScan {
            reason: format!(
                "USN journal wrapped around or was truncated (saved_next_usn={}, lowest_valid_usn={})",
                saved_next_usn, lowest_valid_usn
            ),
        });
    }

    Ok(UsnSyncDecision::ApplyDelta {
        current_next_usn: saved_next_usn,
    })
}

/// Applies a batch of USN delta events and directory renames atomically into SQLite.
/// Updates `usn_state.next_usn` in the exact same transaction (idempotent).
pub fn apply_usn_delta_batch(
    tx: &Transaction,
    volume_id: i64,
    _journal_id: u64,
    new_next_usn: i64,
    events: &[DeltaEventItem],
    dir_renames: &[(String, String)], // (old_prefix, new_prefix)
) -> Result<usize, IndexError> {
    let mut affected_count = 0;

    // 1. Process directory renames (Section 4.3.3 Step 5)
    // Updates child file paths in a single query using prefix matching with LIKE ESCAPE
    {
        let mut rename_stmt = tx
            .prepare_cached(
                "UPDATE files
                 SET path = ?1 || substr(path, ?2)
                 WHERE volume_id = ?3 AND path LIKE ?4 ESCAPE '^'",
            )
            .map_err(|e| IndexError::DbWrite {
                detail: e.to_string(),
            })?;

        for (old_prefix, new_prefix) in dir_renames {
            let old_norm = old_prefix.trim_end_matches('\\');
            let new_norm = new_prefix.trim_end_matches('\\');
            let old_len = (old_norm.chars().count() + 1) as i64; // 1-based index after backslash

            // Escape special LIKE characters ('%', '_', '^')
            let mut escaped_pattern = String::new();
            for ch in old_norm.chars() {
                if ch == '%' || ch == '_' || ch == '^' {
                    escaped_pattern.push('^');
                }
                escaped_pattern.push(ch);
            }
            escaped_pattern.push_str(r"\%%");

            let rows = rename_stmt
                .execute(params![new_norm, old_len, volume_id, escaped_pattern])
                .map_err(|e| IndexError::DbWrite {
                    detail: e.to_string(),
                })?;
            affected_count += rows;
        }
    }

    // 2. Process file events
    {
        let mut select_file = tx
            .prepare_cached(
                "SELECT id, path, size, mtime_ns, full_hash FROM files WHERE volume_id = ?1 AND file_id = ?2",
            )
            .map_err(|e| IndexError::DbWrite { detail: e.to_string() })?;

        let mut delete_file = tx
            .prepare_cached("DELETE FROM files WHERE volume_id = ?1 AND file_id = ?2")
            .map_err(|e| IndexError::DbWrite {
                detail: e.to_string(),
            })?;

        let mut update_path_keep_hash = tx
            .prepare_cached(
                "UPDATE files SET path = ?1, name = ?2, ext = ?3, nlink = ?4 WHERE id = ?5",
            )
            .map_err(|e| IndexError::DbWrite {
                detail: e.to_string(),
            })?;

        let mut update_modified = tx
            .prepare_cached(
                "UPDATE files SET
                    path = ?1, name = ?2, ext = ?3, size = ?4, mtime_ns = ?5,
                    nlink = ?6, partial_hash = NULL, full_hash = NULL,
                    extract_state = 'pending', extract_err = NULL
                 WHERE id = ?7",
            )
            .map_err(|e| IndexError::DbWrite {
                detail: e.to_string(),
            })?;

        let mut insert_file = tx
            .prepare_cached(
                "INSERT INTO files (
                    volume_id, file_id, path, name, ext, size, mtime_ns,
                    nlink, is_cloud_stub, last_seen_scan
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0)
                ON CONFLICT(volume_id, path) DO UPDATE SET
                    file_id = excluded.file_id,
                    size = excluded.size,
                    mtime_ns = excluded.mtime_ns,
                    nlink = excluded.nlink,
                    partial_hash = NULL,
                    full_hash = NULL,
                    extract_state = 'pending'",
            )
            .map_err(|e| IndexError::DbWrite {
                detail: e.to_string(),
            })?;

        for ev in events {
            let op = ev.0; // 0 = delete, 1 = create/update
            let file_id = ev.1;
            let fid_blob = file_id.to_le_bytes().to_vec();
            let name = &ev.3;
            let is_dir = ev.4;
            let size = ev.5;
            let mtime_sec = ev.7;
            let mtime_ns = mtime_sec * 1_000_000_000;
            let attrs = ev.8;
            let nlink = ev.9;

            if is_dir {
                // Directory changes are tracked via dir_renames
                continue;
            }

            if op == 0 {
                // File deleted
                let rows = delete_file
                    .execute(params![volume_id, fid_blob])
                    .map_err(|e| IndexError::DbWrite {
                        detail: e.to_string(),
                    })?;
                affected_count += rows;
                continue;
            }

            // op == 1: File created, modified, or renamed
            let existing: Option<ExistingFileRow> = select_file
                .query_row(params![volume_id, fid_blob], |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get::<_, i64>(2)? as u64,
                        r.get(3)?,
                        r.get(4)?,
                    ))
                })
                .optional()
                .map_err(|e| IndexError::DbWrite {
                    detail: e.to_string(),
                })?;

            let ext = std::path::Path::new(name)
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase());

            let is_offline = (attrs & 0x00001000) != 0;
            let is_reparse = (attrs & 0x00000400) != 0;
            let is_cloud_stub = is_offline || (is_reparse && (attrs & 0x00100000 != 0));

            if let Some((old_id, old_path, old_size, old_mtime, _old_hash)) = existing {
                if size == old_size && mtime_ns == old_mtime {
                    // Path changed, content identical: keep hash!
                    let dir_part = std::path::Path::new(&old_path)
                        .parent()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_default();
                    let new_path = format!(r"{}\{}", dir_part.trim_end_matches('\\'), name);

                    let rows = update_path_keep_hash
                        .execute(params![new_path, name, ext, nlink, old_id])
                        .map_err(|e| IndexError::DbWrite {
                            detail: e.to_string(),
                        })?;
                    affected_count += rows;
                } else {
                    // Size or mtime modified: invalidate hash!
                    let dir_part = std::path::Path::new(&old_path)
                        .parent()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_default();
                    let new_path = format!(r"{}\{}", dir_part.trim_end_matches('\\'), name);

                    let rows = update_modified
                        .execute(params![
                            new_path,
                            name,
                            ext,
                            size as i64,
                            mtime_ns,
                            nlink,
                            old_id
                        ])
                        .map_err(|e| IndexError::DbWrite {
                            detail: e.to_string(),
                        })?;
                    affected_count += rows;
                }
            } else {
                // New file insertion (synthesize root fallback path if full path not in event)
                let synth_path = format!(r"UNC_FILE_{}\{}", file_id, name);
                let rows = insert_file
                    .execute(params![
                        volume_id,
                        fid_blob,
                        synth_path,
                        name,
                        ext,
                        size as i64,
                        mtime_ns,
                        nlink,
                        is_cloud_stub as i32
                    ])
                    .map_err(|e| IndexError::DbWrite {
                        detail: e.to_string(),
                    })?;
                affected_count += rows;
            }
        }
    }

    // 3. Atomically update usn_state.next_usn
    tx.execute(
        "UPDATE usn_state SET next_usn = ?1 WHERE volume_id = ?2",
        params![new_next_usn, volume_id],
    )
    .map_err(|e| IndexError::DbWrite {
        detail: format!("Failed to update usn_state next_usn: {e}"),
    })?;

    info!(
        "Applied USN delta batch on volume {}: {} operations, next_usn advanced to {}",
        volume_id, affected_count, new_next_usn
    );

    Ok(affected_count)
}
