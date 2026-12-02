//! SQLite audit log for orphan file removal actions across all platforms.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use super::OrphanFile;
use crate::error::OrphanError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrphanAuditRecord {
    pub id: i64,
    pub path: String,
    pub size: u64,
    pub modified_at: u64,
    pub platform: String,
    pub detector: String,
    pub action: String,
    pub deleted_at: u64,
}

/// Initializes the audit table in SQLite database if not present.
pub fn init_audit_db(conn: &Connection) -> Result<(), OrphanError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS orphan_audit (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            path        TEXT NOT NULL,
            size        INTEGER NOT NULL,
            modified_at INTEGER NOT NULL,
            platform    TEXT NOT NULL,
            detector    TEXT NOT NULL,
            action      TEXT NOT NULL,
            deleted_at  INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_orphan_audit_time ON orphan_audit(deleted_at DESC);",
    )
    .map_err(OrphanError::Db)?;
    Ok(())
}

/// Records a safe delete or purge action into the audit database.
pub fn record_orphan_action(
    db_path: &Path,
    item: &OrphanFile,
    action: &str,
) -> Result<(), OrphanError> {
    if let Some(parent) = db_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let conn = Connection::open(db_path).map_err(OrphanError::Db)?;
    init_audit_db(&conn)?;

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    conn.execute(
        "INSERT INTO orphan_audit (path, size, modified_at, platform, detector, action, deleted_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7);",
        params![
            item.path,
            item.size as i64,
            item.modified_at as i64,
            item.platform.label(),
            format!("{:?}", item.detector),
            action,
            now as i64
        ],
    )
    .map_err(OrphanError::Db)?;

    Ok(())
}

/// Queries recent audit records for inspection / undo planning.
pub fn query_orphan_audit(
    db_path: &Path,
    limit: usize,
) -> Result<Vec<OrphanAuditRecord>, OrphanError> {
    if !db_path.exists() {
        return Ok(Vec::new());
    }

    let conn = Connection::open(db_path).map_err(OrphanError::Db)?;
    init_audit_db(&conn)?;

    let mut stmt = conn
        .prepare(
            "SELECT id, path, size, modified_at, platform, detector, action, deleted_at
             FROM orphan_audit
             ORDER BY deleted_at DESC
             LIMIT ?1;",
        )
        .map_err(OrphanError::Db)?;

    let rows = stmt
        .query_map(params![limit as i64], |row| {
            Ok(OrphanAuditRecord {
                id: row.get(0)?,
                path: row.get(1)?,
                size: row.get::<_, i64>(2)? as u64,
                modified_at: row.get::<_, i64>(3)? as u64,
                platform: row.get(4)?,
                detector: row.get(5)?,
                action: row.get(6)?,
                deleted_at: row.get::<_, i64>(7)? as u64,
            })
        })
        .map_err(OrphanError::Db)?;

    let mut result = Vec::new();
    for r in rows {
        result.push(r.map_err(OrphanError::Db)?);
    }
    Ok(result)
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)]
mod tests {
    use super::*;
    use crate::orphan::{OrphanConfidence, OrphanDetector, ScanPlatform};

    #[test]
    fn test_audit_record_and_query() {
        let temp = std::env::temp_dir().join(format!(
            "orphan_audit_test_{}",
            std::time::SystemTime::now().elapsed().unwrap().as_nanos()
        ));
        let db_path = temp.join("audit.db");

        let file = OrphanFile {
            path: r"D:\SEMAS\test.backup.ts".to_string(),
            display_path: "D:/SEMAS/test.backup.ts".to_string(),
            size: 2048,
            modified_at: 1700000000,
            detector: OrphanDetector::Pattern,
            confidence: OrphanConfidence::High,
            reason: "test".to_string(),
            related_file: None,
            git_tracked: false,
            platform: ScanPlatform::Windows,
        };

        record_orphan_action(&db_path, &file, "recycle_bin").unwrap();

        let records = query_orphan_audit(&db_path, 10).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].path, file.path);
        assert_eq!(records[0].action, "recycle_bin");

        let _ = std::fs::remove_dir_all(&temp);
    }
}
