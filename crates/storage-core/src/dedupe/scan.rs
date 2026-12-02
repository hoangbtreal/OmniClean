//! Tier 2 BLAKE3 full file hashing, hardlink coalescing, and concurrent change verification.

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use rusqlite::Connection;

use super::cache::{self, compute_path_key, current_epoch_secs, CURRENT_HASH_VER};
use super::candidate::CandidateFile;
use super::sample::open_file_read_shared;
use super::Tier1Group;
use crate::error::DupError;

pub const FULL_HASH_BUF_SIZE: usize = 1024 * 1024; // 1 MiB buffer

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DupMemberRecord {
    pub candidate: CandidateFile,
    pub is_hardlink: bool,
    pub keep: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DupGroupRecord {
    pub group_id: u32,
    pub size: u64,
    pub blake3_hash: [u8; 32],
    pub members: Vec<DupMemberRecord>,
    pub reclaimable_bytes: u64,
}

#[derive(Debug, Default, Clone)]
pub struct Tier2Stats {
    pub groups_evaluated: usize,
    pub files_evaluated: usize,
    pub cache_hits: usize,
    pub bytes_hashed: u64,
    pub read_errors: usize,
    pub modified_during_hash: usize,
    pub hardlinks_coalesced: usize,
    pub final_dup_groups: usize,
}

/// Retrieves physical file identity (Volume Serial Number, 64-bit File Index).
#[cfg(windows)]
pub fn get_file_identity(file: &File) -> std::io::Result<(u32, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };

    let handle = HANDLE(file.as_raw_handle() as _);
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    let res = unsafe { GetFileInformationByHandle(handle, &mut info) };
    if res.is_ok() {
        let file_id = ((info.nFileIndexHigh as u64) << 32) | (info.nFileIndexLow as u64);
        Ok((info.dwVolumeSerialNumber, file_id))
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(not(windows))]
pub fn get_file_identity(file: &File) -> std::io::Result<(u32, u64)> {
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata()?;
    Ok((meta.dev() as u32, meta.ino()))
}

/// Computes BLAKE3 32-byte cryptographic hash of the entire file and extracts physical file identity (file_id)
/// in a single file open operation.
/// Reads sequentially using an internal 64 KiB buffer without memory mapping (mmap).
/// Verifies size and mtime before and after hashing to detect concurrent modification.
pub fn compute_blake3_and_file_id(
    path: &Path,
    expected_size: u64,
    expected_mtime: u64,
) -> Result<([u8; 32], u64), DupError> {
    let file = open_file_read_shared(path).map_err(DupError::Io)?;

    let file_id = {
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            use windows::Win32::Foundation::HANDLE;
            use windows::Win32::Storage::FileSystem::{
                GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
            };
            let raw_handle = file.as_raw_handle();
            let mut info = BY_HANDLE_FILE_INFORMATION::default();
            if unsafe { GetFileInformationByHandle(HANDLE(raw_handle), &mut info) }.is_ok() {
                ((info.nFileIndexHigh as u64) << 32) | (info.nFileIndexLow as u64)
            } else {
                0
            }
        }
        #[cfg(not(windows))]
        {
            use std::os::unix::fs::MetadataExt;
            file.metadata().map(|m| m.ino()).unwrap_or(0)
        }
    };

    let mut reader = std::io::BufReader::with_capacity(64 * 1024, file);
    let mut hasher = blake3::Hasher::new();
    let mut buf = [0u8; 64 * 1024];
    let mut bytes_read_total = 0u64;

    loop {
        let n = reader.read(&mut buf).map_err(DupError::Io)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        bytes_read_total += n as u64;
    }

    if bytes_read_total != expected_size {
        return Err(DupError::MemberChangedOrMissing {
            path: path.to_string_lossy().to_string(),
        });
    }

    // Verify metadata hasn't changed during hashing
    let meta = std::fs::metadata(path).map_err(DupError::Io)?;
    let current_mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);

    if meta.len() != expected_size || (expected_mtime > 0 && current_mtime != expected_mtime) {
        return Err(DupError::MemberChangedOrMissing {
            path: path.to_string_lossy().to_string(),
        });
    }

    Ok((*hasher.finalize().as_bytes(), file_id))
}

/// Computes BLAKE3 32-byte cryptographic hash of the entire file.
pub fn compute_blake3_full(
    path: &Path,
    expected_size: u64,
    expected_mtime: u64,
) -> Result<[u8; 32], DupError> {
    compute_blake3_and_file_id(path, expected_size, expected_mtime).map(|(h, _)| h)
}

/// Runs Tier 2 BLAKE3 full hashing on survived Tier 1 groups.
/// Performs hardlink coalescing: files sharing identical physical identity (vol, file_id)
/// within the same group are merged, and groups with fewer than 2 distinct physical files
/// are dropped.
pub fn filter_tier2_blake3(
    hash_conn: &Connection,
    tier1_groups: Vec<Tier1Group>,
    stats: &mut Tier2Stats,
) -> Result<Vec<DupGroupRecord>, DupError> {
    let now = current_epoch_secs();
    let mut final_groups = Vec::new();
    let mut next_group_id = 1u32;

    for group in tier1_groups {
        stats.groups_evaluated += 1;
        let mut full_hash_map: HashMap<[u8; 32], Vec<CandidateFile>> = HashMap::new();

        for candidate in group.candidates {
            stats.files_evaluated += 1;
            let path = Path::new(&candidate.path);
            let path_key = compute_path_key(&candidate.path);

            let cached = cache::get_cached_hash(
                hash_conn,
                &path_key,
                candidate.size,
                candidate.modified_at,
                CURRENT_HASH_VER,
            )?;

            let full_hash = if let Some(h) = cached.and_then(|c| c.full) {
                stats.cache_hits += 1;
                h
            } else {
                match compute_blake3_full(path, candidate.size, candidate.modified_at) {
                    Ok(h) => {
                        stats.bytes_hashed += candidate.size;
                        let _ = cache::upsert_full_hash(
                            hash_conn,
                            &path_key,
                            candidate.size,
                            candidate.modified_at,
                            &h,
                            CURRENT_HASH_VER,
                            now,
                        );
                        h
                    }
                    Err(DupError::MemberChangedOrMissing { .. }) => {
                        stats.modified_during_hash += 1;
                        continue;
                    }
                    Err(_) => {
                        stats.read_errors += 1;
                        continue;
                    }
                }
            };

            full_hash_map.entry(full_hash).or_default().push(candidate);
        }

        for (blake3_hash, matching_candidates) in full_hash_map {
            if matching_candidates.len() < 2 {
                continue;
            }

            // Hardlink coalescing
            let mut physical_identities: HashMap<(u32, u64), usize> = HashMap::new();
            let mut members = Vec::new();

            for cand in matching_candidates {
                let mut is_hardlink = false;
                if let Ok(f) = open_file_read_shared(Path::new(&cand.path)) {
                    if let Ok(identity) = get_file_identity(&f) {
                        match physical_identities.entry(identity) {
                            std::collections::hash_map::Entry::Occupied(_) => {
                                is_hardlink = true;
                                stats.hardlinks_coalesced += 1;
                            }
                            std::collections::hash_map::Entry::Vacant(e) => {
                                e.insert(members.len());
                            }
                        }
                    }
                }

                members.push(DupMemberRecord {
                    candidate: cand,
                    is_hardlink,
                    keep: false,
                });
            }

            // A group must have at least 2 distinct physical files (non-hardlinks)
            let distinct_physical_count = members.iter().filter(|m| !m.is_hardlink).count();
            if distinct_physical_count < 2 {
                continue;
            }

            let non_hardlink_members = members.iter().filter(|m| !m.is_hardlink).count() as u64;
            let reclaimable = group
                .size
                .saturating_mul(non_hardlink_members.saturating_sub(1));

            final_groups.push(DupGroupRecord {
                group_id: next_group_id,
                size: group.size,
                blake3_hash,
                members,
                reclaimable_bytes: reclaimable,
            });
            next_group_id += 1;
        }
    }

    stats.final_dup_groups = final_groups.len();
    Ok(final_groups)
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)]
mod tests {
    use super::*;
    use std::io::Write;

    fn temp_test_dir(tag: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("myoffice_s05_t05_{}_{}", tag, current_epoch_secs()));
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn s05_ac_03_and_05_and_06_tier2_blake3_and_hardlink_coalescing() {
        let dir = temp_test_dir("t2_hardlink");
        let hash_db = dir.join("vol_test.hash.db");
        let hash_conn = cache::open_hash_db(&hash_db).expect("open hash db");

        let size = 64 * 1024u64;
        let content = vec![0x88u8; size as usize];

        let file_orig = dir.join("file_orig.bin");
        File::create(&file_orig)
            .unwrap()
            .write_all(&content)
            .unwrap();

        let file_dup = dir.join("file_dup.bin");
        File::create(&file_dup)
            .unwrap()
            .write_all(&content)
            .unwrap();

        // Tạo hardlink của file_orig
        let file_link = dir.join("file_link.bin");
        #[cfg(windows)]
        let has_link = std::fs::hard_link(&file_orig, &file_link).is_ok();
        #[cfg(not(windows))]
        let has_link = std::fs::hard_link(&file_orig, &file_link).is_ok();

        let get_mtime = |p: &Path| -> u64 {
            std::fs::metadata(p)
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0)
        };

        let mtime_orig = get_mtime(&file_orig);
        let mtime_dup = get_mtime(&file_dup);
        let mtime_link = if has_link { get_mtime(&file_link) } else { 0 };

        let mut candidates = vec![
            CandidateFile {
                entry_id: 1,
                path: file_orig.to_string_lossy().to_string(),
                size,
                modified_at: mtime_orig,
                created_at: 900,
                flags: 0,
                file_id: Some(101),
            },
            CandidateFile {
                entry_id: 2,
                path: file_dup.to_string_lossy().to_string(),
                size,
                modified_at: mtime_dup,
                created_at: 900,
                flags: 0,
                file_id: Some(102),
            },
        ];

        if has_link {
            candidates.push(CandidateFile {
                entry_id: 3,
                path: file_link.to_string_lossy().to_string(),
                size,
                modified_at: mtime_link,
                created_at: 900,
                flags: 0,
                file_id: Some(101),
            });
        }

        let tier1_group = Tier1Group {
            size,
            partial_hash: 12345,
            candidates,
        };

        let mut stats = Tier2Stats::default();
        let dup_groups =
            filter_tier2_blake3(&hash_conn, vec![tier1_group], &mut stats).expect("tier 2 filter");

        assert_eq!(dup_groups.len(), 1);
        let g = &dup_groups[0];
        assert_eq!(g.size, size);

        if has_link {
            assert_eq!(g.members.len(), 3);
            let hardlinks = g.members.iter().filter(|m| m.is_hardlink).count();
            assert_eq!(hardlinks, 1);
            // Reclaimable = size * (2 physical - 1) = size * 1
            assert_eq!(g.reclaimable_bytes, size);
        } else {
            assert_eq!(g.members.len(), 2);
            assert_eq!(g.reclaimable_bytes, size);
        }

        // Test AC-06: tệp bị sửa đổi hoặc xóa trong lúc băm -> bỏ qua tệp
        let ghost_cand = CandidateFile {
            entry_id: 99,
            path: dir.join("non_existent.bin").to_string_lossy().to_string(),
            size: 1000,
            modified_at: 1000,
            created_at: 900,
            flags: 0,
            file_id: None,
        };
        let bad_group = Tier1Group {
            size: 1000,
            partial_hash: 999,
            candidates: vec![ghost_cand],
        };
        let mut stats_bad = Tier2Stats::default();
        let res =
            filter_tier2_blake3(&hash_conn, vec![bad_group], &mut stats_bad).expect("run on ghost");
        assert_eq!(res.len(), 0);
        assert_eq!(stats_bad.read_errors, 1);
    }
}
