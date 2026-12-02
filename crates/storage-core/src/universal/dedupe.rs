use rusqlite::{params, Connection};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use tracing::{info, warn};

use super::scheduler::{compute_file_hash_with_policy, IoPolicy};
use super::writer::DbWriterHandle;
use crate::error::IndexError;

#[derive(Debug, Clone)]
pub struct DedupeOptions {
    pub min_size: u64,
    pub chunk_size: usize,
    pub dry_run: bool,
    pub prefer_volume_id: Option<i64>,
}

impl Default for DedupeOptions {
    fn default() -> Self {
        Self {
            min_size: 4096,    // 4 KB default
            chunk_size: 16384, // 16 KB default
            dry_run: true,     // Safety default: dry-run only
            prefer_volume_id: None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct DedupeStats {
    pub total_candidates: u64,
    pub tier0_unique_size_filtered: u64,
    pub tier0_hardlink_filtered: u64,
    pub tier1_sampled_count: u64,
    pub tier1_unique_sample_filtered: u64,
    pub tier2_full_hashed_count: u64,
    pub duplicate_groups_count: u64,
    pub duplicate_files_count: u64,
    pub reclaimable_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct DedupeMember {
    pub file_id_num: i64,
    pub volume_id: i64,
    pub file_id: Option<u64>,
    pub path: String,
    pub size: u64,
    pub is_keep: bool,
}

#[derive(Debug, Clone)]
pub struct DedupeGroup {
    pub full_hash: [u8; 32],
    pub file_size: u64,
    pub members: Vec<DedupeMember>,
}

/// Computes BLAKE3 hash of head + tail chunks (default 16 KiB each).
pub fn compute_head_tail_hash(
    path: &Path,
    file_size: u64,
    chunk_size: usize,
) -> std::io::Result<[u8; 32]> {
    let mut file = File::open(path)?;
    let mut hasher = blake3::Hasher::new();

    let head_len = chunk_size.min(file_size as usize);
    let mut head_buf = vec![0u8; head_len];
    file.read_exact(&mut head_buf)?;
    hasher.update(&head_buf);

    if file_size > (head_len as u64) {
        let tail_len = chunk_size.min((file_size - head_len as u64) as usize);
        file.seek(SeekFrom::End(-(tail_len as i64)))?;
        let mut tail_buf = vec![0u8; tail_len];
        file.read_exact(&mut tail_buf)?;
        hasher.update(&tail_buf);
    }

    Ok(*hasher.finalize().as_bytes())
}

/// Executes the full 3-tier cache-aware deduplication pipeline:
/// Tier 0: Filter unique sizes & hardlinks
/// Tier 1: Head + Tail 16KB BLAKE3 sample
/// Tier 2: Full cryptographic BLAKE3 hash (honoring IoPolicy & cache)
pub fn run_dedupe_pipeline(
    conn: &Connection,
    writer_handle: &DbWriterHandle,
    opts: &DedupeOptions,
    policy: &IoPolicy,
) -> Result<(Vec<DedupeGroup>, DedupeStats), IndexError> {
    let mut stats = DedupeStats::default();

    // 1. Tier 0: Query files grouped by size >= min_size, skip cloud stubs
    let mut stmt = conn
        .prepare(
            "SELECT id, volume_id, file_id, path, size, mtime_ns, partial_hash, full_hash
             FROM files
             WHERE size >= ?1 AND is_cloud_stub = 0
             ORDER BY size DESC",
        )
        .map_err(|e| IndexError::DbWrite {
            detail: e.to_string(),
        })?;

    struct RawCand {
        id: i64,
        volume_id: i64,
        file_id: Option<u64>,
        path: String,
        size: u64,
        _mtime_ns: i64,
        partial_hash: Option<[u8; 32]>,
        full_hash: Option<[u8; 32]>,
    }

    let rows = stmt
        .query_map(params![opts.min_size as i64], |r| {
            let fid_bytes: Option<Vec<u8>> = r.get(2)?;
            let fid = fid_bytes.and_then(|b| {
                if b.len() == 8 {
                    let mut arr = [0u8; 8];
                    arr.copy_from_slice(&b);
                    Some(u64::from_le_bytes(arr))
                } else {
                    None
                }
            });

            let p_bytes: Option<Vec<u8>> = r.get(6)?;
            let partial = p_bytes.and_then(|b| {
                if b.len() == 32 {
                    let mut arr = [0u8; 32];
                    arr.copy_from_slice(&b);
                    Some(arr)
                } else {
                    None
                }
            });

            let f_bytes: Option<Vec<u8>> = r.get(7)?;
            let full = f_bytes.and_then(|b| {
                if b.len() == 32 {
                    let mut arr = [0u8; 32];
                    arr.copy_from_slice(&b);
                    Some(arr)
                } else {
                    None
                }
            });

            Ok(RawCand {
                id: r.get(0)?,
                volume_id: r.get(1)?,
                file_id: fid,
                path: r.get(3)?,
                size: r.get::<_, i64>(4)? as u64,
                _mtime_ns: r.get(5)?,
                partial_hash: partial,
                full_hash: full,
            })
        })
        .map_err(|e| IndexError::DbWrite {
            detail: e.to_string(),
        })?;

    let mut size_buckets: HashMap<u64, Vec<RawCand>> = HashMap::new();
    for r in rows.flatten() {
        stats.total_candidates += 1;
        size_buckets.entry(r.size).or_default().push(r);
    }

    // Filter unique sizes (Tier 0)
    let mut candidate_pool: Vec<RawCand> = Vec::new();
    for (_sz, list) in size_buckets {
        if list.len() < 2 {
            stats.tier0_unique_size_filtered += list.len() as u64;
            continue;
        }

        // Filter hardlinks: same (volume_id, file_id) are not true duplicates
        let mut seen_fids = std::collections::HashSet::new();
        for item in list {
            if let Some(fid) = item.file_id {
                if !seen_fids.insert((item.volume_id, fid)) {
                    stats.tier0_hardlink_filtered += 1;
                    continue;
                }
            }
            candidate_pool.push(item);
        }
    }

    // 2. Tier 1: Head + Tail 16 KB BLAKE3 sampling
    let mut sample_buckets: HashMap<(u64, [u8; 32]), Vec<RawCand>> = HashMap::new();
    let mut hash_updates = Vec::new();

    for mut item in candidate_pool {
        stats.tier1_sampled_count += 1;
        let p_hash = if let Some(cached_p) = item.partial_hash {
            cached_p
        } else {
            let path_obj = Path::new(&item.path);
            match compute_head_tail_hash(path_obj, item.size, opts.chunk_size) {
                Ok(h) => {
                    item.partial_hash = Some(h);
                    hash_updates.push(super::types::HashUpdate {
                        volume_id: item.volume_id,
                        path: item.path.clone(),
                        partial_hash: Some(h),
                        full_hash: None,
                        hash_algo_ver: Some(1),
                    });
                    h
                }
                Err(err) => {
                    warn!("Could not read sample for {}: {err}", item.path);
                    continue;
                }
            }
        };

        sample_buckets
            .entry((item.size, p_hash))
            .or_default()
            .push(item);
    }

    if !hash_updates.is_empty() {
        let _ = writer_handle.update_hashes_batch(hash_updates);
    }

    // Filter unique sample hashes
    let mut tier2_pool: Vec<RawCand> = Vec::new();
    for (_key, list) in sample_buckets {
        if list.len() < 2 {
            stats.tier1_unique_sample_filtered += list.len() as u64;
            continue;
        }
        tier2_pool.extend(list);
    }

    // 3. Tier 2: Full BLAKE3 cryptographic hash
    let mut full_hash_buckets: HashMap<(u64, [u8; 32]), Vec<RawCand>> = HashMap::new();
    let mut full_hash_updates = Vec::new();

    for mut item in tier2_pool {
        stats.tier2_full_hashed_count += 1;
        let f_hash = if let Some(cached_f) = item.full_hash {
            cached_f
        } else {
            let path_obj = Path::new(&item.path);
            match compute_file_hash_with_policy(path_obj, item.size, policy) {
                Ok(h) => {
                    item.full_hash = Some(h);
                    full_hash_updates.push(super::types::HashUpdate {
                        volume_id: item.volume_id,
                        path: item.path.clone(),
                        partial_hash: item.partial_hash,
                        full_hash: Some(h),
                        hash_algo_ver: Some(1),
                    });
                    h
                }
                Err(err) => {
                    warn!("Could not read full file for {}: {err}", item.path);
                    continue;
                }
            }
        };

        full_hash_buckets
            .entry((item.size, f_hash))
            .or_default()
            .push(item);
    }

    if !full_hash_updates.is_empty() {
        let _ = writer_handle.update_hashes_batch(full_hash_updates);
    }

    // 4. Form duplicate groups and designate kept file
    let mut groups = Vec::new();

    for ((size, hash), mut members) in full_hash_buckets {
        if members.len() < 2 {
            continue;
        }

        stats.duplicate_groups_count += 1;
        stats.duplicate_files_count += (members.len() - 1) as u64;
        stats.reclaimable_bytes += size * ((members.len() - 1) as u64);

        // Sorting rule for kept file:
        // 1. Prefer volume if specified
        // 2. Shortest path length
        // 3. Alphabetical determinism
        members.sort_by(|a, b| {
            if let Some(prefer_vol) = opts.prefer_volume_id {
                let a_pref = a.volume_id == prefer_vol;
                let b_pref = b.volume_id == prefer_vol;
                if a_pref != b_pref {
                    return b_pref.cmp(&a_pref);
                }
            }
            match a.path.len().cmp(&b.path.len()) {
                std::cmp::Ordering::Equal => a.path.cmp(&b.path),
                other => other,
            }
        });

        let mut group_members = Vec::new();
        for (idx, m) in members.into_iter().enumerate() {
            let is_keep = idx == 0; // Primary kept file
            group_members.push(DedupeMember {
                file_id_num: m.id,
                volume_id: m.volume_id,
                file_id: m.file_id,
                path: m.path,
                size: m.size,
                is_keep,
            });
        }

        groups.push(DedupeGroup {
            full_hash: hash,
            file_size: size,
            members: group_members,
        });
    }

    info!(
        "Dedupe pipeline complete: {} candidate files -> {} duplicate groups found ({} reclaimable bytes)",
        stats.total_candidates, stats.duplicate_groups_count, stats.reclaimable_bytes
    );

    Ok((groups, stats))
}
