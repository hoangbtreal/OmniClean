use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use tracing::info;

use crate::error::IndexError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchHit {
    pub id: i64,
    pub volume_id: i64,
    pub path: String,
    pub name: String,
    pub ext: Option<String>,
    pub size: u64,
    pub mtime_ns: i64,
    pub full_hash: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct SearchFilter {
    pub extensions: Option<Vec<String>>,
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
    pub limit: usize,
}

impl SearchFilter {
    pub fn with_limit(limit: usize) -> Self {
        Self {
            limit: limit.max(1),
            ..Default::default()
        }
    }
}

/// Formats a raw user query string into a safe FTS5 trigram MATCH query.
/// Trigram tokenizer matches substrings of 3+ characters.
pub fn format_trigram_query(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    // Escape double quotes inside query
    let escaped = trimmed.replace('"', "\"\"");
    format!("\"{}\"", escaped)
}

/// Searches files by name or path using the SQLite FTS5 trigram virtual table.
/// Provides sub-50ms instant response on datasets with millions of indexed files.
pub fn search_by_name(
    conn: &Connection,
    query: &str,
    filter: &SearchFilter,
) -> Result<Vec<SearchHit>, IndexError> {
    let start = std::time::Instant::now();
    let trigram_query = format_trigram_query(query);

    if trigram_query.is_empty() {
        return Ok(Vec::new());
    }

    let mut sql = String::from(
        "SELECT f.id, f.volume_id, f.path, f.name, f.ext, f.size, f.mtime_ns, f.full_hash
         FROM name_fts
         JOIN files f ON name_fts.rowid = f.id
         WHERE name_fts MATCH ?1",
    );

    if let Some(min_s) = filter.min_size {
        sql.push_str(&format!(" AND f.size >= {}", min_s));
    }
    if let Some(max_s) = filter.max_size {
        sql.push_str(&format!(" AND f.size <= {}", max_s));
    }

    sql.push_str(" ORDER BY bm25(name_fts) LIMIT ?2");

    let limit = if filter.limit == 0 { 100 } else { filter.limit };

    let mut stmt = conn.prepare(&sql).map_err(|e| IndexError::DbWrite {
        detail: e.to_string(),
    })?;

    let rows = stmt
        .query_map(params![trigram_query, limit as i64], |r| {
            let f_bytes: Option<Vec<u8>> = r.get(7)?;
            let hash_hex = f_bytes.map(|b| {
                b.iter()
                    .map(|byte| format!("{:02x}", byte))
                    .collect::<String>()
            });

            Ok(SearchHit {
                id: r.get(0)?,
                volume_id: r.get(1)?,
                path: r.get(2)?,
                name: r.get(3)?,
                ext: r.get(4)?,
                size: r.get::<_, i64>(5)? as u64,
                mtime_ns: r.get(6)?,
                full_hash: hash_hex,
            })
        })
        .map_err(|e| IndexError::DbWrite {
            detail: e.to_string(),
        })?;

    let mut results = Vec::new();
    for hit_res in rows.flatten() {
        if let Some(ref allowed_exts) = filter.extensions {
            let hit_ext = hit_res
                .ext
                .as_deref()
                .unwrap_or_default()
                .to_ascii_lowercase();
            if !allowed_exts
                .iter()
                .any(|e| e.eq_ignore_ascii_case(&hit_ext))
            {
                continue;
            }
        }
        results.push(hit_res);
    }

    info!(
        "Name search for '{}' completed in {:?} ({} results returned)",
        query,
        start.elapsed(),
        results.len()
    );

    Ok(results)
}
