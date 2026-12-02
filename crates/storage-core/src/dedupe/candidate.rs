//! Tier 0: Fast candidate selection from index database (`vol_<id>.db`).

use rusqlite::Connection;
use std::collections::{HashMap, HashSet};

use super::options::DupOptions;
use crate::error::DupError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidateFile {
    pub entry_id: i64,
    pub path: String,
    pub size: u64,
    pub modified_at: u64,
    pub created_at: u64,
    pub flags: u32,
    pub file_id: Option<u64>,
}

/// Checks if a normalized path matches excluded system or user patterns.
pub fn is_excluded_path(path: &str, options: &DupOptions) -> bool {
    let norm = path.replace('/', "\\").to_lowercase();

    // Default excluded system folders
    let default_excludes = [
        r"\$recycle.bin\",
        r"\system volume information\",
        r"\windows\",
        r"\program files\",
        r"\program files (x86)\",
        r"\.quarantine\",
    ];

    for excl in &default_excludes {
        if norm.contains(excl) {
            return true;
        }
    }

    if !options.include_appdata && norm.contains(r"\appdata\") {
        return true;
    }

    for user_excl in &options.exclude {
        let u_norm = user_excl.replace('/', "\\").to_lowercase();
        if norm.contains(&u_norm) {
            return true;
        }
    }

    false
}

/// Builds full directory path cache for quick lookup: dir_id -> "dir1\dir2".
pub fn build_dir_path_cache(
    vol_conn: &Connection,
    volume_root: &str,
) -> Result<HashMap<i64, String>, DupError> {
    let mut stmt = vol_conn
        .prepare("SELECT id, parent_id, name FROM dir")
        .map_err(|e| DupError::Internal(format!("prepare dir query: {}", e)))?;

    let mut rows: Vec<(i64, Option<i64>, String)> = Vec::new();
    let dir_iter = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .map_err(|e| DupError::Internal(format!("query dirs: {}", e)))?;

    for d in dir_iter {
        rows.push(d.map_err(|e| DupError::Internal(format!("dir row error: {}", e)))?);
    }

    let mut raw_map: HashMap<i64, (Option<i64>, String)> = HashMap::with_capacity(rows.len());
    for (id, pid, name) in rows {
        raw_map.insert(id, (pid, name));
    }

    let mut path_cache: HashMap<i64, String> = HashMap::with_capacity(raw_map.len());
    let root_prefix = volume_root.trim_end_matches('\\');

    for &dir_id in raw_map.keys() {
        let mut parts = Vec::new();
        let mut curr = Some(dir_id);
        while let Some(cid) = curr {
            if let Some((pid, name)) = raw_map.get(&cid) {
                if !name.is_empty() && name != "\\" && cid != 1 {
                    parts.push(name.as_str());
                }
                curr = *pid;
            } else {
                break;
            }
        }
        parts.reverse();
        let joined = parts.join(r"\");
        let full = if joined.is_empty() {
            format!(r"{}\", root_prefix)
        } else {
            format!(r"{}\{}", root_prefix, joined)
        };
        path_cache.insert(dir_id, full);
    }

    Ok(path_cache)
}

/// Tier 0 Candidate Selection from index database.
/// Filters out: size = 0, size < min_size, dir flag (1), cloud flag (2), reparse flag (16),
/// and excluded system paths. Returns groups of candidate files having the same size with count >= 2.
pub fn select_tier0_candidates(
    vol_conn: &Connection,
    options: &DupOptions,
) -> Result<HashMap<u64, Vec<CandidateFile>>, DupError> {
    let dir_cache = build_dir_path_cache(vol_conn, &options.volume)?;

    // 1. Group by size having count >= 2
    let mut size_stmt = vol_conn
        .prepare(
            "SELECT size FROM entry
             WHERE (flags & 19) = 0 AND size >= ?1
             GROUP BY size HAVING COUNT(*) >= 2",
        )
        .map_err(|e| DupError::Internal(format!("prepare size grouping query: {}", e)))?;

    let size_rows = size_stmt
        .query_map([options.min_size as i64], |row| row.get::<_, i64>(0))
        .map_err(|e| DupError::Internal(format!("query size grouping: {}", e)))?;

    let candidate_sizes: HashSet<u64> =
        size_rows.filter_map(|r| r.ok().map(|s| s as u64)).collect();

    if candidate_sizes.is_empty() {
        return Ok(HashMap::new());
    }

    // 2. Fetch candidates matching those sizes
    let mut entry_stmt = vol_conn
        .prepare(
            "SELECT id, dir_id, name, size, created_at, modified_at, flags, file_id
             FROM entry
             WHERE (flags & 19) = 0 AND size >= ?1",
        )
        .map_err(|e| DupError::Internal(format!("prepare entry query: {}", e)))?;

    let mut candidate_map: HashMap<u64, Vec<CandidateFile>> = HashMap::new();

    let mut rows = entry_stmt
        .query([options.min_size as i64])
        .map_err(|e| DupError::Internal(format!("query entries: {}", e)))?;

    while let Some(row) = rows
        .next()
        .map_err(|e| DupError::Internal(format!("row error: {}", e)))?
    {
        let size: u64 = row.get::<_, i64>(3)? as u64;
        if !candidate_sizes.contains(&size) {
            continue;
        }

        let id: i64 = row.get(0)?;
        let dir_id: i64 = row.get(1)?;
        let name: String = row.get(2)?;
        let created_at: u64 = row.get::<_, i64>(4)? as u64;
        let modified_at: u64 = row.get::<_, i64>(5)? as u64;
        let flags: u32 = row.get::<_, i64>(6)? as u32;
        let file_id: Option<u64> = row.get::<_, Option<i64>>(7)?.map(|fid| fid as u64);

        let dir_path = dir_cache
            .get(&dir_id)
            .cloned()
            .unwrap_or_else(|| options.volume.clone());
        let full_path = if dir_path.ends_with('\\') {
            format!("{}{}", dir_path, name)
        } else {
            format!(r"{}\{}", dir_path, name)
        };

        if is_excluded_path(&full_path, options) {
            continue;
        }

        candidate_map.entry(size).or_default().push(CandidateFile {
            entry_id: id,
            path: full_path,
            size,
            modified_at,
            created_at,
            flags,
            file_id,
        });
    }

    // Retain only size groups with >= 2 files after path exclusions
    candidate_map.retain(|_, files| files.len() >= 2);

    Ok(candidate_map)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_excluded_path() {
        let opts = DupOptions {
            volume: "C:".to_string(),
            min_size: 1024,
            exclude: vec!["custom_excluded".to_string()],
            keep_folders: vec![],
            include_appdata: false,
            threads: 1,
        };

        assert!(is_excluded_path(r"C:\$Recycle.Bin\trash.bin", &opts));
        assert!(is_excluded_path(r"C:\Windows\System32\cmd.exe", &opts));
        assert!(is_excluded_path(
            r"C:\Users\John\AppData\Local\Temp\foo.tmp",
            &opts
        ));
        assert!(is_excluded_path(r"C:\Work\custom_excluded\data.csv", &opts));
        assert!(!is_excluded_path(
            r"C:\Users\John\Documents\report.docx",
            &opts
        ));
    }
}
