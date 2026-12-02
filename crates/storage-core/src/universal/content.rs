use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use super::vi::normalize_vi;
use crate::error::IndexError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContentHit {
    pub content_key_hex: String,
    pub text_len: usize,
    pub snippet: String,
    pub matching_paths: Vec<String>,
}

/// Indexes extracted text under its content_key (full_hash).
/// Content is stored once per hash (deduplicated document index).
pub fn index_document_content(
    conn: &Connection,
    content_key: &[u8; 32],
    raw_text: &str,
) -> Result<i64, IndexError> {
    let (text_vi, text_ascii) = normalize_vi(raw_text);
    let key_blob = content_key.to_vec();

    // 1. Insert into docs table
    conn.execute(
        "INSERT INTO docs (content_key, text_len)
         VALUES (?1, ?2)
         ON CONFLICT(content_key) DO UPDATE SET text_len = excluded.text_len",
        params![key_blob, raw_text.len() as i64],
    )
    .map_err(|e| IndexError::DbWrite {
        detail: e.to_string(),
    })?;

    let doc_id: i64 = conn
        .query_row(
            "SELECT rowid FROM docs WHERE content_key = ?1",
            params![key_blob],
            |r| r.get(0),
        )
        .map_err(|e| IndexError::DbWrite {
            detail: e.to_string(),
        })?;

    // 2. Insert into content_fts virtual table
    let _ = conn.execute("DELETE FROM content_fts WHERE rowid = ?1", params![doc_id]);

    conn.execute(
        "INSERT INTO content_fts (rowid, text_vi, text_ascii) VALUES (?1, ?2, ?3)",
        params![doc_id, text_vi, text_ascii],
    )
    .map_err(|e| IndexError::DbWrite {
        detail: e.to_string(),
    })?;

    Ok(doc_id)
}

/// Searches document contents using Vietnamese-aware FTS5 ranking.
/// Supports both accented and unaccented queries (e.g. "hop dong" -> "Hợp đồng").
pub fn search_by_content(
    conn: &Connection,
    query: &str,
    limit: usize,
) -> Result<Vec<ContentHit>, IndexError> {
    let (_query_vi, query_ascii) = normalize_vi(query);
    if query_ascii.trim().is_empty() {
        return Ok(Vec::new());
    }

    // FTS5 MATCH format
    let escaped_ascii = query_ascii.replace('"', "\"\"");
    let match_expr = format!("\"{}\"", escaped_ascii.trim());

    let mut stmt = conn
        .prepare(
            "SELECT d.content_key, d.text_len, snippet(content_fts, 0, '<b>', '</b>', '...', 32)
             FROM content_fts
             JOIN docs d ON content_fts.rowid = d.rowid
             WHERE content_fts MATCH ?1
             ORDER BY bm25(content_fts)
             LIMIT ?2",
        )
        .map_err(|e| IndexError::DbWrite {
            detail: e.to_string(),
        })?;

    let rows = stmt
        .query_map(params![match_expr, limit as i64], |r| {
            let key_blob: Vec<u8> = r.get(0)?;
            let text_len = r.get::<_, i64>(1)? as usize;
            let snippet = r.get::<_, Option<String>>(2)?.unwrap_or_default();
            Ok((key_blob, text_len, snippet))
        })
        .map_err(|e| IndexError::DbWrite {
            detail: e.to_string(),
        })?;

    let mut hits = Vec::new();

    let mut files_stmt = conn
        .prepare("SELECT path FROM files WHERE full_hash = ?1 LIMIT 10")
        .map_err(|e| IndexError::DbWrite {
            detail: e.to_string(),
        })?;

    for row_res in rows.flatten() {
        let (key_blob, text_len, snippet) = row_res;
        let key_hex = key_blob
            .iter()
            .map(|b| format!("{:02x}", b))
            .collect::<String>();

        let paths_res = files_stmt.query_map(params![key_blob], |r| r.get::<_, String>(0));
        let paths: Vec<String> = paths_res
            .map(|mapped| mapped.flatten().collect())
            .unwrap_or_default();

        hits.push(ContentHit {
            content_key_hex: key_hex,
            text_len,
            snippet,
            matching_paths: paths,
        });
    }

    Ok(hits)
}
