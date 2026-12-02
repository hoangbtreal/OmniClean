use rusqlite::{params, Connection, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotRecord {
    pub id: i64,
    pub drive_letter: String,
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub free_bytes: u64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanupRecord {
    pub id: i64,
    pub session_id: String,
    pub timestamp: String,
    pub total_freed_bytes: u64,
    pub items_count: usize,
    pub category: String,
    pub details_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GrowthDelta {
    pub older_snapshot_id: i64,
    pub newer_snapshot_id: i64,
    pub used_diff_bytes: i64,
    pub free_diff_bytes: i64,
    pub days_between: f64,
}

fn get_db_path() -> PathBuf {
    let local_appdata = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| "C:\\Temp".to_string());
    let dir = PathBuf::from(local_appdata).join("MyOffice");
    let _ = std::fs::create_dir_all(&dir);
    dir.join("myoffice.db")
}

pub fn open_db() -> Result<Connection> {
    let path = get_db_path();
    let conn = Connection::open(path)?;

    // Bật WAL mode và synchronous=NORMAL để tối ưu hóa hiệu năng I/O
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA temp_store = MEMORY;
         
         CREATE TABLE IF NOT EXISTS snapshots (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             drive_letter TEXT NOT NULL,
             total_bytes INTEGER NOT NULL,
             used_bytes INTEGER NOT NULL,
             free_bytes INTEGER NOT NULL,
             tree_json TEXT NOT NULL,
             created_at TEXT NOT NULL
         );
         
         CREATE TABLE IF NOT EXISTS cleanup_history (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             session_id TEXT NOT NULL,
             timestamp TEXT NOT NULL,
             total_freed_bytes INTEGER NOT NULL,
             items_count INTEGER NOT NULL,
             category TEXT NOT NULL,
             details_json TEXT NOT NULL
         );",
    )?;

    Ok(conn)
}

pub fn save_snapshot(
    drive: &str,
    total: u64,
    used: u64,
    free: u64,
    tree_json: &str,
) -> Result<i64> {
    let conn = open_db()?;
    let now = chrono::Utc::now().to_rfc3339();

    conn.execute(
        "INSERT INTO snapshots (drive_letter, total_bytes, used_bytes, free_bytes, tree_json, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![drive, total as i64, used as i64, free as i64, tree_json, now],
    )?;

    Ok(conn.last_insert_rowid())
}

pub fn get_snapshots(drive: &str) -> Result<Vec<SnapshotRecord>> {
    let conn = open_db()?;
    let mut stmt = conn.prepare(
        "SELECT id, drive_letter, total_bytes, used_bytes, free_bytes, created_at
         FROM snapshots
         WHERE drive_letter = ?1
         ORDER BY id DESC
         LIMIT 50",
    )?;

    let rows = stmt.query_map(params![drive], |row| {
        Ok(SnapshotRecord {
            id: row.get(0)?,
            drive_letter: row.get(1)?,
            total_bytes: row.get::<_, i64>(2)? as u64,
            used_bytes: row.get::<_, i64>(3)? as u64,
            free_bytes: row.get::<_, i64>(4)? as u64,
            created_at: row.get(5)?,
        })
    })?;

    let mut results = Vec::new();
    for r in rows {
        results.push(r?);
    }
    Ok(results)
}

pub fn record_cleanup_session(
    session_id: &str,
    freed_bytes: u64,
    items_count: usize,
    category: &str,
    details_json: &str,
) -> Result<i64> {
    let conn = open_db()?;
    let now = chrono::Utc::now().to_rfc3339();

    conn.execute(
        "INSERT INTO cleanup_history (session_id, timestamp, total_freed_bytes, items_count, category, details_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![session_id, now, freed_bytes as i64, items_count as i64, category, details_json],
    )?;

    Ok(conn.last_insert_rowid())
}

pub fn get_cleanup_history(limit: usize) -> Result<Vec<CleanupRecord>> {
    let conn = open_db()?;
    let mut stmt = conn.prepare(
        "SELECT id, session_id, timestamp, total_freed_bytes, items_count, category, details_json
         FROM cleanup_history
         ORDER BY id DESC
         LIMIT ?1",
    )?;

    let rows = stmt.query_map(params![limit as i64], |row| {
        Ok(CleanupRecord {
            id: row.get(0)?,
            session_id: row.get(1)?,
            timestamp: row.get(2)?,
            total_freed_bytes: row.get::<_, i64>(3)? as u64,
            items_count: row.get::<_, i64>(4)? as usize,
            category: row.get(5)?,
            details_json: row.get(6)?,
        })
    })?;

    let mut results = Vec::new();
    for r in rows {
        results.push(r?);
    }
    Ok(results)
}
