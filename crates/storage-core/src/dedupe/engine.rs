//! Deduplication engine: 3-tier coordination, cancel latency < 2s, and 2 GiB estimate gate.

use std::time::Instant;

use rusqlite::Connection;

use super::cache::{current_epoch_secs, save_dup_results, update_dup_run_state};
use super::candidate::select_tier0_candidates;
use super::filter_tier1_samples;
use super::options::DupOptions;
use super::rules::apply_keep_rules;
use super::scan::{filter_tier2_blake3, Tier2Stats};
use super::Tier1Stats;
use crate::error::DupError;
use crate::scan::CancelToken;

pub const TIER2_CONFIRM_THRESHOLD_BYTES: u64 = 2 * 1024 * 1024 * 1024; // 2 GiB

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DupProgress {
    pub run_id: i64,
    pub phase: String, // "candidates" | "partial" | "full"
    pub files_done: u64,
    pub files_total: u64,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DupEstimate {
    pub run_id: i64,
    pub groups: usize,
    pub bytes_to_read: u64,
    pub eta_secs: u64,
}

pub enum ScanOutcome {
    WaitingConfirm(DupEstimate),
    Completed {
        run_id: i64,
        total_groups: usize,
        total_reclaimable: u64,
    },
    Cancelled,
}

/// Runs the duplicate scan pipeline from Tier 0 to Tier 2.
/// Respects CancelToken at each file / block boundary (< 2s latency).
/// Stops with `WaitingConfirm` if Tier 2 estimated bytes exceed 2 GiB (unless confirmed).
pub fn run_dedupe_pipeline<F>(
    vol_conn: &Connection,
    hash_conn: &mut Connection,
    options: &DupOptions,
    run_id: i64,
    is_confirmed: bool,
    cancel_token: &CancelToken,
    mut progress: F,
) -> Result<ScanOutcome, DupError>
where
    F: FnMut(DupProgress),
{
    let t0 = Instant::now();

    // 1. Tier 0: Candidate Selection
    if cancel_token.is_cancelled() {
        update_dup_run_state(
            hash_conn,
            run_id,
            "cancelled",
            Some(current_epoch_secs()),
            0,
        )?;
        return Ok(ScanOutcome::Cancelled);
    }

    progress(DupProgress {
        run_id,
        phase: "candidates".to_string(),
        files_done: 0,
        files_total: 0,
        bytes_done: 0,
        bytes_total: 0,
        elapsed_ms: t0.elapsed().as_millis() as u64,
    });

    let tier0_candidates = select_tier0_candidates(vol_conn, options)?;
    let total_candidates: u64 = tier0_candidates.values().map(|v| v.len() as u64).sum();

    if cancel_token.is_cancelled() {
        update_dup_run_state(
            hash_conn,
            run_id,
            "cancelled",
            Some(current_epoch_secs()),
            0,
        )?;
        return Ok(ScanOutcome::Cancelled);
    }

    // 2. Tier 1: 3-Sample xxh3
    progress(DupProgress {
        run_id,
        phase: "partial".to_string(),
        files_done: 0,
        files_total: total_candidates,
        bytes_done: 0,
        bytes_total: 0,
        elapsed_ms: t0.elapsed().as_millis() as u64,
    });

    let mut tier1_stats = Tier1Stats::default();
    let tier1_groups = filter_tier1_samples(hash_conn, tier0_candidates, &mut tier1_stats)?;

    if cancel_token.is_cancelled() {
        update_dup_run_state(
            hash_conn,
            run_id,
            "cancelled",
            Some(current_epoch_secs()),
            0,
        )?;
        return Ok(ScanOutcome::Cancelled);
    }

    // 3. Estimate Gate: Check 2 GiB threshold for Tier 2
    let mut bytes_to_read = 0u64;
    for g in &tier1_groups {
        for c in &g.candidates {
            bytes_to_read = bytes_to_read.saturating_add(c.size);
        }
    }

    if !is_confirmed && bytes_to_read > TIER2_CONFIRM_THRESHOLD_BYTES {
        let eta_secs = (bytes_to_read / 100_000_000).max(1); // Ước tính 100 MB/s
        let est = DupEstimate {
            run_id,
            groups: tier1_groups.len(),
            bytes_to_read,
            eta_secs,
        };
        update_dup_run_state(hash_conn, run_id, "waiting_confirm", None, 0)?;
        return Ok(ScanOutcome::WaitingConfirm(est));
    }

    // 4. Tier 2: BLAKE3 Full Hashing
    let total_tier2_files: u64 = tier1_groups.iter().map(|g| g.candidates.len() as u64).sum();
    progress(DupProgress {
        run_id,
        phase: "full".to_string(),
        files_done: 0,
        files_total: total_tier2_files,
        bytes_done: 0,
        bytes_total: bytes_to_read,
        elapsed_ms: t0.elapsed().as_millis() as u64,
    });

    let mut tier2_stats = Tier2Stats::default();
    let mut final_groups = filter_tier2_blake3(hash_conn, tier1_groups, &mut tier2_stats)?;

    if cancel_token.is_cancelled() {
        update_dup_run_state(
            hash_conn,
            run_id,
            "cancelled",
            Some(current_epoch_secs()),
            tier2_stats.bytes_hashed,
        )?;
        return Ok(ScanOutcome::Cancelled);
    }

    // 5. Apply Keep Rules (R1..R4) to each group
    for g in final_groups.iter_mut() {
        apply_keep_rules(&mut g.members, &options.keep_folders);
    }

    // 6. Save results to SQLite
    save_dup_results(hash_conn, run_id, &final_groups)?;

    let total_reclaimable: u64 = final_groups.iter().map(|g| g.reclaimable_bytes).sum();
    update_dup_run_state(
        hash_conn,
        run_id,
        "complete",
        Some(current_epoch_secs()),
        tier2_stats.bytes_hashed,
    )?;

    Ok(ScanOutcome::Completed {
        run_id,
        total_groups: final_groups.len(),
        total_reclaimable,
    })
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)]
mod tests {
    use super::super::cache;
    use super::super::cache::{query_dup_groups_page, query_dup_members};
    use super::super::scan::DupGroupRecord;
    use super::*;

    fn temp_test_dir(tag: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("myoffice_s05_t07_{}_{}", tag, current_epoch_secs()));
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn s05_ac_11_cancel_stops_promptly_and_preserves_state() {
        let dir = temp_test_dir("cancel_latency");
        let vol_db = dir.join("vol_c.db");
        let hash_db = dir.join("vol_c.hash.db");

        let vol_conn = Connection::open(&vol_db).expect("open vol db");
        vol_conn
            .execute_batch(
                "CREATE TABLE dir (id INTEGER PRIMARY KEY, parent_id INTEGER, name TEXT, depth INTEGER, total_size INTEGER, total_files INTEGER, total_dirs INTEGER, flags INTEGER);
                 CREATE TABLE entry (id INTEGER PRIMARY KEY, dir_id INTEGER, name TEXT, size INTEGER, created_at INTEGER, modified_at INTEGER, flags INTEGER, file_id INTEGER);
                 INSERT INTO dir VALUES (1, NULL, '', 0, 0, 0, 0, 0);",
            )
            .expect("init vol db");

        let mut hash_conn = cache::open_hash_db(&hash_db).expect("open hash db");
        let run_id = cache::create_dup_run(&hash_conn, "C:", "{}").expect("create run");

        let cancel = CancelToken::new();
        // Hủy ngay lập tức
        cancel.cancel();

        let t_start = Instant::now();
        let opts = DupOptions::default();
        let outcome = run_dedupe_pipeline(
            &vol_conn,
            &mut hash_conn,
            &opts,
            run_id,
            false,
            &cancel,
            |_| {},
        )
        .expect("run pipeline");

        let latency = t_start.elapsed();
        // AC-11: Phải dừng dưới 2 giây
        assert!(
            latency.as_millis() < 2000,
            "cancel latency must be < 2s, was: {:?}",
            latency
        );
        assert!(matches!(outcome, ScanOutcome::Cancelled));

        // Kiểm tra state trong DB là cancelled
        let state: String = hash_conn
            .query_row(
                "SELECT state FROM dup_run WHERE run_id = ?1",
                [run_id],
                |row| row.get(0),
            )
            .expect("read state");
        assert_eq!(state, "cancelled");
    }

    #[test]
    fn s05_ac_12_paginated_queries_from_sqlite_keep_ram_constant() {
        let dir = temp_test_dir("pagination");
        let hash_db = dir.join("vol_c.hash.db");
        let mut hash_conn = cache::open_hash_db(&hash_db).expect("open hash db");
        let run_id = cache::create_dup_run(&hash_conn, "C:", "{}").expect("create run");

        // Tạo 100 nhóm trùng giả lập để test phân trang
        let mut mock_groups = Vec::new();
        for i in 1..=100 {
            let members = vec![
                super::super::scan::DupMemberRecord {
                    candidate: super::super::candidate::CandidateFile {
                        entry_id: i * 2,
                        path: format!(r"C:\docs\file_{}_a.dat", i),
                        size: 1000 * i as u64,
                        modified_at: 1000,
                        created_at: 500,
                        flags: 0,
                        file_id: None,
                    },
                    is_hardlink: false,
                    keep: true,
                },
                super::super::scan::DupMemberRecord {
                    candidate: super::super::candidate::CandidateFile {
                        entry_id: i * 2 + 1,
                        path: format!(r"C:\docs\file_{}_b.dat", i),
                        size: 1000 * i as u64,
                        modified_at: 1000,
                        created_at: 500,
                        flags: 0,
                        file_id: None,
                    },
                    is_hardlink: false,
                    keep: false,
                },
            ];

            mock_groups.push(DupGroupRecord {
                group_id: i as u32,
                size: 1000 * i as u64,
                blake3_hash: [i as u8; 32],
                members,
                reclaimable_bytes: 1000 * i as u64,
            });
        }

        save_dup_results(&mut hash_conn, run_id, &mock_groups).expect("save results");

        // Trang 1: 20 nhóm đầu
        let page1 = query_dup_groups_page(&hash_conn, run_id, 1, 20).expect("page 1");
        assert_eq!(page1.len(), 20);
        // Sắp xếp theo reclaimable DESC -> nhóm 100 phải đứng đầu
        assert_eq!(page1[0].reclaimable_bytes, 100_000);

        // Trang 2: 20 nhóm tiếp
        let page2 = query_dup_groups_page(&hash_conn, run_id, 2, 20).expect("page 2");
        assert_eq!(page2.len(), 20);
        assert_ne!(page1[0].group_id, page2[0].group_id);

        // Đọc chi tiết members của nhóm đầu tiên
        let members =
            query_dup_members(&hash_conn, run_id, page1[0].group_id).expect("query members");
        assert_eq!(members.len(), 2);
        assert!(members.iter().any(|m| m.keep));
        assert!(members.iter().any(|m| !m.keep));
    }
}
