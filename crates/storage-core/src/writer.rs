//! Single-writer SQLite pipeline consuming bounded batches over `mpsc::sync_channel`.

use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread::{self, JoinHandle};

use rusqlite::{params, Connection};

use crate::error::IndexError;

#[derive(Debug, Clone)]
pub struct DirRecordInput {
    pub id: i64,
    pub parent_id: i64,
    pub name: String,
    pub path: String,
    pub depth: i64,
    pub modified_at: i64,
    pub flags: i64,
    pub file_id: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct EntryRecordInput {
    pub dir_id: i64,
    pub name: String,
    pub size: i64,
    pub created_at: i64,
    pub modified_at: i64,
    pub ext: Option<String>,
    pub kind: &'static str,
    pub flags: i64,
    pub file_id: Option<i64>,
    pub nlink: i64,
}

#[derive(Debug)]
pub struct ScanBatch {
    pub dirs: Vec<DirRecordInput>,
    pub entries: Vec<EntryRecordInput>,
}

pub trait IndexSink: Sync {
    fn send_batch(&self, batch: ScanBatch) -> Result<(), IndexError>;
}

pub struct ChannelSink {
    tx: SyncSender<ScanBatch>,
}

impl IndexSink for ChannelSink {
    fn send_batch(&self, batch: ScanBatch) -> Result<(), IndexError> {
        if batch.dirs.is_empty() && batch.entries.is_empty() {
            return Ok(());
        }
        self.tx.send(batch).map_err(|_| IndexError::DbWrite {
            detail: "writer channel closed prematurely".to_string(),
        })
    }
}

pub struct DbWriterHandle {
    join: JoinHandle<Result<(Connection, WriterStats), IndexError>>,
}

#[derive(Debug, Clone, Default)]
pub struct WriterStats {
    pub written_dirs: u64,
    pub written_entries: u64,
    pub batches: usize,
}

pub fn spawn_writer(
    conn: Connection,
    channel_capacity: usize,
    commit_batch_size: usize,
    fail_after_batches_for_test: Option<usize>,
) -> (ChannelSink, DbWriterHandle) {
    let cap = channel_capacity.max(1);
    let flush_rows = commit_batch_size.max(1);
    let (tx, rx) = mpsc::sync_channel::<ScanBatch>(cap);

    let join =
        thread::spawn(move || run_writer_loop(conn, rx, flush_rows, fail_after_batches_for_test));

    (ChannelSink { tx }, DbWriterHandle { join })
}

impl DbWriterHandle {
    pub fn finish(self) -> Result<(Connection, WriterStats), IndexError> {
        self.join.join().map_err(|_| IndexError::DbWrite {
            detail: "writer thread panicked unexpectedly".to_string(),
        })?
    }
}

fn flush_accumulated(
    conn: &mut Connection,
    pending_dirs: &mut Vec<DirRecordInput>,
    pending_entries: &mut Vec<EntryRecordInput>,
    stats: &mut WriterStats,
) -> Result<(), IndexError> {
    if pending_dirs.is_empty() && pending_entries.is_empty() {
        return Ok(());
    }

    let tx = conn.transaction()?;
    {
        let mut dir_stmt = tx.prepare_cached(
            "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, flags, file_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )?;
        for d in pending_dirs.drain(..) {
            dir_stmt.execute(params![
                d.id,
                d.parent_id,
                d.name,
                d.path,
                d.depth,
                d.modified_at,
                d.flags,
                d.file_id,
            ])?;
            stats.written_dirs += 1;
        }

        let mut entry_stmt = tx.prepare_cached(
            "INSERT OR IGNORE INTO entry (dir_id, name, size, created_at, modified_at, ext, kind, flags, state, file_id, nlink)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'live', ?9, ?10)",
        )?;
        for e in pending_entries.drain(..) {
            entry_stmt.execute(params![
                e.dir_id,
                e.name,
                e.size,
                e.created_at,
                e.modified_at,
                e.ext.as_deref(),
                e.kind,
                e.flags,
                e.file_id,
                e.nlink,
            ])?;
            stats.written_entries += 1;
        }
    }
    tx.commit()?;
    stats.batches += 1;
    Ok(())
}

fn run_writer_loop(
    mut conn: Connection,
    rx: Receiver<ScanBatch>,
    flush_rows: usize,
    fail_after_batches_for_test: Option<usize>,
) -> Result<(Connection, WriterStats), IndexError> {
    let _ = conn.execute_batch("PRAGMA foreign_keys = OFF;");
    let mut pending_dirs = Vec::with_capacity(flush_rows.min(1024));
    let mut pending_entries = Vec::with_capacity(flush_rows);
    let mut stats = WriterStats::default();

    while let Ok(batch) = rx.recv() {
        pending_dirs.extend(batch.dirs);
        pending_entries.extend(batch.entries);

        if pending_dirs.len() + pending_entries.len() >= flush_rows {
            flush_accumulated(
                &mut conn,
                &mut pending_dirs,
                &mut pending_entries,
                &mut stats,
            )?;
            if let Some(limit) = fail_after_batches_for_test {
                if stats.batches >= limit {
                    return Err(IndexError::DbWrite {
                        detail: "simulated disk write failure".to_string(),
                    });
                }
            }
        }
    }

    flush_accumulated(
        &mut conn,
        &mut pending_dirs,
        &mut pending_entries,
        &mut stats,
    )?;
    if let Some(limit) = fail_after_batches_for_test {
        if stats.batches >= limit {
            return Err(IndexError::DbWrite {
                detail: "simulated disk write failure".to_string(),
            });
        }
    }

    let _ = conn.execute_batch("PRAGMA foreign_keys = ON;");
    Ok((conn, stats))
}
