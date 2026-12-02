use rusqlite::{Connection, Result};

pub const CURRENT_SCHEMA_VERSION: i64 = 1;

pub fn init_unified_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch("
        PRAGMA journal_mode = WAL;
        PRAGMA synchronous = NORMAL;
        PRAGMA foreign_keys = ON;

        CREATE TABLE IF NOT EXISTS _schema_meta (
            version INTEGER PRIMARY KEY
        );

        CREATE TABLE IF NOT EXISTS volumes (
            volume_id   INTEGER PRIMARY KEY AUTOINCREMENT,
            serial      TEXT NOT NULL UNIQUE,
            mount_hint  TEXT,
            disk_kind   TEXT NOT NULL,
            kind_source TEXT NOT NULL,
            fs_type     TEXT
        );

        CREATE TABLE IF NOT EXISTS usn_state (
            volume_id         INTEGER PRIMARY KEY REFERENCES volumes(volume_id),
            journal_id        INTEGER NOT NULL,
            next_usn          INTEGER NOT NULL,
            last_full_scan_at INTEGER NOT NULL,
            last_verify_at    INTEGER
        );

        CREATE TABLE IF NOT EXISTS files (
            id            INTEGER PRIMARY KEY AUTOINCREMENT,
            volume_id     INTEGER NOT NULL REFERENCES volumes(volume_id),
            file_id       BLOB,
            path          TEXT NOT NULL,
            name          TEXT NOT NULL,
            ext           TEXT,
            size          INTEGER NOT NULL,
            mtime_ns      INTEGER NOT NULL,
            nlink         INTEGER NOT NULL DEFAULT 1,
            is_cloud_stub INTEGER NOT NULL DEFAULT 0,
            phys_hint     INTEGER,
            partial_hash  BLOB,
            full_hash     BLOB,
            hash_algo_ver INTEGER,
            extract_state TEXT NOT NULL DEFAULT 'pending',
            extract_err   TEXT,
            last_seen_scan INTEGER NOT NULL,
            UNIQUE (volume_id, path)
        );

        CREATE INDEX IF NOT EXISTS idx_files_size      ON files(size);
        CREATE INDEX IF NOT EXISTS idx_files_fullhash  ON files(full_hash) WHERE full_hash IS NOT NULL;
        CREATE INDEX IF NOT EXISTS idx_files_fileid    ON files(volume_id, file_id);
        CREATE INDEX IF NOT EXISTS idx_files_extract   ON files(extract_state) WHERE extract_state = 'pending';
        CREATE INDEX IF NOT EXISTS idx_files_scan      ON files(volume_id, last_seen_scan);

        CREATE VIRTUAL TABLE IF NOT EXISTS name_fts USING fts5(
            name, path,
            content = 'files', content_rowid = 'id',
            tokenize = 'trigram'
        );

        CREATE TRIGGER IF NOT EXISTS files_ai AFTER INSERT ON files BEGIN
            INSERT INTO name_fts(rowid, name, path) VALUES (new.id, new.name, new.path);
        END;

        CREATE TRIGGER IF NOT EXISTS files_ad AFTER DELETE ON files BEGIN
            INSERT INTO name_fts(name_fts, rowid, name, path) VALUES('delete', old.id, old.name, old.path);
        END;

        CREATE TRIGGER IF NOT EXISTS files_au AFTER UPDATE OF name, path ON files BEGIN
            INSERT INTO name_fts(name_fts, rowid, name, path) VALUES('delete', old.id, old.name, old.path);
            INSERT INTO name_fts(rowid, name, path) VALUES (new.id, new.name, new.path);
        END;

        CREATE TABLE IF NOT EXISTS docs (
            content_key BLOB PRIMARY KEY,
            text_len    INTEGER NOT NULL
        );

        CREATE VIRTUAL TABLE IF NOT EXISTS content_fts USING fts5(
            text_vi,
            text_ascii,
            tokenize = 'unicode61 remove_diacritics 0'
        );
    ")?;

    let version: Option<i64> = conn
        .query_row("SELECT version FROM _schema_meta LIMIT 1", [], |r| r.get(0))
        .ok();

    if version.is_none() {
        conn.execute(
            "INSERT INTO _schema_meta (version) VALUES (?1)",
            [CURRENT_SCHEMA_VERSION],
        )?;
    }

    Ok(())
}
