//! SQLite storage cache (`vol_<id>.hash.db`) for dedupe 3-tier hash and results.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};

use crate::error::DupError;

pub const CURRENT_HASH_VER: u32 = 1;

/// Computes a deterministic 16-byte key from normalized lowercase path.
/// Format: `blake3(path.replace('\\', "/").to_lowercase())[..16]`.
pub fn compute_path_key(path: &str) -> [u8; 16] {
    let norm = path.replace('\\', "/").to_lowercase();
    let hash = blake3::hash(norm.as_bytes());
    let mut key = [0u8; 16];
    key.copy_from_slice(&hash.as_bytes()[..16]);
    key
}

/// Returns current UTC timestamp in seconds.
pub fn current_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedHashes {
    pub partial: Option<i64>,
    pub full: Option<[u8; 32]>,
}

/// Opens or creates the hash database at the given path with standard WAL pragmas and schema.
pub fn open_hash_db(db_path: &Path) -> Result<Connection, DupError> {
    if let Some(parent) = db_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let conn = Connection::open(db_path).map_err(|e| {
        DupError::Internal(format!(
            "failed to open hash db {}: {}",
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
    .map_err(|e| DupError::Internal(format!("failed setting hash db pragmas: {}", e)))?;

    let user_version: i64 = conn
        .query_row("PRAGMA user_version;", [], |row| row.get(0))
        .unwrap_or(0);

    if user_version == 0 {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS hash_cache (
              path_key  BLOB PRIMARY KEY,
              size      INTEGER NOT NULL,
              mtime     INTEGER NOT NULL,
              partial   INTEGER,
              full      BLOB,
              hash_ver  INTEGER NOT NULL,
              seen_at   INTEGER NOT NULL
            ) WITHOUT ROWID;

            CREATE TABLE IF NOT EXISTS dup_run (
              run_id        INTEGER PRIMARY KEY AUTOINCREMENT,
              started_at    INTEGER NOT NULL,
              finished_at   INTEGER,
              state         TEXT NOT NULL,
              params        TEXT NOT NULL,
              bytes_hashed  INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS dup_group (
              run_id       INTEGER NOT NULL,
              group_id     INTEGER NOT NULL,
              size         INTEGER NOT NULL,
              full         BLOB NOT NULL,
              members      INTEGER NOT NULL,
              reclaimable  INTEGER NOT NULL,
              PRIMARY KEY (run_id, group_id)
            ) WITHOUT ROWID;

            CREATE INDEX IF NOT EXISTS idx_group_reclaim ON dup_group(run_id, reclaimable DESC);

            CREATE TABLE IF NOT EXISTS dup_member (
              run_id       INTEGER NOT NULL,
              group_id     INTEGER NOT NULL,
              seq          INTEGER NOT NULL,
              path         TEXT NOT NULL,
              size         INTEGER NOT NULL,
              created_at   INTEGER NOT NULL,
              modified_at  INTEGER NOT NULL,
              flags        INTEGER NOT NULL,
              keep         INTEGER NOT NULL DEFAULT 0,
              PRIMARY KEY (run_id, group_id, seq)
            ) WITHOUT ROWID;

            PRAGMA user_version = 1;",
        )
        .map_err(|e| DupError::Internal(format!("failed initializing hash db schema: {}", e)))?;
    }

    Ok(conn)
}

/// Retrieves cached partial and/or full hash if size, mtime, and hash_ver match.
pub fn get_cached_hash(
    conn: &Connection,
    path_key: &[u8; 16],
    size: u64,
    mtime: u64,
    current_hash_ver: u32,
) -> Result<Option<CachedHashes>, DupError> {
    let mut stmt = conn
        .prepare(
            "SELECT partial, full FROM hash_cache
             WHERE path_key = ?1 AND size = ?2 AND mtime = ?3 AND hash_ver = ?4",
        )
        .map_err(|e| DupError::Internal(format!("prepare get_cached_hash: {}", e)))?;

    let res = stmt
        .query_row(
            params![
                path_key.as_slice(),
                size as i64,
                mtime as i64,
                current_hash_ver
            ],
            |row| {
                let partial: Option<i64> = row.get(0)?;
                let full_blob: Option<Vec<u8>> = row.get(1)?;
                let full = full_blob.and_then(|b| {
                    if b.len() == 32 {
                        let mut arr = [0u8; 32];
                        arr.copy_from_slice(&b);
                        Some(arr)
                    } else {
                        None
                    }
                });
                Ok(CachedHashes { partial, full })
            },
        )
        .optional()
        .map_err(|e| DupError::Internal(format!("query get_cached_hash: {}", e)))?;

    Ok(res)
}

/// Inserts or updates the partial xxh3 hash in `hash_cache`.
pub fn upsert_partial_hash(
    conn: &Connection,
    path_key: &[u8; 16],
    size: u64,
    mtime: u64,
    partial: i64,
    hash_ver: u32,
    seen_at: u64,
) -> Result<(), DupError> {
    conn.execute(
        "INSERT INTO hash_cache (path_key, size, mtime, partial, full, hash_ver, seen_at)
         VALUES (?1, ?2, ?3, ?4, NULL, ?5, ?6)
         ON CONFLICT(path_key) DO UPDATE SET
            size = excluded.size,
            mtime = excluded.mtime,
            partial = excluded.partial,
            hash_ver = excluded.hash_ver,
            seen_at = excluded.seen_at
         WHERE excluded.mtime != hash_cache.mtime OR excluded.size != hash_cache.size OR excluded.hash_ver != hash_cache.hash_ver
            OR hash_cache.partial IS NULL;",
        params![path_key.as_slice(), size as i64, mtime as i64, partial, hash_ver, seen_at as i64],
    )
    .map_err(|e| DupError::Internal(format!("upsert_partial_hash: {}", e)))?;
    Ok(())
}

/// Inserts or updates the full blake3 hash in `hash_cache`.
pub fn upsert_full_hash(
    conn: &Connection,
    path_key: &[u8; 16],
    size: u64,
    mtime: u64,
    full: &[u8; 32],
    hash_ver: u32,
    seen_at: u64,
) -> Result<(), DupError> {
    conn.execute(
        "INSERT INTO hash_cache (path_key, size, mtime, partial, full, hash_ver, seen_at)
         VALUES (?1, ?2, ?3, NULL, ?4, ?5, ?6)
         ON CONFLICT(path_key) DO UPDATE SET
            size = excluded.size,
            mtime = excluded.mtime,
            full = excluded.full,
            hash_ver = excluded.hash_ver,
            seen_at = excluded.seen_at;",
        params![
            path_key.as_slice(),
            size as i64,
            mtime as i64,
            full.as_slice(),
            hash_ver,
            seen_at as i64
        ],
    )
    .map_err(|e| DupError::Internal(format!("upsert_full_hash: {}", e)))?;
    Ok(())
}

/// Creates a new `dup_run` record and returns `run_id`.
pub fn create_dup_run(conn: &Connection, volume: &str, params_json: &str) -> Result<i64, DupError> {
    let now = current_epoch_secs();
    conn.execute(
        "INSERT INTO dup_run (started_at, state, params, bytes_hashed) VALUES (?1, 'running', ?2, 0);",
        params![now as i64, params_json],
    )
    .map_err(|e| DupError::Internal(format!("create_dup_run for volume {}: {}", volume, e)))?;
    Ok(conn.last_insert_rowid())
}

/// Updates the state and hashed bytes of a `dup_run`.
pub fn update_dup_run_state(
    conn: &Connection,
    run_id: i64,
    state: &str,
    finished_at: Option<u64>,
    bytes_hashed: u64,
) -> Result<(), DupError> {
    conn.execute(
        "UPDATE dup_run SET state = ?1, finished_at = ?2, bytes_hashed = ?3 WHERE run_id = ?4;",
        params![
            state,
            finished_at.map(|t| t as i64),
            bytes_hashed as i64,
            run_id
        ],
    )
    .map_err(|e| DupError::Internal(format!("update_dup_run_state: {}", e)))?;
    Ok(())
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct DupGroupDto {
    pub run_id: i64,
    pub group_id: u32,
    pub size: u64,
    pub full_blake3_hex: String,
    pub members_count: u32,
    pub reclaimable_bytes: u64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct DupMemberDto {
    pub run_id: i64,
    pub group_id: u32,
    pub seq: u32,
    pub path: String,
    pub size: u64,
    pub created_at: u64,
    pub modified_at: u64,
    pub flags: u32,
    pub keep: bool,
}

/// Saves duplicate groups and their members into SQLite in a single transaction.
pub fn save_dup_results(
    conn: &mut Connection,
    run_id: i64,
    groups: &[crate::dedupe::scan::DupGroupRecord],
) -> Result<(), DupError> {
    let tx = conn
        .transaction()
        .map_err(|e| DupError::Internal(format!("begin save_dup_results tx: {}", e)))?;

    {
        let mut group_stmt = tx
            .prepare(
                "INSERT OR REPLACE INTO dup_group (run_id, group_id, size, full, members, reclaimable)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6);",
            )
            .map_err(|e| DupError::Internal(format!("prepare dup_group insert: {}", e)))?;

        let mut member_stmt = tx
            .prepare(
                "INSERT OR REPLACE INTO dup_member (run_id, group_id, seq, path, size, created_at, modified_at, flags, keep)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9);",
            )
            .map_err(|e| DupError::Internal(format!("prepare dup_member insert: {}", e)))?;

        for g in groups {
            group_stmt
                .execute(params![
                    run_id,
                    g.group_id,
                    g.size as i64,
                    g.blake3_hash.as_slice(),
                    g.members.len() as i64,
                    g.reclaimable_bytes as i64,
                ])
                .map_err(|e| DupError::Internal(format!("execute dup_group insert: {}", e)))?;

            for (idx, m) in g.members.iter().enumerate() {
                member_stmt
                    .execute(params![
                        run_id,
                        g.group_id,
                        (idx + 1) as i64,
                        m.candidate.path,
                        m.candidate.size as i64,
                        m.candidate.created_at as i64,
                        m.candidate.modified_at as i64,
                        m.candidate.flags as i64,
                        if m.keep { 1 } else { 0 },
                    ])
                    .map_err(|e| DupError::Internal(format!("execute dup_member insert: {}", e)))?;
            }
        }
    }

    tx.commit()
        .map_err(|e| DupError::Internal(format!("commit save_dup_results tx: {}", e)))?;
    Ok(())
}

/// Queries paginated duplicate groups for a run, sorted by reclaimable DESC.
pub fn query_dup_groups_page(
    conn: &Connection,
    run_id: i64,
    page: usize,
    page_size: usize,
) -> Result<Vec<DupGroupDto>, DupError> {
    let offset = page.saturating_sub(1) * page_size;
    let mut stmt = conn
        .prepare(
            "SELECT group_id, size, full, members, reclaimable
             FROM dup_group
             WHERE run_id = ?1
             ORDER BY reclaimable DESC, size DESC
             LIMIT ?2 OFFSET ?3;",
        )
        .map_err(|e| DupError::Internal(format!("prepare query_dup_groups_page: {}", e)))?;

    let rows = stmt
        .query_map(params![run_id, page_size as i64, offset as i64], |row| {
            let group_id: u32 = row.get(0)?;
            let size: i64 = row.get(1)?;
            let full_bytes: Vec<u8> = row.get(2)?;
            let members: u32 = row.get(3)?;
            let reclaimable: i64 = row.get(4)?;

            let hex = full_bytes.iter().map(|b| format!("{:02x}", b)).collect();
            Ok(DupGroupDto {
                run_id,
                group_id,
                size: size as u64,
                full_blake3_hex: hex,
                members_count: members,
                reclaimable_bytes: reclaimable as u64,
            })
        })
        .map_err(|e| DupError::Internal(format!("query_dup_groups_page: {}", e)))?;

    let mut result = Vec::new();
    for r in rows {
        result.push(r.map_err(|e| DupError::Internal(format!("row err: {}", e)))?);
    }
    Ok(result)
}

/// Queries all members belonging to a specific duplicate group.
pub fn query_dup_members(
    conn: &Connection,
    run_id: i64,
    group_id: u32,
) -> Result<Vec<DupMemberDto>, DupError> {
    let mut stmt = conn
        .prepare(
            "SELECT seq, path, size, created_at, modified_at, flags, keep
             FROM dup_member
             WHERE run_id = ?1 AND group_id = ?2
             ORDER BY seq ASC;",
        )
        .map_err(|e| DupError::Internal(format!("prepare query_dup_members: {}", e)))?;

    let rows = stmt
        .query_map(params![run_id, group_id], |row| {
            let seq: u32 = row.get(0)?;
            let path: String = row.get(1)?;
            let size: i64 = row.get(2)?;
            let created_at: i64 = row.get(3)?;
            let modified_at: i64 = row.get(4)?;
            let flags: u32 = row.get(5)?;
            let keep_int: i64 = row.get(6)?;

            Ok(DupMemberDto {
                run_id,
                group_id,
                seq,
                path,
                size: size as u64,
                created_at: created_at as u64,
                modified_at: modified_at as u64,
                flags,
                keep: keep_int != 0,
            })
        })
        .map_err(|e| DupError::Internal(format!("query_dup_members: {}", e)))?;

    let mut result = Vec::new();
    for r in rows {
        result.push(r.map_err(|e| DupError::Internal(format!("row err: {}", e)))?);
    }
    Ok(result)
}

/// Updates the keep flags for members of a group in SQLite.
/// Rejects with E-DUP-001 if keep_seqs is empty.
pub fn update_member_keep(
    conn: &mut Connection,
    run_id: i64,
    group_id: u32,
    keep_seqs: &[u32],
) -> Result<(), DupError> {
    if keep_seqs.is_empty() {
        return Err(DupError::AllMembersDeleted {
            group_id: group_id as i64,
        });
    }

    let tx = conn
        .transaction()
        .map_err(|e| DupError::Internal(format!("begin update_member_keep tx: {}", e)))?;

    {
        tx.execute(
            "UPDATE dup_member SET keep = 0 WHERE run_id = ?1 AND group_id = ?2;",
            params![run_id, group_id],
        )
        .map_err(|e| DupError::Internal(format!("reset keep flags: {}", e)))?;

        let mut stmt = tx
            .prepare(
                "UPDATE dup_member SET keep = 1 WHERE run_id = ?1 AND group_id = ?2 AND seq = ?3;",
            )
            .map_err(|e| DupError::Internal(format!("prepare update keep: {}", e)))?;

        for &seq in keep_seqs {
            stmt.execute(params![run_id, group_id, seq])
                .map_err(|e| DupError::Internal(format!("set keep flag for seq {}: {}", seq, e)))?;
        }
    }

    tx.commit()
        .map_err(|e| DupError::Internal(format!("commit update_member_keep tx: {}", e)))?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)]
mod tests {
    use super::*;

    #[test]
    fn test_hash_cache_roundtrip_and_version_invalidation() {
        let dir = std::env::temp_dir().join(format!("test_hash_cache_{}", current_epoch_secs()));
        let _ = std::fs::create_dir_all(&dir);
        let db_path = dir.join("vol_test.hash.db");

        let conn = open_hash_db(&db_path).expect("open hash db");
        let key = compute_path_key(r"C:\Docs\Report.docx");
        let size = 102400u64;
        let mtime = 1700000000u64;

        // Chưa có trong cache
        let cached = get_cached_hash(&conn, &key, size, mtime, 1).expect("get cached");
        assert!(cached.is_none());

        // Ghi partial hash
        upsert_partial_hash(&conn, &key, size, mtime, 0x1234_5678, 1, mtime)
            .expect("upsert partial");
        let cached = get_cached_hash(&conn, &key, size, mtime, 1)
            .expect("get cached")
            .unwrap();
        assert_eq!(cached.partial, Some(0x1234_5678));
        assert!(cached.full.is_none());

        // Ghi full hash
        let full_hash = [0xABu8; 32];
        upsert_full_hash(&conn, &key, size, mtime, &full_hash, 1, mtime).expect("upsert full");
        let cached = get_cached_hash(&conn, &key, size, mtime, 1)
            .expect("get cached")
            .unwrap();
        assert_eq!(cached.full, Some(full_hash));

        // Invalidate do size đổi
        let invalid_size =
            get_cached_hash(&conn, &key, size + 1, mtime, 1).expect("get invalid size");
        assert!(invalid_size.is_none());

        // Invalidate do mtime đổi
        let invalid_mtime =
            get_cached_hash(&conn, &key, size, mtime + 1, 1).expect("get invalid mtime");
        assert!(invalid_mtime.is_none());

        // Invalidate do hash_ver đổi
        let invalid_ver = get_cached_hash(&conn, &key, size, mtime, 2).expect("get invalid ver");
        assert!(invalid_ver.is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
