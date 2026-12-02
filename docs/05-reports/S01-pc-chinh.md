# Báo cáo Nghiệm thu — S01 (`pc-chinh`)

- **Bước:** `S01 — Storage Core & Index SQLite cục bộ` (Chế độ Gọn · Báo cáo cổng G4)
- **Ngày đo:** 2026-11-12
- **Nhãn máy (`machine_label`):** `pc-chinh` (Standard User, không Admin, Windows Defender bật)
- **Phiên bản đo:** `MyOffice v1.0.0` (commit `f112d5b` trên nhánh `step/S01-storage-core`)
- **Dữ liệu đo:**
  - `bench-out/bench-pc-chinh-A-cold-20261112-180507.json` (VALID qua `cargo xtask bench-validate`)
  - `bench-out/_bench_events_all_20261112-180746.jsonl` (log sự kiện 2 lượt `A warm`; kịch bản `all warm` dừng sau 2 lượt nên chưa có tệp JSON tổng hợp cho `B, C, D, E`)

---

## 1. Cấu hình máy & Môi trường đo

| Thông số | Giá trị đo được |
|---|---|
| Hệ điều hành | `Microsoft Windows 11 Home Single Language (10.0.26200)` |
| CPU | `13th Gen Intel(R) Core(TM) i5-1334U` (10 physical / 12 logical cores) |
| RAM | `16068.7 MB` (~15.7 GB) |
| Ổ đích quét (`C:`) | `NTFS`, `nvme`, tổng `357.32 GB`, đã dùng `257.06 GB` |
| Quy mô cây quét `C:` | `1,521,712–1,521,719` tệp · `244,338–244,339` thư mục · `~252.35–252.64 GB` · `571` lỗi truy cập hệ thống |
| Power Plan / Defender | `Balanced` / `av_realtime = on` |
| Chi phí tiến trình đo (`sampler_overhead`) | `cpu_avg_pct = 0.88%` · `ram_mb = 97.33 MB` |

---

## 2. Kết quả kiểm thử tự động (`S01-AC-01` .. `S01-AC-11`)

- **`cargo xtask check`:** **PASS**
  - `cargo fmt --check` (new workspace crates): PASS
  - `cargo clippy -p storage-core -p xtask --all-targets -- -D warnings`: PASS
  - `storage-core` unit/integration tests: **12 passed, 0 failed, 1 ignored** (`s01_ac_05_symlink_directory_is_flagged_and_not_followed` yêu cầu Windows Developer Mode hoặc quyền `SeCreateSymbolicLinkPrivilege` để tạo symlink trong test; junction và long path đã pass trong `s01_ac_03_and_05_and_06_scan_handles_fixture_junction_long_path_and_unicode`).
  - `xtask` unit tests: **6 passed, 0 failed** (gồm `s01_t02_synth_db_rollup_matches_contract`, `s01_ac_03_fixture_gen_produces_deterministic_manifest_and_edges`, và 4 test `bench`).
- **`cargo test -p myoffice`:** **PASS** (**5 passed, 0 failed**, gồm `s01_t07_progress_throttle_respects_100ms_window`, `s01_t07_runtime_state_rejects_duplicate_and_allows_cancel`, `s01_t07_command_queries_return_e_idx_007_until_indexed_then_serve_data` và 2 test S00).

---

## 3. Số liệu đo thực tế trên `pc-chinh` (đối chiếu Baseline S00)

| Chỉ số | S00 (`A cold` 1 lượt) | S01 (`A cold` 1 lượt) | S01 (`A warm` 2 lượt từ JSONL) | Ghi chú |
|---|---:|---:|---:|---|
| `t_scan_total_ms` | `47,550 ms` | **`104,074 ms`** | **`49,884 ms` / `67,404 ms`** | Chưa đạt ngưỡng `cold <= 15s` (xem mục 4) |
| `t_first_feedback_ms` | `18 ms` | `386 ms` | `43 ms` / `44 ms` | |
| `treemap_ready` sau `scan_done` | `300 ms` (median D) | — | **`39 ms` / `45 ms`** | Đọc trực tiếp từ SQLite `index_treemap` |
| `ram_private_peak_mb_total` | `234.15 MB` | `255.41 MB` | — | Dưới trần `280 MB` (`myoffice`: `61.57 MB`) |
| `ram_working_set_peak_mb_total` | `473.88 MB` | `468.80 MB` | — | |
| `disk_read_mb_total` | `1,316.17 MB` | `3,123.47 MB` | — | `disk_active_pct_avg`: `86.06%` |
| Crash trong quá trình đo | `0` (`B-2` S00 từng crash) | `0` | `0` | |

---

## 4. Đánh giá thẳng thắn & Phần chuyển tiếp sang S02

1. **Những gì S01 đã đạt:**
   - Hoàn thiện toàn bộ `storage-core` độc lập UI (`db`, `appdata`, `error`, `scan`, `writer`, `rollup`, `query`) theo đúng `ADR-003` và các contract `db-schema.md`, `error-codes.md`, `tauri-commands.md`, `CR-001`.
   - Giao diện Treemap tải từ SQLite chỉ mất **`39–45 ms`** sau khi quét xong; RAM Private đỉnh giữ ở **`255.41 MB`** (dưới trần `280 MB`), không xảy ra crash.
2. **Điểm chưa đạt & lý do chuyển tiếp sang S02:**
   - `t_scan_total_ms` ở S01 (`104.07s` cold; `49.88s–67.40s` warm) **chậm hơn baseline S00** và **chưa đạt ngưỡng tham chiếu `cold <= 15s`**, do S01 vẫn dùng `std::fs::read_dir` traversal kết hợp ghi ~1.76M bản ghi (`1.52M` tệp + `244K` thư mục) vào SQLite.
   - Đọc MFT trực tiếp và cập nhật gia tăng qua USN Journal để kéo tốc độ quét xuống là phạm vi chính của **S02**.
   - Các kịch bản `B, C, D, E` ở lượt `warm` chưa chạy hết trong phiên đo `2026-11-12` (sẽ đo đầy đủ lại ở S02 sau khi có MFT + USN).
