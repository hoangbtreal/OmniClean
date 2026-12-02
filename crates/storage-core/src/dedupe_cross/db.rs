//! Database layer for `dup_cross.db`.
//!
//! Stores cross-volume deduplication runs, candidate pools, detected duplicate groups,
//! and group members across multiple volumes.

use std::path::Path;

use rusqlite::{params, Connection};

use crate::error::DupxError;

pub fn open_cross_db(db_path: &Path) -> Result<Connection, DupxError> {
    if let Some(parent) = db_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let conn = Connection::open(db_path).map_err(|e| {
        DupxError::Internal(format!(
            "failed to open cross dedupe db {}: {}",
            db_path.display(),
            e
        ))
    })?;

    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA busy_timeout = 5000;
         PRAGMA foreign_keys = ON;",
    )
    .map_err(|e| DupxError::Internal(format!("failed setting cross db pragmas: {}", e)))?;

    let user_version: i64 = conn
        .query_row("PRAGMA user_version;", [], |row| row.get(0))
        .unwrap_or(0);

    if user_version == 0 {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS dupx_run (
              run_id        INTEGER PRIMARY KEY AUTOINCREMENT,
              started_at    INTEGER NOT NULL,
              finished_at   INTEGER,
              state         TEXT NOT NULL,
              params        TEXT NOT NULL,
              bytes_hashed  INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS dupx_volume (
              run_id        INTEGER NOT NULL,
              volume_key    TEXT NOT NULL,
              serial        TEXT NOT NULL,
              drive_kind    TEXT NOT NULL,
              PRIMARY KEY (run_id, volume_key)
            ) WITHOUT ROWID;

            CREATE TABLE IF NOT EXISTS dupx_cand (
              run_id        INTEGER NOT NULL,
              volume_key    TEXT NOT NULL,
              path          TEXT NOT NULL,
              size          INTEGER NOT NULL,
              created_at    INTEGER NOT NULL,
              modified_at   INTEGER NOT NULL,
              flags         INTEGER NOT NULL,
              PRIMARY KEY (run_id, volume_key, path)
            ) WITHOUT ROWID;

            CREATE INDEX IF NOT EXISTS idx_cand_size ON dupx_cand(run_id, size);

            CREATE TABLE IF NOT EXISTS dupx_group (
              run_id        INTEGER NOT NULL,
              group_id      INTEGER NOT NULL,
              size          INTEGER NOT NULL,
              full          BLOB NOT NULL,
              members       INTEGER NOT NULL,
              volumes       INTEGER NOT NULL,
              reclaimable   INTEGER NOT NULL,
              needs_choice  INTEGER NOT NULL DEFAULT 0,
              PRIMARY KEY (run_id, group_id)
            ) WITHOUT ROWID;

            CREATE INDEX IF NOT EXISTS idx_dupxg_reclaim ON dupx_group(run_id, reclaimable DESC);

            CREATE TABLE IF NOT EXISTS dupx_member (
              run_id        INTEGER NOT NULL,
              group_id      INTEGER NOT NULL,
              seq           INTEGER NOT NULL,
              volume_key    TEXT NOT NULL,
              path          TEXT NOT NULL,
              size          INTEGER NOT NULL,
              created_at    INTEGER NOT NULL,
              modified_at   INTEGER NOT NULL,
              flags         INTEGER NOT NULL,
              keep          INTEGER NOT NULL DEFAULT 0,
              PRIMARY KEY (run_id, group_id, seq)
            ) WITHOUT ROWID;

            PRAGMA user_version = 1;",
        )
        .map_err(|e| DupxError::Internal(format!("failed initializing cross db schema: {}", e)))?;
    }

    Ok(conn)
}

pub fn create_dupx_run(conn: &Connection, params_json: &str) -> Result<i64, DupxError> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    conn.execute(
        "INSERT INTO dupx_run (started_at, state, params, bytes_hashed) VALUES (?1, 'running', ?2, 0);",
        params![now as i64, params_json],
    )
    .map_err(|e| DupxError::Internal(format!("create_dupx_run: {}", e)))?;

    Ok(conn.last_insert_rowid())
}

pub fn record_dupx_volume(
    conn: &Connection,
    run_id: i64,
    volume_key: &str,
    serial: &str,
    drive_kind: &str,
) -> Result<(), DupxError> {
    conn.execute(
        "INSERT OR REPLACE INTO dupx_volume (run_id, volume_key, serial, drive_kind)
         VALUES (?1, ?2, ?3, ?4);",
        params![run_id, volume_key, serial, drive_kind],
    )
    .map_err(|e| DupxError::Internal(format!("record_dupx_volume: {}", e)))?;
    Ok(())
}

pub fn update_dupx_run_state(
    conn: &Connection,
    run_id: i64,
    state: &str,
    bytes_hashed: u64,
) -> Result<(), DupxError> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let finished_at = if state == "complete" || state == "cancelled" || state == "failed" {
        Some(now as i64)
    } else {
        None
    };

    conn.execute(
        "UPDATE dupx_run SET state = ?1, bytes_hashed = ?2, finished_at = ?3 WHERE run_id = ?4;",
        params![state, bytes_hashed as i64, finished_at, run_id],
    )
    .map_err(|e| DupxError::Internal(format!("update_dupx_run_state: {}", e)))?;

    Ok(())
}
