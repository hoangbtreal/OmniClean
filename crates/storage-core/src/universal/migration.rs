use std::fs;
use std::path::Path;

use rusqlite::{params, Connection};
use tracing::{info, warn};

use crate::dedupe::cache::compute_path_key;
use crate::error::IndexError;

/// Migrate existing hash caches from legacy `vol_<id>.hash.db` into the unified `files` table.
/// This prevents users from having to re-hash all existing indexed files.
pub fn migrate_legacy_hash_cache(
    data_dir: &Path,
    unified_conn: &mut Connection,
) -> Result<usize, IndexError> {
    if !data_dir.exists() {
        return Ok(0);
    }

    let entries = match fs::read_dir(data_dir) {
        Ok(e) => e,
        Err(_) => return Ok(0),
    };

    let mut total_migrated = 0;

    for entry_res in entries {
        let entry = match entry_res {
            Ok(e) => e,
            Err(_) => continue,
        };

        let file_name = entry.file_name().to_string_lossy().to_string();
        if !file_name.starts_with("vol_") || !file_name.ends_with(".hash.db") {
            continue;
        }

        let hash_db_path = entry.path();
        info!("Found legacy hash database: {}", hash_db_path.display());

        let legacy_conn = match Connection::open(&hash_db_path) {
            Ok(c) => c,
            Err(e) => {
                warn!(
                    "Could not open legacy hash DB {}: {e}",
                    hash_db_path.display()
                );
                continue;
            }
        };

        let tx = unified_conn
            .transaction()
            .map_err(|e| IndexError::DatabaseError {
                detail: format!("Transaction error: {e}"),
            })?;

        let mut file_migrated = 0;

        // Path 1: Check if `dup_member` + `dup_group` exist for direct path mapping
        let has_dup_member: bool = legacy_conn
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type='table' AND name='dup_member'",
                [],
                |_| Ok(true),
            )
            .unwrap_or(false);

        if has_dup_member {
            let mut stmt = legacy_conn
                .prepare(
                    "SELECT m.path, m.size, g.full
                 FROM dup_member m
                 JOIN dup_group g ON m.run_id = g.run_id AND m.group_id = g.group_id
                 WHERE g.full IS NOT NULL",
                )
                .map_err(|e| IndexError::DatabaseError {
                    detail: e.to_string(),
                })?;

            let mut update_stmt = tx
                .prepare_cached(
                    "UPDATE files SET
                    full_hash = ?1,
                    hash_algo_ver = 1
                 WHERE (path = ?2 OR LOWER(path) = LOWER(?2)) AND size = ?3 AND full_hash IS NULL",
                )
                .map_err(|e| IndexError::DatabaseError {
                    detail: e.to_string(),
                })?;

            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, Vec<u8>>(2)?,
                ))
            });

            if let Ok(mapped_rows) = rows {
                for row_res in mapped_rows.flatten() {
                    let (path, size, full_hash) = row_res;
                    let affected = update_stmt
                        .execute(params![full_hash, path, size])
                        .unwrap_or(0);
                    if affected > 0 {
                        file_migrated += 1;
                    }
                }
            }
        }

        // Path 2: Check `hash_cache` with BLOB path_key
        let has_hash_cache: bool = legacy_conn
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type='table' AND name='hash_cache'",
                [],
                |_| Ok(true),
            )
            .unwrap_or(false);

        if has_hash_cache {
            // Read unhashed files in unified DB and query legacy hash_cache by compute_path_key
            let mut unhashed_stmt = tx
                .prepare("SELECT id, path, size FROM files WHERE full_hash IS NULL")
                .map_err(|e| IndexError::DatabaseError {
                    detail: e.to_string(),
                })?;

            let unhashed_files: Vec<(i64, String, i64)> = unhashed_stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .map_err(|e| IndexError::DatabaseError {
                    detail: e.to_string(),
                })?
                .filter_map(Result::ok)
                .collect();
            drop(unhashed_stmt);

            let mut legacy_lookup = legacy_conn.prepare_cached(
                "SELECT full FROM hash_cache WHERE path_key = ?1 AND size = ?2 AND full IS NOT NULL LIMIT 1",
            ).map_err(|e| IndexError::DatabaseError { detail: e.to_string() })?;

            let mut update_by_id = tx
                .prepare_cached("UPDATE files SET full_hash = ?1, hash_algo_ver = 1 WHERE id = ?2")
                .map_err(|e| IndexError::DatabaseError {
                    detail: e.to_string(),
                })?;

            for (file_id, path, size) in unhashed_files {
                let key_16 = compute_path_key(&path);
                let full_hash_opt: Option<Vec<u8>> = legacy_lookup
                    .query_row(params![key_16.to_vec(), size], |r| r.get(0))
                    .ok();

                if let Some(f_hash) = full_hash_opt {
                    let affected = update_by_id.execute(params![f_hash, file_id]).unwrap_or(0);
                    if affected > 0 {
                        file_migrated += 1;
                    }
                }
            }
        }

        let _ = tx.commit();
        info!("Migrated {file_migrated} hashes from {}", file_name);
        total_migrated += file_migrated;
    }

    Ok(total_migrated)
}
