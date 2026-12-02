//! Deduplication engine: 3-tier hashing, SQLite cache, and safe S04 action planning.

pub mod cache;
pub mod candidate;
pub mod engine;
pub mod options;
pub mod plan;
pub mod rules;
pub mod sample;
pub mod scan;
pub mod xxh3;

use rusqlite::Connection;
use std::collections::HashMap;
use std::path::Path;

pub use cache::{
    compute_path_key, create_dup_run, current_epoch_secs, get_cached_hash, open_hash_db,
    query_dup_groups_page, query_dup_members, update_dup_run_state, update_member_keep,
    upsert_full_hash, upsert_partial_hash, CachedHashes, DupGroupDto, DupMemberDto,
    CURRENT_HASH_VER,
};
pub use candidate::{is_excluded_path, select_tier0_candidates, CandidateFile};
pub use engine::{
    run_dedupe_pipeline, DupEstimate, DupProgress, ScanOutcome, TIER2_CONFIRM_THRESHOLD_BYTES,
};
pub use options::DupOptions;
pub use plan::{build_dedupe_plan, load_dup_groups_from_db, set_group_keep};
pub use rules::apply_keep_rules;
pub use sample::{compute_3sample_hash, open_file_read_shared};
pub use scan::{
    compute_blake3_and_file_id, compute_blake3_full, filter_tier2_blake3, DupGroupRecord,
    DupMemberRecord, Tier2Stats,
};
pub use xxh3::xxh3_64;

use crate::error::DupError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tier1Group {
    pub size: u64,
    pub partial_hash: i64,
    pub candidates: Vec<CandidateFile>,
}

#[derive(Debug, Default, Clone)]
pub struct Tier1Stats {
    pub files_evaluated: u64,
    pub cache_hits: u64,
    pub read_errors: u64,
    pub groups_survived: usize,
    pub files_survived: usize,
}

/// Runs Tier 1 3-sample xxh3 hashing on Tier 0 candidates.
/// Checks `hash_cache` first. Only files sharing both `size` and `partial_hash`
/// with count >= 2 proceed to Tier 2.
pub fn filter_tier1_samples(
    hash_conn: &Connection,
    tier0_candidates: HashMap<u64, Vec<CandidateFile>>,
    stats: &mut Tier1Stats,
) -> Result<Vec<Tier1Group>, DupError> {
    let now = current_epoch_secs();
    let mut survived_groups = Vec::new();

    for (size, files) in tier0_candidates {
        let mut partial_map: HashMap<i64, Vec<CandidateFile>> = HashMap::new();

        for file in files {
            stats.files_evaluated += 1;
            let path_key = compute_path_key(&file.path);

            let cached = cache::get_cached_hash(
                hash_conn,
                &path_key,
                file.size,
                file.modified_at,
                CURRENT_HASH_VER,
            )?;

            let partial = if let Some(c) = cached.and_then(|c| c.partial) {
                stats.cache_hits += 1;
                c
            } else {
                match compute_3sample_hash(Path::new(&file.path), file.size) {
                    Ok(p) => {
                        let _ = cache::upsert_partial_hash(
                            hash_conn,
                            &path_key,
                            file.size,
                            file.modified_at,
                            p,
                            CURRENT_HASH_VER,
                            now,
                        );
                        p
                    }
                    Err(_) => {
                        // File locked, permission denied, or modified/removed
                        stats.read_errors += 1;
                        continue;
                    }
                }
            };

            partial_map.entry(partial).or_default().push(file);
        }

        // Only keep subgroups with >= 2 files
        for (partial_hash, matching_files) in partial_map {
            if matching_files.len() >= 2 {
                stats.files_survived += matching_files.len();
                survived_groups.push(Tier1Group {
                    size,
                    partial_hash,
                    candidates: matching_files,
                });
            }
        }
    }

    stats.groups_survived = survived_groups.len();
    Ok(survived_groups)
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;

    fn temp_test_dir(tag: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("myoffice_s05_t04_{}_{}", tag, current_epoch_secs()));
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn s05_ac_01_tier0_candidate_filtering() {
        let dir = temp_test_dir("ac01");
        let vol_db_path = dir.join("vol_c.db");

        let vol_conn = Connection::open(&vol_db_path).expect("open vol db");
        vol_conn
            .execute_batch(
                "CREATE TABLE dir (id INTEGER PRIMARY KEY, parent_id INTEGER, name TEXT, depth INTEGER, total_size INTEGER, total_files INTEGER, total_dirs INTEGER, flags INTEGER);
                 CREATE TABLE entry (id INTEGER PRIMARY KEY, dir_id INTEGER, name TEXT, size INTEGER, created_at INTEGER, modified_at INTEGER, flags INTEGER, file_id INTEGER);
                 
                 INSERT INTO dir VALUES (1, NULL, '', 0, 0, 0, 0, 0);
                 INSERT INTO dir VALUES (2, 1, 'Users', 1, 0, 0, 0, 0);
                 INSERT INTO dir VALUES (3, 2, 'Documents', 2, 0, 0, 0, 0);
                 INSERT INTO dir VALUES (4, 1, '$Recycle.Bin', 1, 0, 0, 0, 0);
                 INSERT INTO dir VALUES (5, 1, 'Windows', 1, 0, 0, 0, 0);
                 
                 -- 2 tệp hợp lệ cùng kích thước 5000 bytes
                 INSERT INTO entry VALUES (1, 3, 'valid_a.docx', 5000, 100, 200, 0, 101);
                 INSERT INTO entry VALUES (2, 3, 'valid_b.docx', 5000, 100, 200, 0, 102);

                 -- Tệp size 0 (bị loại)
                 INSERT INTO entry VALUES (3, 3, 'zero_1.txt', 0, 100, 200, 0, 103);
                 INSERT INTO entry VALUES (4, 3, 'zero_2.txt', 0, 100, 200, 0, 104);

                 -- Tệp cờ 1 (dir), cờ 2 (cloud), cờ 16 (reparse) (bị loại)
                 INSERT INTO entry VALUES (5, 3, 'cloud_a.bin', 5000, 100, 200, 2, 105);
                 INSERT INTO entry VALUES (6, 3, 'cloud_b.bin', 5000, 100, 200, 2, 106);
                 INSERT INTO entry VALUES (7, 3, 'reparse.bin', 5000, 100, 200, 16, 107);

                 -- Tệp nằm trong thư mục cấm $Recycle.Bin và Windows (bị loại)
                 INSERT INTO entry VALUES (8, 4, 'trash_1.dat', 5000, 100, 200, 0, 108);
                 INSERT INTO entry VALUES (9, 4, 'trash_2.dat', 5000, 100, 200, 0, 109);
                 INSERT INTO entry VALUES (10, 5, 'sys_1.dll', 5000, 100, 200, 0, 110);
                 INSERT INTO entry VALUES (11, 5, 'sys_2.dll', 5000, 100, 200, 0, 111);
                ",
            )
            .expect("init mock vol db");

        let opts = DupOptions {
            volume: "C:".to_string(),
            min_size: 1024,
            exclude: vec![],
            keep_folders: vec![],
            include_appdata: false,
            threads: 1,
        };

        let candidates = select_tier0_candidates(&vol_conn, &opts).expect("select tier 0");

        // Chỉ có đúng 1 nhóm kích thước 5000 và nhóm đó chỉ có 2 tệp hợp lệ: valid_a và valid_b
        assert_eq!(candidates.len(), 1);
        let group_5000 = candidates.get(&5000).expect("group 5000");
        assert_eq!(group_5000.len(), 2);
        let names: Vec<&str> = group_5000.iter().map(|f| f.path.as_str()).collect();
        assert!(names.iter().any(|p| p.ends_with("valid_a.docx")));
        assert!(names.iter().any(|p| p.ends_with("valid_b.docx")));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn s05_ac_02_and_04_tier1_samples_and_cache_reuse() {
        let dir = temp_test_dir("ac02_ac04");
        let hash_db_path = dir.join("vol_c.hash.db");
        let hash_conn = open_hash_db(&hash_db_path).expect("open hash db");

        let size = 96 * 1024u64;

        // Tạo 2 file giống hệt nhau
        let identical_content = vec![0x55u8; size as usize];
        let file_1 = dir.join("file_1.dat");
        let file_2 = dir.join("file_2.dat");
        File::create(&file_1)
            .unwrap()
            .write_all(&identical_content)
            .unwrap();
        File::create(&file_2)
            .unwrap()
            .write_all(&identical_content)
            .unwrap();

        // Tạo file đầu giống, giữa khác (offset 40 KiB -> 56 KiB khác)
        let mut diff_mid_content = vec![0x55u8; size as usize];
        diff_mid_content[40960..57344].fill(0x66u8);
        let file_diff_mid = dir.join("file_diff_mid.dat");
        File::create(&file_diff_mid)
            .unwrap()
            .write_all(&diff_mid_content)
            .unwrap();

        // Tạo file đầu giống, cuối khác
        let mut diff_tail_content = vec![0x55u8; size as usize];
        let tail_start = (size - 16384) as usize;
        diff_tail_content[tail_start..size as usize].fill(0x77u8);
        let file_diff_tail = dir.join("file_diff_tail.dat");
        File::create(&file_diff_tail)
            .unwrap()
            .write_all(&diff_tail_content)
            .unwrap();

        let files = vec![
            CandidateFile {
                entry_id: 1,
                path: file_1.to_string_lossy().to_string(),
                size,
                modified_at: 1000,
                created_at: 900,
                flags: 0,
                file_id: Some(101),
            },
            CandidateFile {
                entry_id: 2,
                path: file_2.to_string_lossy().to_string(),
                size,
                modified_at: 1000,
                created_at: 900,
                flags: 0,
                file_id: Some(102),
            },
            CandidateFile {
                entry_id: 3,
                path: file_diff_mid.to_string_lossy().to_string(),
                size,
                modified_at: 1000,
                created_at: 900,
                flags: 0,
                file_id: Some(103),
            },
            CandidateFile {
                entry_id: 4,
                path: file_diff_tail.to_string_lossy().to_string(),
                size,
                modified_at: 1000,
                created_at: 900,
                flags: 0,
                file_id: Some(104),
            },
        ];

        let mut tier0_map = HashMap::new();
        tier0_map.insert(size, files.clone());

        // 1. Chạy lần 1: Chưa có cache
        let mut stats1 = Tier1Stats::default();
        let groups1 = filter_tier1_samples(&hash_conn, tier0_map.clone(), &mut stats1)
            .expect("run tier 1 pass 1");

        // AC-02: file_diff_mid và file_diff_tail phải bị loại bỏ, chỉ có file_1 và file_2 tồn tại trong nhóm trùng
        assert_eq!(groups1.len(), 1);
        let g1 = &groups1[0];
        assert_eq!(g1.candidates.len(), 2);
        assert!(g1.candidates.iter().any(|c| c.entry_id == 1));
        assert!(g1.candidates.iter().any(|c| c.entry_id == 2));
        assert_eq!(stats1.files_evaluated, 4);
        assert_eq!(stats1.cache_hits, 0); // Lần đầu đọc đĩa

        // 2. Chạy lần 2 (AC-04): Cùng dữ liệu -> 100% lấy từ cache, đọc 0 byte
        let mut stats2 = Tier1Stats::default();
        let groups2 = filter_tier1_samples(&hash_conn, tier0_map.clone(), &mut stats2)
            .expect("run tier 1 pass 2");
        assert_eq!(groups2, groups1);
        assert_eq!(stats2.files_evaluated, 4);
        assert_eq!(stats2.cache_hits, 4); // 100% trúng cache

        // 3. Đổi mtime của file_1 -> băm lại tệp đó
        let mut tier0_map_mod = tier0_map.clone();
        tier0_map_mod.get_mut(&size).unwrap()[0].modified_at = 2000;
        let mut stats3 = Tier1Stats::default();
        let groups3 = filter_tier1_samples(&hash_conn, tier0_map_mod, &mut stats3)
            .expect("run tier 1 pass 3");
        assert_eq!(groups3.len(), 1);
        assert_eq!(groups3[0].size, groups1[0].size);
        assert_eq!(groups3[0].partial_hash, groups1[0].partial_hash);
        assert_eq!(stats3.cache_hits, 3); // 3 tệp trúng cache, 1 tệp băm lại do mtime đổi

        let _ = std::fs::remove_dir_all(&dir);
    }
}
