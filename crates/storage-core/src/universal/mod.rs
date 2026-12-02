pub mod content;
pub mod dedupe;
pub mod extract;
pub mod mft;
pub mod migration;
pub mod scanner;
pub mod scheduler;
pub mod schema;
pub mod search;
pub mod types;
pub mod usn;
pub mod vi;
pub mod walk;
pub mod writer;

pub use content::{index_document_content, search_by_content, ContentHit};
pub use dedupe::{
    compute_head_tail_hash, run_dedupe_pipeline, DedupeGroup, DedupeMember, DedupeOptions,
    DedupeStats,
};
pub use extract::{extract_document_text, DEFAULT_MAX_EXTRACT_BYTES};
pub use mft::{select_scanner, MftScanner, ScanMode};
pub use migration::migrate_legacy_hash_cache;
pub use scanner::Scanner;
pub use scheduler::{compute_file_hash_with_policy, detect_disk_kind, policy_for, IoPolicy};
pub use schema::{init_unified_schema, CURRENT_SCHEMA_VERSION};
pub use search::{format_trigram_query, search_by_name, SearchFilter, SearchHit};
pub use types::{
    DiskKind, FileMeta, HashUpdate, KindSource, ScanCommitStats, ScanStats, VolumeInfo,
};
pub use usn::{apply_usn_delta_batch, evaluate_usn_preconditions, UsnSyncDecision};
pub use vi::{canonicalize_vietnamese_nfc, normalize_vi, strip_vietnamese_diacritics};
pub use walk::{filetime_to_unix_ns, WalkScanner};
pub use writer::{DbWriteOp, DbWriterHandle};

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File};
    use std::io::Write;
    use std::path::PathBuf;

    struct TestTempDir {
        path: PathBuf,
    }

    impl TestTempDir {
        fn new(tag: &str) -> Self {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let path = std::env::temp_dir().join(format!("omniclean_univ_test_{}_{}", tag, nanos));
            let _ = fs::create_dir_all(&path);
            Self { path }
        }

        fn path(&self) -> &PathBuf {
            &self.path
        }
    }

    #[allow(clippy::disallowed_methods)]
    fn remove_test_sandbox(path: &std::path::Path) {
        let _ = fs::remove_dir_all(path);
    }

    impl Drop for TestTempDir {
        fn drop(&mut self) {
            remove_test_sandbox(&self.path);
        }
    }

    #[test]
    fn test_stage1_schema_initialization_and_wal_mode() {
        let dir = TestTempDir::new("schema");
        let db_path = dir.path().join("omniclean.db");

        let handle = DbWriterHandle::start(&db_path).expect("start db writer");
        let conn = rusqlite::Connection::open(&db_path).expect("open conn");

        // Verify WAL mode
        let journal_mode: String = conn
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .expect("query journal_mode");
        assert_eq!(journal_mode.to_lowercase(), "wal");

        // Verify volume registration
        let vol = VolumeInfo {
            volume_id: 0,
            serial: "TEST-SERIAL-1234".to_string(),
            mount_hint: Some("C:\\".to_string()),
            disk_kind: DiskKind::Ssd,
            kind_source: KindSource::Detected,
            fs_type: Some("NTFS".to_string()),
        };

        let vol_id = handle.register_volume(vol).expect("register volume");
        assert!(vol_id > 0);

        drop(handle);
    }

    #[test]
    fn test_stage1_walk_scanner_and_cache_reuse() {
        let dir = TestTempDir::new("walk_reuse");
        let root = dir.path().join("scan_root");
        fs::create_dir_all(&root).expect("create dir");

        // Create 3 sample files
        let file1 = root.join("file1.txt");
        let file2 = root.join("file2.txt");
        let file3 = root.join("file3.txt");

        let mut f1 = File::create(&file1).expect("create file1");
        f1.write_all(b"Hello world 1").expect("write f1");
        drop(f1);

        let mut f2 = File::create(&file2).expect("create file2");
        f2.write_all(b"Hello world 2").expect("write f2");
        drop(f2);

        let mut f3 = File::create(&file3).expect("create file3");
        f3.write_all(b"Hello world 3").expect("write f3");
        drop(f3);

        let db_path = dir.path().join("omniclean.db");
        let mut handle = DbWriterHandle::start(&db_path).expect("start db writer");

        let vol = VolumeInfo {
            volume_id: 0,
            serial: "SERIAL-STAGE1-TEST".to_string(),
            mount_hint: Some(root.to_string_lossy().to_string()),
            disk_kind: DiskKind::Ssd,
            kind_source: KindSource::Detected,
            fs_type: Some("NTFS".to_string()),
        };
        let vol_id = handle.register_volume(vol.clone()).expect("register");

        let scanner = WalkScanner::new(&root);
        let (sink_tx, sink_rx) = crossbeam_channel::unbounded();

        // Pass 1: Initial Scan
        let scan1_stats = scanner
            .scan(
                &VolumeInfo {
                    volume_id: vol_id,
                    ..vol.clone()
                },
                sink_tx.clone(),
            )
            .expect("scan 1");
        assert_eq!(scan1_stats.scanned_files, 3);

        let mut batch = Vec::new();
        while let Ok(meta) = sink_rx.try_recv() {
            batch.push(meta);
        }
        assert_eq!(batch.len(), 3);

        let upserted = handle.upsert_batch(1, batch).expect("upsert batch 1");
        assert_eq!(upserted, 3);

        let commit1 = handle.commit_scan(vol_id, 1).expect("commit scan 1");
        assert_eq!(commit1.deleted, 0);

        // Update hashes for files
        let hash_update = vec![
            HashUpdate {
                volume_id: vol_id,
                path: file1.to_string_lossy().to_string(),
                partial_hash: Some([1u8; 32]),
                full_hash: Some([10u8; 32]),
                hash_algo_ver: Some(1),
            },
            HashUpdate {
                volume_id: vol_id,
                path: file2.to_string_lossy().to_string(),
                partial_hash: Some([2u8; 32]),
                full_hash: Some([20u8; 32]),
                hash_algo_ver: Some(1),
            },
        ];
        handle
            .update_hashes_batch(hash_update)
            .expect("update hashes");

        // Pass 2: Second scan with NO file modifications
        let (sink_tx2, sink_rx2) = crossbeam_channel::unbounded();
        let _ = scanner
            .scan(
                &VolumeInfo {
                    volume_id: vol_id,
                    ..vol.clone()
                },
                sink_tx2,
            )
            .expect("scan 2");

        let mut batch2 = Vec::new();
        while let Ok(meta) = sink_rx2.try_recv() {
            batch2.push(meta);
        }
        assert_eq!(batch2.len(), 3);

        let upserted2 = handle.upsert_batch(2, batch2).expect("upsert batch 2");
        assert_eq!(upserted2, 3);

        // Verify hashes are STILL PRESERVED after pass 2
        let conn = rusqlite::Connection::open(&db_path).expect("open conn");
        let hash_f1: Option<Vec<u8>> = conn
            .query_row(
                "SELECT full_hash FROM files WHERE volume_id = ?1 AND path = ?2",
                rusqlite::params![vol_id, file1.to_string_lossy().to_string()],
                |r| r.get(0),
            )
            .expect("query hash");
        assert_eq!(hash_f1, Some(vec![10u8; 32]));

        // Modify 1 file: file1
        {
            let mut f1_mod = File::options().append(true).open(&file1).expect("open f1");
            f1_mod.write_all(b" modified").expect("write f1");
        }

        // Pass 3: Scan after modification
        let (sink_tx3, sink_rx3) = crossbeam_channel::unbounded();
        let _ = scanner
            .scan(
                &VolumeInfo {
                    volume_id: vol_id,
                    ..vol.clone()
                },
                sink_tx3,
            )
            .expect("scan 3");

        let mut batch3 = Vec::new();
        while let Ok(meta) = sink_rx3.try_recv() {
            batch3.push(meta);
        }

        handle.upsert_batch(3, batch3).expect("upsert batch 3");

        // Modified file1 hash MUST be invalidated (NULL)
        let hash_f1_after: Option<Vec<u8>> = conn
            .query_row(
                "SELECT full_hash FROM files WHERE volume_id = ?1 AND path = ?2",
                rusqlite::params![vol_id, file1.to_string_lossy().to_string()],
                |r| r.get(0),
            )
            .expect("query hash after");
        assert_eq!(hash_f1_after, None);

        // Unmodified file2 hash MUST remain intact!
        let hash_f2_after: Option<Vec<u8>> = conn
            .query_row(
                "SELECT full_hash FROM files WHERE volume_id = ?1 AND path = ?2",
                rusqlite::params![vol_id, file2.to_string_lossy().to_string()],
                |r| r.get(0),
            )
            .expect("query hash f2");
        assert_eq!(hash_f2_after, Some(vec![20u8; 32]));

        handle.stop();
    }

    #[test]
    fn test_stage1_rename_preserves_hash() {
        let dir = TestTempDir::new("rename");
        let root = dir.path().join("rename_root");
        fs::create_dir_all(&root).expect("create dir");

        let file_orig = root.join("original.txt");
        let mut f = File::create(&file_orig).expect("create");
        f.write_all(b"Consistent file content").expect("write");
        drop(f);

        let db_path = dir.path().join("omniclean.db");
        let mut handle = DbWriterHandle::start(&db_path).expect("start db writer");

        let vol = VolumeInfo {
            volume_id: 0,
            serial: "SERIAL-RENAME-TEST".to_string(),
            mount_hint: Some(root.to_string_lossy().to_string()),
            disk_kind: DiskKind::Ssd,
            kind_source: KindSource::Detected,
            fs_type: Some("NTFS".to_string()),
        };
        let vol_id = handle.register_volume(vol.clone()).expect("register");

        let scanner = WalkScanner::new(&root);
        let (sink_tx, sink_rx) = crossbeam_channel::unbounded();
        scanner
            .scan(
                &VolumeInfo {
                    volume_id: vol_id,
                    ..vol.clone()
                },
                sink_tx,
            )
            .expect("scan");

        let mut batch = Vec::new();
        while let Ok(meta) = sink_rx.try_recv() {
            batch.push(meta);
        }
        handle.upsert_batch(1, batch).expect("upsert");

        // Hash the file
        handle
            .update_hashes_batch(vec![HashUpdate {
                volume_id: vol_id,
                path: file_orig.to_string_lossy().to_string(),
                partial_hash: Some([5u8; 32]),
                full_hash: Some([99u8; 32]),
                hash_algo_ver: Some(1),
            }])
            .expect("update hash");

        // Rename the file on disk
        let file_renamed = root.join("renamed.txt");
        fs::rename(&file_orig, &file_renamed).expect("rename");

        // Re-scan
        let (sink_tx2, sink_rx2) = crossbeam_channel::unbounded();
        scanner
            .scan(
                &VolumeInfo {
                    volume_id: vol_id,
                    ..vol
                },
                sink_tx2,
            )
            .expect("scan 2");

        let mut batch2 = Vec::new();
        while let Ok(meta) = sink_rx2.try_recv() {
            batch2.push(meta);
        }

        handle.upsert_batch(2, batch2).expect("upsert 2");
        handle.commit_scan(vol_id, 2).expect("commit 2");

        let conn = rusqlite::Connection::open(&db_path).expect("open");

        // Check if renamed file preserved hash!
        let hash_renamed: Option<Vec<u8>> = conn
            .query_row(
                "SELECT full_hash FROM files WHERE volume_id = ?1 AND path = ?2",
                rusqlite::params![vol_id, file_renamed.to_string_lossy().to_string()],
                |r| r.get(0),
            )
            .ok()
            .flatten();

        // If file_id is supported on this filesystem (e.g. NTFS on Windows or Unix),
        // file_id matches and full_hash is retained!
        #[cfg(any(windows, unix))]
        {
            assert_eq!(
                hash_renamed,
                Some(vec![99u8; 32]),
                "Renaming file MUST preserve hash according to Section 4.1"
            );
        }

        handle.stop();
    }

    #[test]
    fn test_stage1_legacy_migration() {
        let dir = TestTempDir::new("legacy_mig");
        let legacy_db_path = dir.path().join("vol_1.hash.db");

        // Create legacy hash_cache table
        let legacy_conn = rusqlite::Connection::open(&legacy_db_path).expect("open legacy");
        legacy_conn
            .execute_batch(
                "CREATE TABLE hash_cache (
                    path_key BLOB PRIMARY KEY,
                    size INTEGER NOT NULL,
                    mtime INTEGER NOT NULL,
                    partial INTEGER,
                    full BLOB,
                    hash_ver INTEGER NOT NULL,
                    seen_at INTEGER NOT NULL
                );",
            )
            .expect("create legacy schema");

        let key = crate::dedupe::cache::compute_path_key("C:\\data\\doc.pdf");
        legacy_conn
            .execute(
                "INSERT INTO hash_cache VALUES (?1, 1024, 1234567, 1, X'aabbccdd', 1, 100);",
                rusqlite::params![key.to_vec()],
            )
            .expect("insert legacy data");
        drop(legacy_conn);

        let unified_db_path = dir.path().join("omniclean.db");
        let mut unified_conn = rusqlite::Connection::open(&unified_db_path).expect("open unified");
        init_unified_schema(&unified_conn).expect("init schema");

        // Insert volume and file record matching the legacy path
        unified_conn
            .execute(
                "INSERT INTO volumes (volume_id, serial, disk_kind, kind_source) VALUES (1, 'VOL1', 'ssd', 'detected');",
                [],
            )
            .expect("insert vol");
        unified_conn
            .execute(
                "INSERT INTO files (volume_id, path, name, size, mtime_ns, last_seen_scan) VALUES (1, 'C:\\data\\doc.pdf', 'doc.pdf', 1024, 1234567, 1);",
                [],
            )
            .expect("insert file");

        let migrated = migrate_legacy_hash_cache(dir.path(), &mut unified_conn).expect("migration");
        assert_eq!(migrated, 1);

        let full_hash: Option<Vec<u8>> = unified_conn
            .query_row(
                "SELECT full_hash FROM files WHERE path = 'C:\\data\\doc.pdf'",
                [],
                |r| r.get(0),
            )
            .expect("query full_hash");
        assert_eq!(full_hash, Some(vec![0xaa, 0xbb, 0xcc, 0xdd]));
    }

    #[test]
    fn test_stage2_scan_mode_selection_and_fallback() {
        let dir = TestTempDir::new("scan_mode");
        let mount_path = dir.path().to_string_lossy().to_string();

        // 1. Explicit Walk mode -> Must succeed with WalkScanner
        let scanner_walk = select_scanner(ScanMode::Walk, &mount_path, true);
        assert!(scanner_walk.is_ok());

        // 2. Explicit Mft mode on non-NTFS volume -> Must return clear error, not silently switch
        let scanner_mft_non_ntfs = select_scanner(ScanMode::Mft, &mount_path, false);
        assert!(
            scanner_mft_non_ntfs.is_err(),
            "Explicit Mft on non-NTFS must error"
        );

        // 3. Auto mode on directory/non-admin -> Must automatically fall back to Walk
        let scanner_auto = select_scanner(ScanMode::Auto, &mount_path, false);
        assert!(scanner_auto.is_ok(), "Auto mode must fall back gracefully");
    }

    #[test]
    fn test_stage2_filetime_exact_conversion() {
        // Unix epoch: 1970-01-01 00:00:00 UTC = 116_444_736_000_000_000 in 100-ns intervals
        let ft_epoch: u64 = 116_444_736_000_000_000;
        assert_eq!(filetime_to_unix_ns(ft_epoch), 0);

        // 1 second after Unix epoch: 10,000,000 in 100-ns = 1,000,000,000 ns
        let ft_1sec: u64 = 116_444_736_000_000_000 + 10_000_000;
        assert_eq!(filetime_to_unix_ns(ft_1sec), 1_000_000_000);
    }

    #[test]
    fn test_stage3_usn_preconditions_and_full_scan_fallback() {
        let dir = TestTempDir::new("usn_precond");
        let db_path = dir.path().join("omniclean.db");
        let conn = rusqlite::Connection::open(&db_path).expect("open");
        init_unified_schema(&conn).expect("init schema");

        conn.execute(
            "INSERT INTO volumes (volume_id, serial, disk_kind, kind_source) VALUES (1, 'V1', 'ssd', 'detected');",
            [],
        ).expect("insert vol");

        let tx = conn.unchecked_transaction().expect("tx");

        // 1. No record in usn_state -> NeedFullScan
        let dec1 = evaluate_usn_preconditions(&tx, 1, 1000, 100).expect("eval 1");
        assert!(matches!(dec1, UsnSyncDecision::NeedFullScan { .. }));

        // Insert usn_state
        tx.execute(
            "INSERT INTO usn_state (volume_id, journal_id, next_usn, last_full_scan_at) VALUES (1, 1000, 500, 12345);",
            [],
        ).expect("insert usn_state");

        // 2. Journal ID mismatch -> NeedFullScan
        let dec2 = evaluate_usn_preconditions(&tx, 1, 2000, 100).expect("eval 2");
        assert!(matches!(dec2, UsnSyncDecision::NeedFullScan { .. }));

        // 3. next_usn < lowest_valid_usn -> NeedFullScan (journal truncated)
        let dec3 = evaluate_usn_preconditions(&tx, 1, 1000, 600).expect("eval 3");
        assert!(matches!(dec3, UsnSyncDecision::NeedFullScan { .. }));

        // 4. Valid state -> ApplyDelta
        let dec4 = evaluate_usn_preconditions(&tx, 1, 1000, 400).expect("eval 4");
        assert_eq!(
            dec4,
            UsnSyncDecision::ApplyDelta {
                current_next_usn: 500
            }
        );
    }

    #[test]
    fn test_stage3_usn_directory_rename_and_child_paths() {
        let dir = TestTempDir::new("usn_dir_rename");
        let db_path = dir.path().join("omniclean.db");
        let mut conn = rusqlite::Connection::open(&db_path).expect("open");
        init_unified_schema(&conn).expect("init schema");

        conn.execute(
            "INSERT INTO volumes (volume_id, serial, disk_kind, kind_source) VALUES (1, 'V1', 'ssd', 'detected');",
            [],
        ).expect("insert vol");
        conn.execute(
            "INSERT INTO usn_state (volume_id, journal_id, next_usn, last_full_scan_at) VALUES (1, 500, 100, 1000);",
            [],
        ).expect("insert usn_state");

        // Insert child files in C:\Projects\App\
        conn.execute(
            "INSERT INTO files (volume_id, file_id, path, name, size, mtime_ns, full_hash, last_seen_scan)
             VALUES (1, X'0100000000000000', 'C:\\Projects\\App\\src\\main.rs', 'main.rs', 500, 100, X'1122', 1);",
            [],
        ).expect("insert f1");
        conn.execute(
            "INSERT INTO files (volume_id, file_id, path, name, size, mtime_ns, full_hash, last_seen_scan)
             VALUES (1, X'0200000000000000', 'C:\\Projects\\App\\README.md', 'README.md', 200, 100, X'3344', 1);",
            [],
        ).expect("insert f2");

        // Directory rename: C:\Projects\App -> C:\Projects\Omniclean
        let tx = conn.transaction().expect("tx");
        let dir_renames = vec![(
            "C:\\Projects\\App".to_string(),
            "C:\\Projects\\Omniclean".to_string(),
        )];

        let affected =
            apply_usn_delta_batch(&tx, 1, 500, 200, &[], &dir_renames).expect("apply usn");
        assert_eq!(affected, 2);
        tx.commit().expect("commit");

        // Verify all child paths updated correctly
        let p1: String = conn
            .query_row(
                "SELECT path FROM files WHERE file_id = X'0100000000000000'",
                [],
                |r| r.get(0),
            )
            .expect("query p1");
        assert_eq!(p1, "C:\\Projects\\Omniclean\\src\\main.rs");

        let p2: String = conn
            .query_row(
                "SELECT path FROM files WHERE file_id = X'0200000000000000'",
                [],
                |r| r.get(0),
            )
            .expect("query p2");
        assert_eq!(p2, "C:\\Projects\\Omniclean\\README.md");

        // Verify usn_state next_usn advanced to 200
        let next_usn: i64 = conn
            .query_row(
                "SELECT next_usn FROM usn_state WHERE volume_id = 1",
                [],
                |r| r.get(0),
            )
            .expect("query next_usn");
        assert_eq!(next_usn, 200);
    }

    #[test]
    fn test_stage3_usn_idempotence() {
        let dir = TestTempDir::new("usn_idempotent");
        let db_path = dir.path().join("omniclean.db");
        let mut conn = rusqlite::Connection::open(&db_path).expect("open");
        init_unified_schema(&conn).expect("init schema");

        conn.execute(
            "INSERT INTO volumes (volume_id, serial, disk_kind, kind_source) VALUES (1, 'V1', 'ssd', 'detected');",
            [],
        ).expect("insert vol");
        conn.execute(
            "INSERT INTO usn_state (volume_id, journal_id, next_usn, last_full_scan_at) VALUES (1, 500, 100, 1000);",
            [],
        ).expect("insert usn_state");

        let events = vec![crate::protocol::DeltaEventItem(
            1,   // create
            999, // file_id
            5,   // parent_id
            "report.docx".to_string(),
            false, // not dir
            2048,  // size
            100,   // created
            100,   // modified
            0,     // attrs
            1,     // nlink
        )];

        // Apply delta first time
        {
            let tx = conn.transaction().expect("tx1");
            apply_usn_delta_batch(&tx, 1, 500, 150, &events, &[]).expect("apply 1");
            tx.commit().expect("commit 1");
        }

        let count1: i64 = conn
            .query_row("SELECT COUNT(*) FROM files WHERE volume_id = 1", [], |r| {
                r.get(0)
            })
            .expect("count 1");
        assert_eq!(count1, 1);

        // Apply EXACT SAME delta second time (simulating recovery replay after interruption)
        {
            let tx = conn.transaction().expect("tx2");
            apply_usn_delta_batch(&tx, 1, 500, 150, &events, &[]).expect("apply 2");
            tx.commit().expect("commit 2");
        }

        let count2: i64 = conn
            .query_row("SELECT COUNT(*) FROM files WHERE volume_id = 1", [], |r| {
                r.get(0)
            })
            .expect("count 2");
        assert_eq!(count2, 1, "Idempotent: no duplicate rows created");
    }

    #[test]
    fn test_stage4_io_policy_scheduler() {
        // 1. HDD: must strictly use 1 reader and sort by path
        let hdd_pol = policy_for(DiskKind::Hdd, 12, None, None);
        assert_eq!(hdd_pol.readers, 1);
        assert!(hdd_pol.sort_by_path);
        assert!(!hdd_pol.allow_rayon_hash);

        // 2. Unknown disk kind: must safely treat as HDD (1 reader)
        let unk_pol = policy_for(DiskKind::Unknown, 16, None, None);
        assert_eq!(unk_pol.readers, 1);
        assert!(unk_pol.sort_by_path);

        // 3. SSD on 12-core CPU: min(12, 8) = 8 readers, allows rayon
        let ssd_pol = policy_for(DiskKind::Ssd, 12, None, None);
        assert_eq!(ssd_pol.readers, 8);
        assert!(!ssd_pol.sort_by_path);
        assert!(ssd_pol.allow_rayon_hash);

        // 4. Manual overrides: --threads 4
        let override_threads_pol = policy_for(DiskKind::Ssd, 12, None, Some(4));
        assert_eq!(override_threads_pol.readers, 4);

        // 5. Manual override: --io-mode hdd on SSD
        let override_hdd_pol = policy_for(DiskKind::Ssd, 12, Some(DiskKind::Hdd), None);
        assert_eq!(override_hdd_pol.readers, 1);
        assert_eq!(override_hdd_pol.disk_kind, DiskKind::Hdd);
    }

    #[test]
    fn test_stage4_blake3_hash_consistency_across_policies() {
        let dir = TestTempDir::new("hash_consistency");
        let sample_file = dir.path().join("consistent.bin");

        // Write a test payload (64 KiB pattern)
        let pattern: Vec<u8> = (0..65536).map(|i| (i % 251) as u8).collect();
        fs::write(&sample_file, &pattern).expect("write file");

        let hdd_pol = policy_for(DiskKind::Hdd, 1, None, None);
        let ssd_pol = policy_for(DiskKind::Ssd, 8, None, None);

        let hash_hdd = compute_file_hash_with_policy(&sample_file, pattern.len() as u64, &hdd_pol)
            .expect("hash hdd");
        let hash_ssd = compute_file_hash_with_policy(&sample_file, pattern.len() as u64, &ssd_pol)
            .expect("hash ssd");

        // Reference standard BLAKE3 hash
        let expected = blake3::hash(&pattern);

        assert_eq!(hash_hdd, *expected.as_bytes());
        assert_eq!(hash_ssd, *expected.as_bytes());
        assert_eq!(
            hash_hdd, hash_ssd,
            "BLAKE3 hash must be identical across HDD and SSD policies"
        );
    }

    #[test]
    fn test_stage5_dedupe_hardlinks_not_flagged() {
        let dir = TestTempDir::new("dedupe_hardlink");
        let db_path = dir.path().join("omniclean.db");
        let mut handle = DbWriterHandle::start(&db_path).expect("start db");

        let vol = VolumeInfo {
            volume_id: 0,
            serial: "VOL_HARDLINK".to_string(),
            mount_hint: Some("C:\\".to_string()),
            disk_kind: DiskKind::Ssd,
            kind_source: KindSource::Detected,
            fs_type: Some("NTFS".to_string()),
        };
        let vol_id = handle.register_volume(vol).expect("register");

        // Two records with same (volume_id, file_id) = hardlinks!
        let files = vec![
            FileMeta {
                volume_id: vol_id,
                file_id: Some(5555),
                path: "C:\\link1.bin".to_string(),
                name: "link1.bin".to_string(),
                ext: Some("bin".to_string()),
                size: 8192,
                mtime_ns: 100,
                nlink: 2,
                is_cloud_stub: false,
                phys_hint: None,
            },
            FileMeta {
                volume_id: vol_id,
                file_id: Some(5555),
                path: "C:\\link2.bin".to_string(),
                name: "link2.bin".to_string(),
                ext: Some("bin".to_string()),
                size: 8192,
                mtime_ns: 100,
                nlink: 2,
                is_cloud_stub: false,
                phys_hint: None,
            },
        ];
        handle.upsert_batch(1, files).expect("upsert");

        let conn = rusqlite::Connection::open(&db_path).expect("open");
        let policy = policy_for(DiskKind::Ssd, 4, None, None);
        let opts = DedupeOptions {
            min_size: 4096,
            chunk_size: 1024,
            dry_run: true,
            prefer_volume_id: None,
        };

        let (groups, stats) =
            run_dedupe_pipeline(&conn, &handle, &opts, &policy).expect("pipeline");

        assert_eq!(
            stats.tier0_hardlink_filtered, 1,
            "Hardlinks must be filtered at Tier 0"
        );
        assert_eq!(
            groups.len(),
            0,
            "No duplicate groups should be formed from hardlinks"
        );

        handle.stop();
    }

    #[test]
    fn test_stage5_dedupe_same_head_tail_different_body() {
        let dir = TestTempDir::new("dedupe_collision");
        let file_a = dir.path().join("a.bin");
        let file_b = dir.path().join("b.bin");

        // Create 2 files with identical 16 KB head and tail, but different middle bytes
        let mut data_a = vec![0u8; 65536];
        let mut data_b = vec![0u8; 65536];

        // Identical head (first 16384)
        for i in 0..16384 {
            data_a[i] = (i % 255) as u8;
            data_b[i] = (i % 255) as u8;
        }

        // Identical tail (last 16384)
        for i in (65536 - 16384)..65536 {
            data_a[i] = (i % 127) as u8;
            data_b[i] = (i % 127) as u8;
        }

        // DIFFERENT MIDDLE
        for i in 16384..(65536 - 16384) {
            data_a[i] = 0xAA;
            data_b[i] = 0xBB;
        }

        fs::write(&file_a, &data_a).expect("write a");
        fs::write(&file_b, &data_b).expect("write b");

        // Verify head+tail sample produces IDENTICAL sample hash
        let sample_a = compute_head_tail_hash(&file_a, 65536, 16384).expect("sample a");
        let sample_b = compute_head_tail_hash(&file_b, 65536, 16384).expect("sample b");
        assert_eq!(sample_a, sample_b, "Head+tail samples are identical");

        let db_path = dir.path().join("omniclean.db");
        let mut handle = DbWriterHandle::start(&db_path).expect("start db");

        let vol = VolumeInfo {
            volume_id: 0,
            serial: "VOL_COLLISION".to_string(),
            mount_hint: Some(dir.path().to_string_lossy().to_string()),
            disk_kind: DiskKind::Ssd,
            kind_source: KindSource::Detected,
            fs_type: Some("NTFS".to_string()),
        };
        let vol_id = handle.register_volume(vol).expect("register");

        let files = vec![
            FileMeta {
                volume_id: vol_id,
                file_id: Some(101),
                path: file_a.to_string_lossy().to_string(),
                name: "a.bin".to_string(),
                ext: Some("bin".to_string()),
                size: 65536,
                mtime_ns: 100,
                nlink: 1,
                is_cloud_stub: false,
                phys_hint: None,
            },
            FileMeta {
                volume_id: vol_id,
                file_id: Some(102),
                path: file_b.to_string_lossy().to_string(),
                name: "b.bin".to_string(),
                ext: Some("bin".to_string()),
                size: 65536,
                mtime_ns: 100,
                nlink: 1,
                is_cloud_stub: false,
                phys_hint: None,
            },
        ];
        handle.upsert_batch(1, files).expect("upsert");

        let conn = rusqlite::Connection::open(&db_path).expect("open");
        let policy = policy_for(DiskKind::Ssd, 4, None, None);
        let opts = DedupeOptions {
            min_size: 4096,
            chunk_size: 16384,
            dry_run: true,
            prefer_volume_id: None,
        };

        let (groups, stats) =
            run_dedupe_pipeline(&conn, &handle, &opts, &policy).expect("pipeline");

        assert_eq!(stats.tier1_sampled_count, 2);
        assert_eq!(stats.tier2_full_hashed_count, 2);
        assert_eq!(
            groups.len(),
            0,
            "Files with different middle MUST be separated at Tier 2 and NOT grouped as duplicates"
        );

        handle.stop();
    }

    #[test]
    fn test_stage6_trigram_instant_name_search() {
        let dir = TestTempDir::new("fts_search");
        let db_path = dir.path().join("omniclean.db");
        let mut handle = DbWriterHandle::start(&db_path).expect("start db");

        let vol = VolumeInfo {
            volume_id: 0,
            serial: "VOL_SEARCH".to_string(),
            mount_hint: Some("D:\\".to_string()),
            disk_kind: DiskKind::Ssd,
            kind_source: KindSource::Detected,
            fs_type: Some("NTFS".to_string()),
        };
        let vol_id = handle.register_volume(vol).expect("register");

        let files = vec![
            FileMeta {
                volume_id: vol_id,
                file_id: Some(1),
                path: "D:\\Reports\\annual_financial_report_2026.xlsx".to_string(),
                name: "annual_financial_report_2026.xlsx".to_string(),
                ext: Some("xlsx".to_string()),
                size: 204800,
                mtime_ns: 100,
                nlink: 1,
                is_cloud_stub: false,
                phys_hint: None,
            },
            FileMeta {
                volume_id: vol_id,
                file_id: Some(2),
                path: "D:\\Contracts\\labor_contract_template.docx".to_string(),
                name: "labor_contract_template.docx".to_string(),
                ext: Some("docx".to_string()),
                size: 102400,
                mtime_ns: 100,
                nlink: 1,
                is_cloud_stub: false,
                phys_hint: None,
            },
            FileMeta {
                volume_id: vol_id,
                file_id: Some(3),
                path: "D:\\Logs\\system_diagnostic_trace.log".to_string(),
                name: "system_diagnostic_trace.log".to_string(),
                ext: Some("log".to_string()),
                size: 51200,
                mtime_ns: 100,
                nlink: 1,
                is_cloud_stub: false,
                phys_hint: None,
            },
        ];
        handle.upsert_batch(1, files).expect("upsert");

        let conn = rusqlite::Connection::open(&db_path).expect("open");

        // Search substring "finan" (matches annual_financial_report_2026.xlsx)
        let t0 = std::time::Instant::now();
        let hits_finan =
            search_by_name(&conn, "finan", &SearchFilter::with_limit(10)).expect("search finan");
        let dur = t0.elapsed();
        assert!(
            dur.as_millis() < 500,
            "Trigram search must respond quickly (< 500 ms in debug mode)"
        );
        assert_eq!(hits_finan.len(), 1);
        assert_eq!(hits_finan[0].name, "annual_financial_report_2026.xlsx");

        // Search "contract" with docx extension filter
        let filter_docx = SearchFilter {
            extensions: Some(vec!["docx".to_string()]),
            limit: 10,
            ..Default::default()
        };
        let hits_contract =
            search_by_name(&conn, "contract", &filter_docx).expect("search contract");
        assert_eq!(hits_contract.len(), 1);
        assert_eq!(hits_contract[0].name, "labor_contract_template.docx");

        // Search with non-matching extension filter
        let filter_pdf = SearchFilter {
            extensions: Some(vec!["pdf".to_string()]),
            limit: 10,
            ..Default::default()
        };
        let hits_pdf = search_by_name(&conn, "contract", &filter_pdf).expect("search pdf");
        assert_eq!(hits_pdf.len(), 0);

        handle.stop();
    }

    #[test]
    fn test_stage7_vietnamese_normalization_and_content_search() {
        // 1. NFC Canonicalization: decomposed 'e' + combining circumflex + dot below == 'ệ'
        let decomposed_e = "\u{0065}\u{0302}\u{0323}";
        let precomposed_e = "\u{1EC7}";
        assert_eq!(
            canonicalize_vietnamese_nfc(decomposed_e),
            precomposed_e,
            "Decomposed and precomposed forms must normalize to identical NFC"
        );

        // 2. Case and diacritic stripping: 'Đường' -> 'duong', 'ĐẠI HỌC' -> 'dai hoc'
        let (nfc1, ascii1) = normalize_vi("Đường");
        assert_eq!(nfc1, "đường");
        assert_eq!(ascii1, "duong");

        let (nfc2, ascii2) = normalize_vi("ĐẠI HỌC");
        assert_eq!(nfc2, "đại học");
        assert_eq!(ascii2, "dai hoc");

        // 3. FTS5 Content Search: Query "hop dong" must match "Hợp đồng kinh tế"
        let dir = TestTempDir::new("fts_content");
        let db_path = dir.path().join("omniclean.db");
        let mut handle = DbWriterHandle::start(&db_path).expect("start db");

        let vol = VolumeInfo {
            volume_id: 0,
            serial: "VOL_CONTENT".to_string(),
            mount_hint: Some("C:\\".to_string()),
            disk_kind: DiskKind::Ssd,
            kind_source: KindSource::Detected,
            fs_type: Some("NTFS".to_string()),
        };
        let vol_id = handle.register_volume(vol).expect("register");

        let test_hash = [0x5Au8; 32];
        let files = vec![FileMeta {
            volume_id: vol_id,
            file_id: Some(991),
            path: "C:\\Docs\\hopdong_2026.docx".to_string(),
            name: "hopdong_2026.docx".to_string(),
            ext: Some("docx".to_string()),
            size: 1024,
            mtime_ns: 100,
            nlink: 1,
            is_cloud_stub: false,
            phys_hint: None,
        }];
        handle.upsert_batch(1, files).expect("upsert");
        handle
            .update_hashes_batch(vec![HashUpdate {
                volume_id: vol_id,
                path: "C:\\Docs\\hopdong_2026.docx".to_string(),
                partial_hash: None,
                full_hash: Some(test_hash),
                hash_algo_ver: Some(1),
            }])
            .expect("update hash");

        let conn = rusqlite::Connection::open(&db_path).expect("open");

        // Index document content with diacritics
        let raw_content = "Cộng hòa Xã hội Chủ nghĩa Việt Nam. Hợp đồng kinh tế bảo mật thông tin.";
        index_document_content(&conn, &test_hash, raw_content).expect("index content");

        // Search without diacritics: "hop dong"
        let hits = search_by_content(&conn, "hop dong", 10).expect("search content");
        assert_eq!(hits.len(), 1, "Query 'hop dong' must match 'Hợp đồng'");
        assert_eq!(hits[0].matching_paths.len(), 1);
        assert_eq!(hits[0].matching_paths[0], "C:\\Docs\\hopdong_2026.docx");

        handle.stop();
    }

    #[test]
    fn test_stage7_extract_text_and_resilience() {
        let dir = TestTempDir::new("extract_test");
        let txt_file = dir.path().join("sample.txt");
        fs::write(&txt_file, "Nội dung kiểm tra trích xuất tài liệu Omniclean").expect("write");

        let extracted = extract_document_text(&txt_file, 1024 * 1024).expect("extract text");
        assert!(extracted.contains("trích xuất"));

        // Corrupted file test: invalid format does not panic
        let corrupt_docx = dir.path().join("corrupt.docx");
        fs::write(&corrupt_docx, b"NOT A VALID ZIP ARCHIVE").expect("write corrupt");
        let res = extract_document_text(&corrupt_docx, 1024 * 1024);
        assert!(
            res.is_err(),
            "Corrupt archive returns error gracefully without panicking"
        );
    }
}
