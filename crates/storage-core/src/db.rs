//! Local SQLite database management (`global.db` and per-volume `vol_<id>.db`).

use std::fs;
use std::path::{Component, Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::appdata;
use crate::error::IndexError;

pub const SCHEMA_VERSION: i64 = 3;

#[derive(Debug, Clone, Serialize)]
pub struct VolumeRecord {
    pub id: i64,
    pub key: String,
    pub fs_kind: String,
    pub backend: String,
    pub cursor: Option<String>,
    pub db_file: String,
    pub last_sync: i64,
    pub scan_state: String,
    pub serial: Option<String>,
}

#[derive(Debug, Clone)]
pub struct GlobalDb {
    data_dir: PathBuf,
    global_path: PathBuf,
}

pub fn is_unc_path(path: &Path) -> bool {
    let raw = path.to_string_lossy();
    raw.starts_with(r"\\") || raw.starts_with("//")
}

pub fn strip_verbatim_prefix(path: &Path) -> PathBuf {
    let raw = path.to_string_lossy();
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{}", rest));
    }
    if let Some(rest) = raw.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    path.to_path_buf()
}

pub fn validate_local_data_dir(data_dir: &Path) -> Result<PathBuf, IndexError> {
    if data_dir.as_os_str().is_empty() {
        return Err(IndexError::NonLocalPath {
            detail: "data_dir is empty".to_string(),
        });
    }
    if is_unc_path(data_dir) {
        return Err(IndexError::NonLocalPath {
            detail: "UNC network path rejected".to_string(),
        });
    }
    if data_dir
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return Err(IndexError::NonLocalPath {
            detail: "parent directory traversal `..` rejected".to_string(),
        });
    }

    fs::create_dir_all(data_dir).map_err(|e| IndexError::DbWrite {
        detail: format!("failed to create local data_dir: {}", e),
    })?;
    let canon = fs::canonicalize(data_dir).map_err(|e| IndexError::DbWrite {
        detail: format!("failed to canonicalize local data_dir: {}", e),
    })?;
    if canon.to_string_lossy().starts_with(r"\\?\UNC\") {
        return Err(IndexError::NonLocalPath {
            detail: "resolved UNC path rejected".to_string(),
        });
    }
    Ok(strip_verbatim_prefix(&canon))
}

pub fn validate_path_inside_data_dir(
    data_dir: &Path,
    candidate: &Path,
) -> Result<PathBuf, IndexError> {
    if is_unc_path(candidate) {
        return Err(IndexError::NonLocalPath {
            detail: "UNC candidate path rejected".to_string(),
        });
    }
    if candidate
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return Err(IndexError::NonLocalPath {
            detail: "candidate contains `..` outside data_dir".to_string(),
        });
    }
    let clean_data = strip_verbatim_prefix(&fs::canonicalize(data_dir).map_err(|e| {
        IndexError::NonLocalPath {
            detail: format!("data_dir unavailable: {}", e),
        }
    })?);
    let abs_candidate = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        clean_data.join(candidate)
    };
    let parent = abs_candidate
        .parent()
        .ok_or_else(|| IndexError::NonLocalPath {
            detail: "candidate missing parent".to_string(),
        })?;
    let clean_parent =
        strip_verbatim_prefix(
            &fs::canonicalize(parent).map_err(|_| IndexError::NonLocalPath {
                detail: "candidate parent outside data_dir".to_string(),
            })?,
        );
    if !clean_parent.starts_with(&clean_data) {
        return Err(IndexError::NonLocalPath {
            detail: "candidate lies outside data_dir".to_string(),
        });
    }
    let file_name = abs_candidate
        .file_name()
        .ok_or_else(|| IndexError::NonLocalPath {
            detail: "candidate missing file name".to_string(),
        })?;
    Ok(clean_parent.join(file_name))
}

pub fn apply_pre_create_pragmas(conn: &Connection) -> Result<(), IndexError> {
    conn.execute_batch(
        "
        PRAGMA page_size = 8192;
        PRAGMA auto_vacuum = INCREMENTAL;
        ",
    )?;
    Ok(())
}

pub fn apply_open_pragmas(conn: &Connection) -> Result<(), IndexError> {
    conn.execute_batch(
        "
        PRAGMA journal_mode = WAL;
        PRAGMA synchronous = NORMAL;
        PRAGMA foreign_keys = ON;
        PRAGMA busy_timeout = 5000;
        PRAGMA cache_size = -32768;
        PRAGMA mmap_size = 0;
        ",
    )?;
    Ok(())
}

pub fn migrate_or_check_global_version(conn: &Connection) -> Result<bool, IndexError> {
    let table_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table'",
        [],
        |r| r.get(0),
    )?;
    let mut uv: i64 = conn.query_row("PRAGMA user_version;", [], |r| r.get(0))?;
    if table_count == 0 && uv == 0 {
        return Ok(true);
    }
    if uv == 1 {
        conn.execute_batch(
            "
            ALTER TABLE volume ADD COLUMN serial TEXT;
            PRAGMA user_version = 2;
            ",
        )?;
        uv = 2;
    }
    if uv == 2 {
        conn.execute_batch("PRAGMA user_version = 3;")?;
        return Ok(false);
    }
    if uv != SCHEMA_VERSION {
        return Err(IndexError::SchemaVersionMismatch {
            expected: SCHEMA_VERSION,
            found: uv,
        });
    }
    Ok(false)
}

pub fn migrate_or_check_volume_version(conn: &Connection) -> Result<bool, IndexError> {
    let table_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table'",
        [],
        |r| r.get(0),
    )?;
    let mut uv: i64 = conn.query_row("PRAGMA user_version;", [], |r| r.get(0))?;
    if table_count == 0 && uv == 0 {
        return Ok(true);
    }
    if uv == 1 {
        conn.execute_batch(
            "
            ALTER TABLE dir ADD COLUMN file_id INTEGER;
            ALTER TABLE entry ADD COLUMN file_id INTEGER;
            ALTER TABLE entry ADD COLUMN nlink INTEGER NOT NULL DEFAULT 1;
            CREATE INDEX IF NOT EXISTS idx_entry_fileid ON entry(file_id) WHERE file_id IS NOT NULL;
            PRAGMA user_version = 2;
            ",
        )?;
        uv = 2;
    }
    if uv == 2 {
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS meta (
                key   TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            INSERT OR IGNORE INTO meta (key, value) VALUES ('dirty_hardlinks', '0');
            PRAGMA user_version = 3;
            ",
        )?;
        return Ok(false);
    }
    if uv != SCHEMA_VERSION {
        return Err(IndexError::SchemaVersionMismatch {
            expected: SCHEMA_VERSION,
            found: uv,
        });
    }
    Ok(false)
}

fn init_global_schema(conn: &Connection) -> Result<(), IndexError> {
    conn.execute_batch(
        "
        CREATE TABLE volume (
          id         INTEGER PRIMARY KEY,
          key        TEXT NOT NULL UNIQUE,
          fs_kind    TEXT NOT NULL DEFAULT 'unknown',
          backend    TEXT NOT NULL DEFAULT 'traversal',
          cursor     TEXT,
          db_file    TEXT NOT NULL,
          last_sync  INTEGER NOT NULL DEFAULT 0,
          scan_state TEXT NOT NULL DEFAULT 'none',
          serial     TEXT
        );
        PRAGMA user_version = 3;
        ",
    )?;
    Ok(())
}

pub fn init_volume_schema(conn: &Connection) -> Result<(), IndexError> {
    conn.execute_batch(
        "
        CREATE TABLE dir (
          id           INTEGER PRIMARY KEY,
          parent_id    INTEGER NOT NULL,
          name         TEXT NOT NULL,
          path         TEXT NOT NULL,
          depth        INTEGER NOT NULL,
          modified_at  INTEGER NOT NULL,
          flags        INTEGER NOT NULL DEFAULT 0,
          own_size     INTEGER NOT NULL DEFAULT 0,
          own_files    INTEGER NOT NULL DEFAULT 0,
          total_size   INTEGER NOT NULL DEFAULT 0,
          total_files  INTEGER NOT NULL DEFAULT 0,
          total_dirs   INTEGER NOT NULL DEFAULT 0,
          file_id      INTEGER
        );
        CREATE INDEX idx_dir_parent ON dir(parent_id, total_size DESC);
        CREATE UNIQUE INDEX uq_dir_path ON dir(path);

        CREATE TABLE entry (
          id           INTEGER PRIMARY KEY,
          dir_id       INTEGER NOT NULL REFERENCES dir(id),
          name         TEXT NOT NULL,
          size         INTEGER NOT NULL,
          created_at   INTEGER NOT NULL,
          modified_at  INTEGER NOT NULL,
          ext          TEXT,
          kind         TEXT,
          flags        INTEGER NOT NULL DEFAULT 0,
          state        TEXT NOT NULL DEFAULT 'live',
          file_id      INTEGER,
          nlink        INTEGER NOT NULL DEFAULT 1
        );
        CREATE UNIQUE INDEX uq_entry_name ON entry(dir_id, name);
        CREATE INDEX idx_entry_dir_size ON entry(dir_id, size DESC);
        CREATE INDEX idx_entry_big ON entry(size DESC) WHERE size > 1048576;
        CREATE INDEX idx_entry_fileid ON entry(file_id) WHERE file_id IS NOT NULL;

        CREATE TABLE meta (
          key   TEXT PRIMARY KEY,
          value TEXT NOT NULL
        );
        INSERT OR IGNORE INTO meta (key, value) VALUES ('dirty_hardlinks', '0');
        PRAGMA user_version = 3;
        ",
    )?;
    Ok(())
}

/// Normalize volume keys such as `"c:\\"`, `"C:"`, `"c"` into `"C:"`.
pub fn normalize_volume_key(raw: &str) -> Result<String, IndexError> {
    let trimmed = raw.trim();
    if trimmed.starts_with(r"\\") || trimmed.starts_with("//") {
        return Err(IndexError::NonLocalPath {
            detail: "UNC volume key rejected".to_string(),
        });
    }
    let clean = trimmed.trim_end_matches(['\\', '/']);
    let mut chars = clean.chars();
    let Some(first) = chars.next() else {
        return Err(IndexError::VolumeNotFound {
            volume_key: raw.to_string(),
        });
    };
    if first.is_ascii_alphabetic() {
        let rest: String = chars.collect();
        if rest.is_empty() || rest == ":" {
            return Ok(format!("{}:", first.to_ascii_uppercase()));
        }
    }
    Err(IndexError::VolumeNotFound {
        volume_key: raw.to_string(),
    })
}

/// Open or create `global.db` inside a local `data_dir`.
///
/// Rejects UNC paths with `E-IDX-001` and mismatched `user_version` with `E-IDX-002`.
pub fn open_global(data_dir: &Path) -> Result<GlobalDb, IndexError> {
    let clean_dir = validate_local_data_dir(data_dir)?;
    let _ = appdata::cleanup_orphaned_temp_files(&clean_dir);

    let global_path = validate_path_inside_data_dir(&clean_dir, Path::new("global.db"))?;
    let is_fresh_file = !global_path.exists();
    let conn = Connection::open(&global_path)?;
    if is_fresh_file {
        apply_pre_create_pragmas(&conn)?;
    }
    apply_open_pragmas(&conn)?;
    if migrate_or_check_global_version(&conn)? {
        if !is_fresh_file {
            apply_pre_create_pragmas(&conn)?;
        }
        init_global_schema(&conn)?;
    }

    tracing::info!(step = "S01", "opened global index metadata database");
    Ok(GlobalDb {
        data_dir: clean_dir,
        global_path,
    })
}

impl GlobalDb {
    #[must_use]
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    fn open_global_conn(&self) -> Result<Connection, IndexError> {
        let conn = Connection::open(&self.global_path)?;
        apply_open_pragmas(&conn)?;
        let _ = migrate_or_check_global_version(&conn)?;
        Ok(conn)
    }

    pub fn get_volume(&self, volume_key: &str) -> Result<Option<VolumeRecord>, IndexError> {
        let norm_key = normalize_volume_key(volume_key)?;
        let conn = self.open_global_conn()?;
        let rec = conn
            .query_row(
                "SELECT id, key, fs_kind, backend, cursor, db_file, last_sync, scan_state, serial
                 FROM volume WHERE key = ?1",
                params![norm_key],
                |r| {
                    Ok(VolumeRecord {
                        id: r.get(0)?,
                        key: r.get(1)?,
                        fs_kind: r.get(2)?,
                        backend: r.get(3)?,
                        cursor: r.get(4)?,
                        db_file: r.get(5)?,
                        last_sync: r.get(6)?,
                        scan_state: r.get(7)?,
                        serial: r.get(8)?,
                    })
                },
            )
            .optional()?;
        Ok(rec)
    }

    pub fn ensure_volume_record(
        &self,
        volume_key: &str,
        fs_kind: &str,
    ) -> Result<VolumeRecord, IndexError> {
        let norm_key = normalize_volume_key(volume_key)?;
        if let Some(existing) = self.get_volume(&norm_key)? {
            return Ok(existing);
        }

        let conn = self.open_global_conn()?;
        let next_id: i64 =
            conn.query_row("SELECT COALESCE(MAX(id), 0) + 1 FROM volume", [], |r| {
                r.get(0)
            })?;
        let db_file = format!("vol_{}.db", next_id);
        conn.execute(
            "INSERT INTO volume (id, key, fs_kind, backend, cursor, db_file, last_sync, scan_state, serial)
             VALUES (?1, ?2, ?3, 'traversal', NULL, ?4, 0, 'none', NULL)",
            params![next_id, norm_key, fs_kind, db_file],
        )?;
        Ok(VolumeRecord {
            id: next_id,
            key: norm_key,
            fs_kind: fs_kind.to_string(),
            backend: "traversal".to_string(),
            cursor: None,
            db_file,
            last_sync: 0,
            scan_state: "none".to_string(),
            serial: None,
        })
    }

    pub fn set_volume_scan_state(
        &self,
        volume_key: &str,
        scan_state: &str,
        last_sync: Option<i64>,
    ) -> Result<(), IndexError> {
        let norm_key = normalize_volume_key(volume_key)?;
        let conn = self.open_global_conn()?;
        let updated = match last_sync {
            Some(ts) => conn.execute(
                "UPDATE volume SET scan_state = ?1, last_sync = ?2 WHERE key = ?3",
                params![scan_state, ts, norm_key],
            )?,
            None => conn.execute(
                "UPDATE volume SET scan_state = ?1 WHERE key = ?2",
                params![scan_state, norm_key],
            )?,
        };
        if updated == 0 {
            return Err(IndexError::VolumeNotFound {
                volume_key: norm_key,
            });
        }
        Ok(())
    }

    pub fn set_volume_backend_and_fs_kind(
        &self,
        volume_key: &str,
        backend: &str,
        fs_kind: &str,
    ) -> Result<(), IndexError> {
        let norm_key = normalize_volume_key(volume_key)?;
        let conn = self.open_global_conn()?;
        let updated = conn.execute(
            "UPDATE volume SET backend = ?1, fs_kind = ?2 WHERE key = ?3",
            params![backend, fs_kind, norm_key],
        )?;
        if updated == 0 {
            return Err(IndexError::VolumeNotFound {
                volume_key: norm_key,
            });
        }
        Ok(())
    }

    pub fn resolve_volume_db_path(&self, rec: &VolumeRecord) -> Result<PathBuf, IndexError> {
        let rel = Path::new(&rec.db_file);
        if rel.is_absolute() {
            return Err(IndexError::NonLocalPath {
                detail: "volume db_file must be relative inside data_dir".to_string(),
            });
        }
        validate_path_inside_data_dir(&self.data_dir, rel)
    }

    /// Open a new temporary DB `vol_<id>.db.new` for atomic scanning.
    pub fn create_new_volume_db(
        &self,
        volume_id: i64,
    ) -> Result<(PathBuf, Connection), IndexError> {
        let new_name = format!("vol_{}.db.new", volume_id);
        let new_path = validate_path_inside_data_dir(&self.data_dir, Path::new(&new_name))?;
        appdata::remove_temp_file(&self.data_dir, &new_path)?;
        let conn = Connection::open(&new_path)?;
        apply_pre_create_pragmas(&conn)?;
        apply_open_pragmas(&conn)?;
        init_volume_schema(&conn)?;
        Ok((new_path, conn))
    }

    /// Checkpoint WAL, close `new_conn`, and atomically swap `vol_<id>.db.new` over `vol_<id>.db`.
    pub fn swap_new_volume_db(
        &self,
        rec: &VolumeRecord,
        new_path: &Path,
        new_conn: Connection,
    ) -> Result<(), IndexError> {
        let target_path = self.resolve_volume_db_path(rec)?;
        let checked_new = validate_path_inside_data_dir(&self.data_dir, new_path)?;

        new_conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); PRAGMA journal_mode = DELETE;")?;
        drop(new_conn);

        fs::rename(&checked_new, &target_path).map_err(|e| IndexError::DbWrite {
            detail: format!("atomic DB swap failed: {}", e),
        })?;
        Ok(())
    }

    /// Open existing completed `vol_<id>.db` for querying or delta updates.
    pub fn open_volume_db(
        &self,
        volume_key: &str,
    ) -> Result<(VolumeRecord, Connection), IndexError> {
        let norm_key = normalize_volume_key(volume_key)?;
        let rec = self
            .get_volume(&norm_key)?
            .ok_or_else(|| IndexError::VolumeNotFound {
                volume_key: norm_key.clone(),
            })?;
        if rec.scan_state != "complete" {
            return Err(IndexError::IndexNotReady {
                volume_key: norm_key,
            });
        }
        let db_path = self.resolve_volume_db_path(&rec)?;
        if !db_path.exists() {
            return Err(IndexError::IndexNotReady {
                volume_key: norm_key,
            });
        }
        let conn = Connection::open(&db_path)?;
        apply_open_pragmas(&conn)?;
        let _ = migrate_or_check_volume_version(&conn)?;
        Ok((rec, conn))
    }
}

/// Retrieve a value from the `meta` table in `vol_<id>.db`.
pub fn get_meta(conn: &Connection, key: &str) -> Result<Option<String>, IndexError> {
    let val: Option<String> = conn
        .query_row("SELECT value FROM meta WHERE key = ?1", params![key], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(val)
}

/// Set a value in the `meta` table in `vol_<id>.db`.
pub fn set_meta(conn: &Connection, key: &str, value: &str) -> Result<(), IndexError> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

/// Get the saved USN journal position: `(journal_id, usn_next)`.
pub fn get_usn_cursor(conn: &Connection) -> Result<Option<(u64, i64)>, IndexError> {
    let jid_str = get_meta(conn, "usn_journal_id")?;
    let usn_str = get_meta(conn, "usn_next")?;
    match (jid_str, usn_str) {
        (Some(j), Some(u)) => {
            let jid = j.parse::<u64>().map_err(|e| IndexError::DbWrite {
                detail: format!("invalid usn_journal_id: {}", e),
            })?;
            let usn = u.parse::<i64>().map_err(|e| IndexError::DbWrite {
                detail: format!("invalid usn_next: {}", e),
            })?;
            Ok(Some((jid, usn)))
        }
        _ => Ok(None),
    }
}

/// Save the USN journal cursor and timestamp atomically into the `meta` table.
pub fn set_usn_cursor(
    conn: &Connection,
    journal_id: u64,
    usn_next: i64,
    last_delta_at: i64,
) -> Result<(), IndexError> {
    set_meta(conn, "usn_journal_id", &journal_id.to_string())?;
    set_meta(conn, "usn_next", &usn_next.to_string())?;
    set_meta(conn, "last_delta_at", &last_delta_at.to_string())?;
    Ok(())
}

/// Check if the volume has the `dirty_hardlinks` flag set.
pub fn is_dirty_hardlinks(conn: &Connection) -> Result<bool, IndexError> {
    let val = get_meta(conn, "dirty_hardlinks")?;
    Ok(val.as_deref() == Some("1"))
}

/// Set or clear the `dirty_hardlinks` flag in the `meta` table.
pub fn set_dirty_hardlinks(conn: &Connection, dirty: bool) -> Result<(), IndexError> {
    let val = if dirty { "1" } else { "0" };
    set_meta(conn, "dirty_hardlinks", val)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn sandbox(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("myoffice_db_{}_{}", tag, nanos));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn s01_ac_01_schema_user_version_and_pragmas_match_contract() {
        let root = sandbox("ac01");
        let gdb = open_global(&root).expect("open_global");
        let rec = gdb
            .ensure_volume_record("c:\\", "ntfs")
            .expect("ensure vol");
        assert_eq!(rec.key, "C:");
        assert_eq!(rec.db_file, "vol_1.db");

        let (new_path, vconn) = gdb.create_new_volume_db(rec.id).expect("create vol new");

        // Verify user_version and PRAGMAs read back from SQLite
        let uv: i64 = vconn
            .query_row("PRAGMA user_version;", [], |r| r.get(0))
            .expect("uv");
        let page_size: i64 = vconn
            .query_row("PRAGMA page_size;", [], |r| r.get(0))
            .expect("page_size");
        let auto_vac: i64 = vconn
            .query_row("PRAGMA auto_vacuum;", [], |r| r.get(0))
            .expect("auto_vacuum");
        let journal: String = vconn
            .query_row("PRAGMA journal_mode;", [], |r| r.get(0))
            .expect("journal_mode");
        let sync_mode: i64 = vconn
            .query_row("PRAGMA synchronous;", [], |r| r.get(0))
            .expect("synchronous");
        let fk: i64 = vconn
            .query_row("PRAGMA foreign_keys;", [], |r| r.get(0))
            .expect("foreign_keys");
        let busy: i64 = vconn
            .query_row("PRAGMA busy_timeout;", [], |r| r.get(0))
            .expect("busy_timeout");
        let cache: i64 = vconn
            .query_row("PRAGMA cache_size;", [], |r| r.get(0))
            .expect("cache_size");
        let mmap: i64 = vconn
            .query_row("PRAGMA mmap_size;", [], |r| r.get(0))
            .expect("mmap_size");

        assert_eq!(uv, 3);
        assert_eq!(page_size, 8192);
        assert_eq!(auto_vac, 2); // INCREMENTAL
        assert_eq!(journal.to_lowercase(), "wal");
        assert_eq!(sync_mode, 1); // NORMAL
        assert_eq!(fk, 1);
        assert_eq!(busy, 5000);
        assert_eq!(cache, -32768);
        assert_eq!(mmap, 0);

        // Verify dir, entry, and meta tables + indexes exist
        let tables: i64 = vconn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name IN ('dir', 'entry', 'meta')",
                [],
                |r| r.get(0),
            )
            .expect("tables");
        assert_eq!(tables, 3);

        let indexes: i64 = vconn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name IN ('idx_dir_parent', 'uq_dir_path', 'uq_entry_name', 'idx_entry_dir_size', 'idx_entry_big', 'idx_entry_fileid')",
                [],
                |r| r.get(0),
            )
            .expect("indexes");
        assert_eq!(indexes, 6);

        gdb.swap_new_volume_db(&rec, &new_path, vconn)
            .expect("swap db");
        gdb.set_volume_scan_state("C:", "complete", Some(1_794_389_000))
            .expect("mark complete");
        let (_rec2, _open_conn) = gdb.open_volume_db("C:").expect("open completed vol");
    }

    #[test]
    fn s01_ac_02_rejects_unc_and_outside_data_dir_with_e_idx_001() {
        let err_unc = open_global(Path::new(r"\\server\share\myoffice")).expect_err("reject UNC");
        assert_eq!(err_unc.code(), "E-IDX-001");

        let err_verb_unc =
            open_global(Path::new(r"\\?\UNC\server\share\myoffice")).expect_err("reject vUNC");
        assert_eq!(err_verb_unc.code(), "E-IDX-001");

        let root = sandbox("ac02");
        let data_dir = root.join("data");
        let outside = root.join("outside");
        fs::create_dir_all(&outside).expect("outside");
        let gdb = open_global(&data_dir).expect("open local");

        let err_outside = validate_path_inside_data_dir(gdb.data_dir(), &outside.join("vol_1.db"))
            .expect_err("reject outside path");
        assert_eq!(err_outside.code(), "E-IDX-001");

        let bad_rec = VolumeRecord {
            id: 99,
            key: "Z:".to_string(),
            fs_kind: "unknown".to_string(),
            backend: "traversal".to_string(),
            cursor: None,
            db_file: r"..\outside\vol_99.db".to_string(),
            last_sync: 0,
            scan_state: "complete".to_string(),
            serial: None,
        };
        let err_rel = gdb
            .resolve_volume_db_path(&bad_rec)
            .expect_err("reject escaping db_file");
        assert_eq!(err_rel.code(), "E-IDX-001");
    }

    #[test]
    fn s01_ac_01_rejects_schema_version_mismatch_with_e_idx_002() {
        let root = sandbox("ac01_ver");
        let gdb = open_global(&root).expect("open_global");
        drop(gdb);

        let gconn = Connection::open(root.join("global.db")).expect("open global raw");
        gconn
            .execute_batch("PRAGMA user_version = 99;")
            .expect("bump version");
        drop(gconn);

        let err = open_global(&root).expect_err("reject schema mismatch");
        assert_eq!(err.code(), "E-IDX-002");
    }

    #[test]
    fn s02_ac_12_migration_v1_to_v2_preserves_data_and_opens_v1_without_error() {
        let root = sandbox("ac12");
        let data_dir = root.join("data");
        let gdb = open_global(&data_dir).expect("open global");
        let rec = gdb.ensure_volume_record("D:", "ntfs").expect("vol rec");
        let db_path = gdb.resolve_volume_db_path(&rec).expect("resolve path");

        // Manually create a v1 volume schema with data
        {
            let conn = Connection::open(&db_path).expect("open raw v1");
            apply_pre_create_pragmas(&conn).expect("pragmas");
            apply_open_pragmas(&conn).expect("pragmas");
            conn.execute_batch(
                "
                CREATE TABLE dir (
                  id INTEGER PRIMARY KEY, parent_id INTEGER NOT NULL, name TEXT NOT NULL,
                  path TEXT NOT NULL, depth INTEGER NOT NULL, modified_at INTEGER NOT NULL,
                  flags INTEGER NOT NULL DEFAULT 0, own_size INTEGER NOT NULL DEFAULT 0,
                  own_files INTEGER NOT NULL DEFAULT 0, total_size INTEGER NOT NULL DEFAULT 0,
                  total_files INTEGER NOT NULL DEFAULT 0, total_dirs INTEGER NOT NULL DEFAULT 0
                );
                CREATE TABLE entry (
                  id INTEGER PRIMARY KEY, dir_id INTEGER NOT NULL, name TEXT NOT NULL,
                  size INTEGER NOT NULL, created_at INTEGER NOT NULL, modified_at INTEGER NOT NULL,
                  ext TEXT, kind TEXT, flags INTEGER NOT NULL DEFAULT 0, state TEXT NOT NULL DEFAULT 'live'
                );
                PRAGMA user_version = 1;
                ",
            ).expect("create v1");

            conn.execute(
                "INSERT INTO dir (id, parent_id, name, path, depth, modified_at) VALUES (1, 0, 'D:', 'D:', 0, 1000)",
                [],
            ).expect("insert dir");
            conn.execute(
                "INSERT INTO entry (id, dir_id, name, size, created_at, modified_at, kind) VALUES (1, 1, 'file.txt', 1234, 1000, 1000, 'doc')",
                [],
            ).expect("insert entry");
        }

        gdb.set_volume_scan_state("D:", "complete", Some(1_000))
            .expect("complete");

        // Open via open_volume_db triggers automatic migration to v3
        let (_rec, conn) = gdb
            .open_volume_db("D:")
            .expect("open_volume_db migrates v1");
        let uv: i64 = conn
            .query_row("PRAGMA user_version;", [], |r| r.get(0))
            .expect("uv");
        assert_eq!(uv, 3);

        // Verify existing v1 records intact
        let dir_name: String = conn
            .query_row("SELECT name FROM dir WHERE id = 1", [], |r| r.get(0))
            .expect("dir");
        assert_eq!(dir_name, "D:");

        let (entry_name, nlink, file_id): (String, i64, Option<i64>) = conn
            .query_row(
                "SELECT name, nlink, file_id FROM entry WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .expect("entry");
        assert_eq!(entry_name, "file.txt");
        assert_eq!(nlink, 1);
        assert_eq!(file_id, None);

        // Verify index exists
        let has_idx: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name='idx_entry_fileid'",
                [],
                |r| r.get(0),
            )
            .expect("idx count");
        assert_eq!(has_idx, 1);
    }

    #[test]
    fn s03_ac_06_migration_v2_to_v3_preserves_data_creates_meta_and_sets_version_3() {
        let root = sandbox("ac06_v3");
        let data_dir = root.join("data");
        let gdb = open_global(&data_dir).expect("open global");
        let rec = gdb.ensure_volume_record("E:", "ntfs").expect("vol rec");
        let db_path = gdb.resolve_volume_db_path(&rec).expect("resolve path");

        // Manually create a v2 volume schema with data
        {
            let conn = Connection::open(&db_path).expect("open raw v2");
            apply_pre_create_pragmas(&conn).expect("pragmas");
            apply_open_pragmas(&conn).expect("pragmas");
            conn.execute_batch(
                "
                CREATE TABLE dir (
                  id INTEGER PRIMARY KEY, parent_id INTEGER NOT NULL, name TEXT NOT NULL,
                  path TEXT NOT NULL, depth INTEGER NOT NULL, modified_at INTEGER NOT NULL,
                  flags INTEGER NOT NULL DEFAULT 0, own_size INTEGER NOT NULL DEFAULT 0,
                  own_files INTEGER NOT NULL DEFAULT 0, total_size INTEGER NOT NULL DEFAULT 0,
                  total_files INTEGER NOT NULL DEFAULT 0, total_dirs INTEGER NOT NULL DEFAULT 0,
                  file_id INTEGER
                );
                CREATE TABLE entry (
                  id INTEGER PRIMARY KEY, dir_id INTEGER NOT NULL, name TEXT NOT NULL,
                  size INTEGER NOT NULL, created_at INTEGER NOT NULL, modified_at INTEGER NOT NULL,
                  ext TEXT, kind TEXT, flags INTEGER NOT NULL DEFAULT 0, state TEXT NOT NULL DEFAULT 'live',
                  file_id INTEGER, nlink INTEGER NOT NULL DEFAULT 1
                );
                PRAGMA user_version = 2;
                ",
            ).expect("create v2");

            conn.execute(
                "INSERT INTO dir (id, parent_id, name, path, depth, modified_at, file_id) VALUES (5, 0, 'E:', 'E:', 0, 1000, 5)",
                [],
            ).expect("insert dir");
            conn.execute(
                "INSERT INTO entry (id, dir_id, name, size, created_at, modified_at, kind, file_id, nlink) VALUES (1, 5, 'photo.jpg', 54321, 1000, 1000, 'image', 101, 1)",
                [],
            ).expect("insert entry");
        }

        gdb.set_volume_scan_state("E:", "complete", Some(1_000))
            .expect("complete");

        // Open via open_volume_db triggers automatic migration to v3
        let (_rec, conn) = gdb
            .open_volume_db("E:")
            .expect("open_volume_db migrates v2");
        let uv: i64 = conn
            .query_row("PRAGMA user_version;", [], |r| r.get(0))
            .expect("uv");
        assert_eq!(uv, 3);

        // Verify meta table exists and dirty_hardlinks initialized to '0'
        assert!(!is_dirty_hardlinks(&conn).expect("dirty_hardlinks"));

        // Verify meta read/write operations
        set_usn_cursor(&conn, 123456789, 987654321, 1700000000).expect("set cursor");
        let (jid, usn) = get_usn_cursor(&conn)
            .expect("get cursor")
            .expect("some cursor");
        assert_eq!(jid, 123456789);
        assert_eq!(usn, 987654321);

        set_dirty_hardlinks(&conn, true).expect("set dirty");
        assert!(is_dirty_hardlinks(&conn).expect("is dirty"));

        // Verify existing records untouched
        let entry_size: i64 = conn
            .query_row("SELECT size FROM entry WHERE id = 1", [], |r| r.get(0))
            .expect("entry size");
        assert_eq!(entry_size, 54321);
    }
}
