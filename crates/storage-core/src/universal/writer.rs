use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use crossbeam_channel::{bounded, unbounded, Receiver, Sender};
use rusqlite::{params, Connection, OptionalExtension};
use tracing::{error, info};

use super::schema::init_unified_schema;
use super::types::{FileMeta, HashUpdate, ScanCommitStats, VolumeInfo};
use crate::error::IndexError;

type MatchedFileRow = (i64, String, u64, i64, Option<Vec<u8>>, Option<Vec<u8>>);

pub enum DbWriteOp {
    RegisterVolume {
        volume: VolumeInfo,
        ack: Sender<Result<i64, String>>,
    },
    UpsertFilesBatch {
        scan_id: i64,
        files: Vec<FileMeta>,
        ack: Option<Sender<Result<usize, String>>>,
    },
    UpdateHashesBatch {
        updates: Vec<HashUpdate>,
        ack: Option<Sender<Result<usize, String>>>,
    },
    CommitScan {
        volume_id: i64,
        scan_id: i64,
        ack: Sender<Result<ScanCommitStats, String>>,
    },
    UpdateUsnState {
        volume_id: i64,
        journal_id: u64,
        next_usn: i64,
        full_scan_at: i64,
        ack: Option<Sender<Result<(), String>>>,
    },
    Shutdown,
}

pub struct DbWriterHandle {
    sender: Sender<DbWriteOp>,
    worker_handle: Option<JoinHandle<()>>,
    is_running: Arc<AtomicBool>,
}

impl DbWriterHandle {
    pub fn start<P: AsRef<Path>>(db_path: P) -> Result<Self, IndexError> {
        let path = db_path.as_ref().to_path_buf();
        let (sender, receiver) = unbounded::<DbWriteOp>();
        let is_running = Arc::new(AtomicBool::new(true));
        let running_clone = Arc::clone(&is_running);

        // Pre-create directory if not existing
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        // Test opening and initializing schema on caller thread to surface initial errors
        {
            let conn = Connection::open(&path).map_err(|e| IndexError::DatabaseError {
                detail: format!("Failed to open unified database at {}: {e}", path.display()),
            })?;
            init_unified_schema(&conn).map_err(|e| IndexError::DatabaseError {
                detail: format!("Failed to initialize unified schema: {e}"),
            })?;
        }

        let worker_handle = thread::Builder::new()
            .name("omniclean-db-writer".to_string())
            .spawn(move || {
                run_db_writer(path, receiver, running_clone);
            })
            .map_err(|e| IndexError::DatabaseError {
                detail: format!("Failed to spawn db writer thread: {e}"),
            })?;

        Ok(Self {
            sender,
            worker_handle: Some(worker_handle),
            is_running,
        })
    }

    pub fn sender(&self) -> Sender<DbWriteOp> {
        self.sender.clone()
    }

    pub fn register_volume(&self, volume: VolumeInfo) -> Result<i64, IndexError> {
        let (ack_tx, ack_rx) = bounded(1);
        self.sender
            .send(DbWriteOp::RegisterVolume {
                volume,
                ack: ack_tx,
            })
            .map_err(|_| IndexError::DatabaseError {
                detail: "DbWriter channel closed".to_string(),
            })?;
        ack_rx
            .recv()
            .map_err(|_| IndexError::DatabaseError {
                detail: "DbWriter response channel closed".to_string(),
            })?
            .map_err(|e| IndexError::DatabaseError { detail: e })
    }

    pub fn upsert_batch(&self, scan_id: i64, files: Vec<FileMeta>) -> Result<usize, IndexError> {
        let (ack_tx, ack_rx) = bounded(1);
        self.sender
            .send(DbWriteOp::UpsertFilesBatch {
                scan_id,
                files,
                ack: Some(ack_tx),
            })
            .map_err(|_| IndexError::DatabaseError {
                detail: "DbWriter channel closed".to_string(),
            })?;
        ack_rx
            .recv()
            .map_err(|_| IndexError::DatabaseError {
                detail: "DbWriter response channel closed".to_string(),
            })?
            .map_err(|e| IndexError::DatabaseError { detail: e })
    }

    pub fn update_hashes_batch(&self, updates: Vec<HashUpdate>) -> Result<usize, IndexError> {
        let (ack_tx, ack_rx) = bounded(1);
        self.sender
            .send(DbWriteOp::UpdateHashesBatch {
                updates,
                ack: Some(ack_tx),
            })
            .map_err(|_| IndexError::DatabaseError {
                detail: "DbWriter channel closed".to_string(),
            })?;
        ack_rx
            .recv()
            .map_err(|_| IndexError::DatabaseError {
                detail: "DbWriter response channel closed".to_string(),
            })?
            .map_err(|e| IndexError::DatabaseError { detail: e })
    }

    pub fn commit_scan(&self, volume_id: i64, scan_id: i64) -> Result<ScanCommitStats, IndexError> {
        let (ack_tx, ack_rx) = bounded(1);
        self.sender
            .send(DbWriteOp::CommitScan {
                volume_id,
                scan_id,
                ack: ack_tx,
            })
            .map_err(|_| IndexError::DatabaseError {
                detail: "DbWriter channel closed".to_string(),
            })?;
        ack_rx
            .recv()
            .map_err(|_| IndexError::DatabaseError {
                detail: "DbWriter response channel closed".to_string(),
            })?
            .map_err(|e| IndexError::DatabaseError { detail: e })
    }

    pub fn stop(&mut self) {
        if self.is_running.swap(false, Ordering::SeqCst) {
            let _ = self.sender.send(DbWriteOp::Shutdown);
            if let Some(h) = self.worker_handle.take() {
                let _ = h.join();
            }
        }
    }
}

impl Drop for DbWriterHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run_db_writer(db_path: PathBuf, receiver: Receiver<DbWriteOp>, is_running: Arc<AtomicBool>) {
    let mut conn = match Connection::open(&db_path) {
        Ok(c) => c,
        Err(e) => {
            error!("Failed to open DB in writer thread: {e}");
            return;
        }
    };

    if let Err(e) = init_unified_schema(&conn) {
        error!("Failed to re-init unified schema in writer thread: {e}");
        return;
    }

    while let Ok(op) = receiver.recv() {
        match op {
            DbWriteOp::RegisterVolume { volume, ack } => {
                let res = register_volume_impl(&conn, &volume);
                let _ = ack.send(res.map_err(|e| e.to_string()));
            }
            DbWriteOp::UpsertFilesBatch {
                scan_id,
                files,
                ack,
            } => {
                let res = upsert_files_batch_impl(&mut conn, scan_id, files);
                if let Some(a) = ack {
                    let _ = a.send(res.map_err(|e| e.to_string()));
                }
            }
            DbWriteOp::UpdateHashesBatch { updates, ack } => {
                let res = update_hashes_batch_impl(&mut conn, updates);
                if let Some(a) = ack {
                    let _ = a.send(res.map_err(|e| e.to_string()));
                }
            }
            DbWriteOp::CommitScan {
                volume_id,
                scan_id,
                ack,
            } => {
                let res = commit_scan_impl(&mut conn, volume_id, scan_id);
                let _ = ack.send(res.map_err(|e| e.to_string()));
            }
            DbWriteOp::UpdateUsnState {
                volume_id,
                journal_id,
                next_usn,
                full_scan_at,
                ack,
            } => {
                let res =
                    update_usn_state_impl(&conn, volume_id, journal_id, next_usn, full_scan_at);
                if let Some(a) = ack {
                    let _ = a.send(res.map_err(|e| e.to_string()));
                }
            }
            DbWriteOp::Shutdown => {
                break;
            }
        }
    }

    is_running.store(false, Ordering::SeqCst);
    info!("DbWriter thread stopped gracefully");
}

fn register_volume_impl(conn: &Connection, vol: &VolumeInfo) -> rusqlite::Result<i64> {
    let mut stmt = conn.prepare_cached(
        "INSERT INTO volumes (serial, mount_hint, disk_kind, kind_source, fs_type)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(serial) DO UPDATE SET
            mount_hint = excluded.mount_hint,
            disk_kind = CASE WHEN volumes.kind_source = 'override' THEN volumes.disk_kind ELSE excluded.disk_kind END,
            kind_source = CASE WHEN volumes.kind_source = 'override' THEN volumes.kind_source ELSE excluded.kind_source END,
            fs_type = excluded.fs_type
         RETURNING volume_id"
    )?;

    stmt.query_row(
        params![
            vol.serial,
            vol.mount_hint,
            vol.disk_kind.to_string(),
            vol.kind_source.to_string(),
            vol.fs_type,
        ],
        |r| r.get(0),
    )
}

fn upsert_files_batch_impl(
    conn: &mut Connection,
    scan_id: i64,
    files: Vec<FileMeta>,
) -> rusqlite::Result<usize> {
    let tx = conn.transaction()?;
    let mut count = 0;

    {
        let mut select_by_file_id = tx.prepare_cached(
            "SELECT id, path, size, mtime_ns, partial_hash, full_hash
             FROM files
             WHERE volume_id = ?1 AND file_id = ?2
             LIMIT 1",
        )?;

        let mut select_by_path = tx.prepare_cached(
            "SELECT id, file_id, size, mtime_ns
             FROM files
             WHERE volume_id = ?1 AND path = ?2
             LIMIT 1",
        )?;

        let mut update_path_keep_hash = tx.prepare_cached(
            "UPDATE files SET
                path = ?1, name = ?2, ext = ?3, nlink = ?4,
                is_cloud_stub = ?5, phys_hint = ?6, last_seen_scan = ?7
             WHERE id = ?8",
        )?;

        let mut update_touch_same =
            tx.prepare_cached("UPDATE files SET last_seen_scan = ?1, nlink = ?2 WHERE id = ?3")?;

        let mut update_changed = tx.prepare_cached(
            "UPDATE files SET
                path = ?1, name = ?2, ext = ?3, size = ?4, mtime_ns = ?5,
                nlink = ?6, is_cloud_stub = ?7, phys_hint = ?8,
                partial_hash = NULL, full_hash = NULL,
                extract_state = 'pending', extract_err = NULL,
                last_seen_scan = ?9
             WHERE id = ?10",
        )?;

        let mut insert_file = tx.prepare_cached(
            "INSERT INTO files (
                volume_id, file_id, path, name, ext, size, mtime_ns,
                nlink, is_cloud_stub, phys_hint, last_seen_scan
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        )?;

        for file in files {
            count += 1;
            let file_id_blob = file.file_id.map(|fid| fid.to_le_bytes().to_vec());

            // 1. Try matching by (volume_id, path) first (exact location match)
            let matched_by_path: Option<(i64, Option<Vec<u8>>, u64, i64)> = select_by_path
                .query_row(params![file.volume_id, file.path], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? as u64, r.get(3)?))
                })
                .optional()?;

            if let Some((old_id, _old_fid, old_size, old_mtime)) = matched_by_path {
                if file.size == old_size && file.mtime_ns == old_mtime {
                    update_touch_same.execute(params![scan_id, file.nlink, old_id])?;
                } else {
                    update_changed.execute(params![
                        file.path,
                        file.name,
                        file.ext,
                        file.size as i64,
                        file.mtime_ns,
                        file.nlink,
                        file.is_cloud_stub as i32,
                        file.phys_hint,
                        scan_id,
                        old_id,
                    ])?;
                }
                continue;
            }

            // 2. Path is new. Check if file_id matches an existing file on this volume
            let matched_by_fid: Option<MatchedFileRow> = if let Some(ref fid_bytes) = file_id_blob {
                select_by_file_id
                    .query_row(params![file.volume_id, fid_bytes], |r| {
                        Ok((
                            r.get(0)?,
                            r.get(1)?,
                            r.get::<_, i64>(2)? as u64,
                            r.get(3)?,
                            r.get(4)?,
                            r.get(5)?,
                        ))
                    })
                    .optional()?
            } else {
                None
            };

            if let Some((old_id, _old_path, old_size, old_mtime, old_p_hash, old_f_hash)) =
                matched_by_fid
            {
                if file.nlink <= 1 && file.size == old_size && file.mtime_ns == old_mtime {
                    // Renamed or moved file (single link): update path, KEEP hashes!
                    update_path_keep_hash.execute(params![
                        file.path,
                        file.name,
                        file.ext,
                        file.nlink,
                        file.is_cloud_stub as i32,
                        file.phys_hint,
                        scan_id,
                        old_id,
                    ])?;
                    continue;
                } else if file.nlink > 1 {
                    // Additional hardlink to existing file: insert as distinct entry, reuse existing hash!
                    insert_file.execute(params![
                        file.volume_id,
                        file_id_blob,
                        file.path,
                        file.name,
                        file.ext,
                        file.size as i64,
                        file.mtime_ns,
                        file.nlink,
                        file.is_cloud_stub as i32,
                        file.phys_hint,
                        scan_id,
                    ])?;
                    if old_f_hash.is_some() {
                        let _ = tx.execute(
                            "UPDATE files SET partial_hash = ?1, full_hash = ?2, hash_algo_ver = 1 WHERE volume_id = ?3 AND path = ?4",
                            params![old_p_hash, old_f_hash, file.volume_id, file.path],
                        );
                    }
                    continue;
                }
            }

            // 3. New file insertion
            insert_file.execute(params![
                file.volume_id,
                file_id_blob,
                file.path,
                file.name,
                file.ext,
                file.size as i64,
                file.mtime_ns,
                file.nlink,
                file.is_cloud_stub as i32,
                file.phys_hint,
                scan_id,
            ])?;
        }
    }

    tx.commit()?;
    Ok(count)
}

fn update_hashes_batch_impl(
    conn: &mut Connection,
    updates: Vec<HashUpdate>,
) -> rusqlite::Result<usize> {
    let tx = conn.transaction()?;
    let mut count = 0;

    {
        let mut update_stmt = tx.prepare_cached(
            "UPDATE files SET
                partial_hash = COALESCE(?1, partial_hash),
                full_hash = COALESCE(?2, full_hash),
                hash_algo_ver = COALESCE(?3, hash_algo_ver)
             WHERE volume_id = ?4 AND path = ?5",
        )?;

        for u in updates {
            count += 1;
            let p_blob = u.partial_hash.map(|h| h.to_vec());
            let f_blob = u.full_hash.map(|h| h.to_vec());
            update_stmt.execute(params![
                p_blob,
                f_blob,
                u.hash_algo_ver,
                u.volume_id,
                u.path
            ])?;
        }
    }

    tx.commit()?;
    Ok(count)
}

fn commit_scan_impl(
    conn: &mut Connection,
    volume_id: i64,
    scan_id: i64,
) -> rusqlite::Result<ScanCommitStats> {
    let tx = conn.transaction()?;

    let _total: u64 = tx.query_row(
        "SELECT COUNT(*) FROM files WHERE volume_id = ?1",
        params![volume_id],
        |r| r.get(0),
    )?;

    let seen: u64 = tx.query_row(
        "SELECT COUNT(*) FROM files WHERE volume_id = ?1 AND last_seen_scan = ?2",
        params![volume_id, scan_id],
        |r| r.get(0),
    )?;

    // Deleted files are files that were seen in earlier scans but not seen in this scan
    let deleted_count: u64 = tx.query_row(
        "SELECT COUNT(*) FROM files WHERE volume_id = ?1 AND last_seen_scan < ?2",
        params![volume_id, scan_id],
        |r| r.get(0),
    )?;

    if deleted_count > 0 {
        tx.execute(
            "DELETE FROM files WHERE volume_id = ?1 AND last_seen_scan < ?2",
            params![volume_id, scan_id],
        )?;
    }

    tx.commit()?;

    Ok(ScanCommitStats {
        inserted: 0,
        updated: 0,
        deleted: deleted_count,
        unchanged: seen,
    })
}

fn update_usn_state_impl(
    conn: &Connection,
    volume_id: i64,
    journal_id: u64,
    next_usn: i64,
    full_scan_at: i64,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO usn_state (volume_id, journal_id, next_usn, last_full_scan_at, last_verify_at)
         VALUES (?1, ?2, ?3, ?4, ?4)
         ON CONFLICT(volume_id) DO UPDATE SET
            journal_id = excluded.journal_id,
            next_usn = excluded.next_usn,
            last_full_scan_at = excluded.last_full_scan_at,
            last_verify_at = excluded.last_verify_at",
        params![volume_id, journal_id as i64, next_usn, full_scan_at],
    )?;
    Ok(())
}
