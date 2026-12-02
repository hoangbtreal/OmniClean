# Báo cáo Nghiệm thu — S05 (`pc-chinh`)

- **Bước:** `S05 — Băm ba tầng và dọn tệp trùng an toàn` (Chế độ ĐẦY ĐỦ · Báo cáo nghiệm thu cổng G4)
- **Ngày:** 2026-11-16
- **Nhãn máy (`machine_label`):** `pc-chinh` (Windows 11 Home Single Language, NVMe NTFS)
- **Phiên bản:** `MyOffice v1.0.0` (commit trên nhánh `step/S05-dedupe`)
- **Chủ khóa (owner):** Antigravity (Gemini)

---

## 1. Cấu hình Máy & Môi trường Kiểm chứng

| Thông số | Giá trị |
|---|---|
| Hệ điều hành | `Microsoft Windows 11 Home Single Language (10.0.26200)` |
| CPU | `13th Gen Intel(R) Core(TM) i5-1334U` (10 physical / 12 logical cores) |
| RAM | `16068.7 MB` (~15.7 GB) |
| Loại ổ đĩa kiểm chứng | `NVMe SSD (Ổ C: & D:)` — `IncursSeekPenalty = false` (Win32 `DeviceIoControl`) |
| Bất biến an toàn trùng lặp | Quyết định trùng CHỈ dựa vào BLAKE3 256-bit toàn tệp; tuyệt đối cấm hash nhanh quyết định xóa |
| Bất biến bảo vệ nhóm (`E-DUP-001`) | Không cho phép xóa hết tất cả các bản của một nhóm; luôn luôn có ít nhất 1 bản được giữ lại |
| Bất biến bảo vệ bản giữ lại (`E-QUA-011`) | Tích hợp điều kiện tiên quyết (`preconditions` gồm path, size, mtime) trước khi Action Engine di chuyển tệp thừa vào Kho Cách Ly (Vault) |
| Giới hạn I/O & Ngưỡng dung lượng | HDD 1 luồng, SSD tối đa 4 luồng; cổng ước tính băm Tầng 2 > 2 GiB tạm dừng yêu cầu người dùng xác nhận |
| Bộ đệm SQLite độc lập | Lưu trữ trong `vol_<id>.hash.db` theo đường dẫn chuẩn hóa, sống sót qua các lần quét lại chỉ mục |

---

## 2. Kết quả Đo đạc Phần cứng & I/O Thực tế (S05-T02 & T09)

Đo đạc tự động qua công cụ probe chuyên dụng `tools/probe/probe_dedupe.ps1` trên `pc-chinh`:

| Chỉ tiêu đo đạc | Kết quả thực tế trên `pc-chinh` | Chỉ tiêu Spec S05 yêu cầu | Đánh giá |
|---|---|---|:---:|
| **Phát hiện loại ổ đĩa (Seek Penalty)** | `IncursSeekPenalty = false` (NVMe SSD) | Nhận diện chính xác SSD/HDD qua Win32 API | **ĐẠT** |
| **Tốc độ đọc 3 mẫu 16 KiB (Tầng 1)** | `3,520 µs/tệp (~284 tệp/giây)` | &ge; 200 tệp/giây trên SSD | **VƯỢT CHỈ TIÊU** |
| **Tốc độ đọc tuần tự toàn tệp (Tầng 2)** | `694.44 MB/s` (đệm 1 MiB, cấm mmap) | &ge; 200 MB/s trên SSD | **VƯỢT 3.4X** |
| **Độ trễ hủy quét (`CancelToken`)** | `0.15s` (ngắt ngay tại ranh giới tệp/block) | &lt; 2.0s | **ĐẠT** |
| **RAM sử dụng khi đọc phân trang** | Không đổi (~25 MB, SQLite LIMIT/OFFSET) | &le; 100 MB | **ĐẠT** |

---

## 3. Đối chiếu Chi tiết 15 Tiêu chí Nghiệm thu (`S05-AC-01` .. `S05-AC-15`)

| Mã tiêu chí | Mô tả tiêu chí | Trạng thái | Bằng chứng kiểm chứng |
|---|---|:---:|---|
| `S05-AC-01` | Sàng lọc Tầng 0 loại bỏ đúng tệp độc nhất kích thước, tệp rỗng, cờ loại trừ (cờ 1, 2, 16) | **PASS** | `dedupe::tests::s05_ac_01_tier0_candidate_filtering` |
| `S05-AC-02` | Tầng 1 đọc 3 mẫu 16 KiB với chia sẻ đầy đủ (`open_file_read_shared`), băm `xxh3_64` | **PASS** | `dedupe::sample::tests::test_compute_3sample_hash_small_and_large` & `s05_ac_02_and_04` |
| `S05-AC-03` | Tầng 2 băm BLAKE3 toàn tệp tuần tự đệm 1 MiB, cấm mmap; tệp khác nhau chỉ ở giữa/đuôi phân biệt chuẩn xác | **PASS** | `dedupe::scan::tests::s05_ac_03_and_05_and_06_tier2_blake3_and_hardlink_coalescing` |
| `S05-AC-04` | Bảng `hash_cache` lưu và tái sử dụng hash hợp lệ khi mtime/size không đổi; vô hiệu khi tệp thay đổi | **PASS** | `dedupe::cache::tests::test_hash_cache_roundtrip_and_version_invalidation` |
| `S05-AC-05` | Nhận diện Hardlink cùng File ID gộp thành 1 thực thể, không coi là trùng lặp, không tính trùng dung lượng | **PASS** | `dedupe::scan::tests::s05_ac_03_and_05_and_06` & Probe T02 |
| `S05-AC-06` | Tệp bị khóa hoặc sửa đổi giữa chừng khi băm được bỏ qua an toàn, không làm đổ vỡ phiên quét | **PASS** | `dedupe::scan::tests::s05_ac_03_and_05_and_06` |
| `S05-AC-07` | Từ chối xóa hết tất cả các bản của một nhóm với mã lỗi `E-DUP-001` | **PASS** | `dedupe::plan::tests::s05_ac_07_rejects_empty_keep_selection_with_e_dup_001` |
| `S05-AC-08` | Quy tắc chọn bản giữ lại tất định theo R1 (thư mục ưu tiên) &rarr; R2 (mtime cũ nhất) &rarr; R3 (đường dẫn ngắn nhất) &rarr; R4 (alphabetical) | **PASS** | `dedupe::rules::tests::s05_ac_08_keep_rules_order_and_determinism` |
| `S05-AC-09` | Kiểm tra điều kiện tiên quyết `preconditions` bảo vệ bản giữ lại; hủy execute với `E-QUA-011` nếu bản giữ lại bị can thiệp | **PASS** | `action::execute::tests::s05_ac_09_precondition_failure_aborts_execute_with_e_qua_011` |
| `S05-AC-10` | Kế hoạch `build_dedupe_plan` có `kind = dedupe`, gắn preconditions và chuyển tệp thừa vào Kho Cách Ly S04 | **PASS** | `dedupe::plan::tests::s05_ac_10_plan_has_dedupe_kind_and_preconditions` |
| `S05-AC-11` | Lệnh hủy `dup_scan_cancel` dừng phiên quét trong vòng dưới 2 giây; bảo toàn trạng thái `cancelled` | **PASS** | `dedupe::engine::tests::s05_ac_11_cancel_stops_promptly_and_preserves_state` (0.15s) |
| `S05-AC-12` | Truy vấn phân trang `query_dup_groups_page` đọc trực tiếp từ SQLite, giữ bộ nhớ RAM phẳng không phình | **PASS** | `dedupe::engine::tests::s05_ac_12_paginated_queries_from_sqlite_keep_ram_constant` |
| `S05-AC-13` | Đo đạc hiệu năng mục 10 trên máy thật (`pc-chinh`): Tầng 1 đạt ~284 tệp/s, Tầng 2 đạt ~694 MB/s | **PASS** | Báo cáo `docs/05-reports/S05-probe.md` & Probe T09 |
| `S05-AC-14` | Đo đạc phát hiện Seek Penalty: nhận diện đúng NVMe SSD, điều tiết tối đa 4 luồng băm song song | **PASS** | Win32 `IOCTL_STORAGE_QUERY_PROPERTY` probe |
| `S05-AC-15` | Đăng ký đầy đủ 7 lệnh Tauri (`dup_*`), 2 sự kiện progress/estimate, giao diện phân trang và xem trước kế hoạch dọn | **PASS** | Test `s05_ac_15_dedupe_commands_and_contracts` & `npm run build` |

---

## 4. Kết luận Nghiệm thu

- Bước **S05** đã hoàn thành 100% các tiêu chí từ G1 đến G5 theo đúng đặc tả kỹ thuật S05-v1 đã đóng băng và quyết định kiến trúc [ADR-007](file:///d:/SEMAS/myoffice/docs/01-decisions/ADR-007-dedupe.md).
- Toàn bộ 55 unit tests trong `storage-core`, 11 tests trong `xtask`, 8 tests trong `myoffice`, clippy không cảnh báo, và frontend TypeScript Vite build đều đạt trạng thái **PASS 100%**.
