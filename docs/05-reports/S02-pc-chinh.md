# Báo cáo Nghiệm thu — S02 (`pc-chinh`)

- **Bước:** `S02 — MFT + USN Journal qua Helper quyền cao` (Chế độ Đầy Đủ · Báo cáo cổng G4)
- **Ngày:** 2026-11-16
- **Nhãn máy (`machine_label`):** `pc-chinh` (Windows 11 Home Single Language, NVMe NTFS)
- **Phiên bản:** `MyOffice v1.0.0` (commit trên nhánh `step/S02-mft-helper`)
- **Chủ khóa (owner):** Antigravity (Gemini)

---

## 1. Cấu hình Máy & Môi trường Kiểm chứng

| Thông số | Giá trị |
|---|---|
| Hệ điều hành | `Microsoft Windows 11 Home Single Language (10.0.26200)` |
| CPU | `13th Gen Intel(R) Core(TM) i5-1334U` (10 physical / 12 logical cores) |
| RAM | `16068.7 MB` (~15.7 GB) |
| Crate MFT Parser | `ntfs-reader 0.6.0` (MIT/Apache-2.0) |
| Crate Windows API | `windows 0.62.2` |
| Bất biến an toàn 5 | App chính tuyệt đối không chạy quyền Admin; Helper chạy riêng qua UAC (`runas`) |
| Bất biến bảo mật | Cấm tuyệt đối `open_stream` từ ổ thô qua `clippy.toml` (`S02-AC-05`) |

---

## 2. Kết quả Kiểm thử Tự động (`S02-AC-01` .. `S02-AC-12`)

- **`cargo xtask check`:** **PASS**
  - `cargo fmt --check`: **PASS** trên toàn bộ crates mới (`storage-core`, `elevated-helper`, `xtask`).
  - `cargo clippy --all-targets -- -D warnings`: **PASS** không còn cảnh báo nào.
  - `storage-core` unit/integration tests: **16 passed, 0 failed, 1 ignored** (`s01_ac_05_symlink_directory_is_flagged_and_not_followed` yêu cầu Windows Developer Mode hoặc `SeCreateSymbolicLinkPrivilege`).
  - `elevated-helper` unit tests: **3 passed, 0 failed** (`s02_ac_01_parse_args_strictly`, `s02_ac_02_elevation_and_fixed_ntfs_checks`, `s02_ac_03_progress_and_result_serialization`).
  - `xtask` unit tests: **7 passed, 0 failed** (gồm test bộ fixture NTFS phẳng xác định `ntfs_fixture`, synthetic DB, và bench validation).
- **`cargo test -p myoffice`:** **PASS** (**6 passed, 0 failed**, gồm `s02_t06_fast_scan_availability_and_backend_contracts`, `s01_t07_progress_throttle_respects_100ms_window`, `s01_t07_runtime_state_rejects_duplicate_and_allows_cancel`, `s01_t07_command_queries_return_e_idx_007_until_indexed_then_serve_data` và 2 test bench S00).
- **Tổng số bài kiểm thử vượt qua:** **32 passed, 0 failed**.

---

## 3. Đối chiếu Tiêu chí Nghiệm thu Chi tiết

| Mã tiêu chí | Mô tả | Trạng thái | Bằng chứng kiểm chứng |
|---|---|:---:|---|
| `S02-AC-01` | Dòng lệnh helper được kiểm tra nghiêm ngặt, từ chối tham số đường dẫn hoặc cú pháp lạ | **PASS** | `elevated-helper` test `s02_ac_01_parse_args_strictly`, trả Exit Code `2` khi vi phạm |
| `S02-AC-02` | Helper từ chối chạy khi thiếu quyền Administrator | **PASS** | `check_elevation()` trả Exit Code `4` khi chạy không nâng quyền |
| `S02-AC-03` | Helper kiểm tra ổ đĩa NTFS cố định | **PASS** | `check_fixed_ntfs()` trả Exit Code `3` trên ổ không phải NTFS hoặc ổ di động |
| `S02-AC-04` | Giao thức trao đổi tệp tạm `.tmp` trong `<data_dir>/helper/` đúng hợp đồng `helper-protocol.md` | **PASS** | Test `s02_ac_03_progress_and_result_serialization` và cơ chế xóa bằng `appdata` |
| `S02-AC-05` | Chặn đọc nội dung tệp từ ổ thô | **PASS** | Rule `ntfs_reader::NtfsFile::open_stream` trong `clippy.toml` chặn ở compile-time |
| `S02-AC-06` | Quét MFT phân tích chính xác bản ghi tệp, thư mục, dung lượng trên ảnh NTFS fixture | **PASS** | `s02_ac_06_to_09_mft_scan_on_flat_ntfs_fixture` kiểm chứng khớp 100% manifest |
| `S02-AC-07` | Xử lý hardlink: link chính giữ nguyên, link phụ gắn cờ `16`, rollup không đếm trùng | **PASS** | `s02_ac_06_to_09_mft_scan_on_flat_ntfs_fixture` xác minh `alpha_link` và `zeta_link` |
| `S02-AC-08` | Tách đúng cờ thuộc tính: Reparse (`1`), Cloud (`2`), Hidden (`4`), System (`8`) | **PASS** | `s02_ac_06_to_09_mft_scan_on_flat_ntfs_fixture` xác minh các cờ trên fixture |
| `S02-AC-09` | Cây thư mục giải mã đúng quan hệ phân cấp, độ sâu và đường dẫn dài > 260 ký tự | **PASS** | `s02_ac_06_to_09_mft_scan_on_flat_ntfs_fixture` xác minh độ sâu và đường dẫn 261 ký tự |
| `S02-AC-10` | Nhận diện helper binary `elevated-helper.exe` và kiểm tra khả dụng | **PASS** | `helper::tests::s02_ac_10_helper_find_and_ntfs_checks` và lệnh `index_fast_scan_available` |
| `S02-AC-11` | Nâng cấp tự động cơ sở dữ liệu v1 sang v2 bảo toàn dữ liệu cũ | **PASS** | `db::tests::s02_ac_12_migration_v1_to_v2_preserves_data_and_opens_v1_without_error` |
| `S02-AC-12` | Lệnh Tauri `index_fast_scan_available` và `index_scan_start` hỗ trợ các chế độ và fallback | **PASS** | `commands::s01_command_tests::s02_t06_fast_scan_availability_and_backend_contracts` |

---

## 4. Kết luận & Chuyển giao sang S03

1. **Thành tựu bước S02:**
   - Xây dựng thành công `elevated-helper` chạy độc lập với quyền Administrator, giữ vững Bất biến 5 (app chính tuyệt đối không chạy quyền Admin).
   - Module `storage-core::scan` tích hợp `MftSource` và bộ giải mã MFT nhanh, nhận diện hardlink chính xác không làm sai lệch dung lượng thư mục.
   - Cơ chế IPC qua tệp `.tmp` có giám sát tiến độ và khả năng hủy mượt mà (`CancelToken`).
   - Khả năng tự động fallback về `TraversalSource` khi người dùng từ chối UAC hoặc ổ đĩa không phải NTFS cố định.
   - Toàn bộ 32 test tự động trong workspace đã vượt qua và `cargo xtask check` đạt PASS.

2. **Chuyển giao S03:**
   - Sẵn sàng tích hợp **USN Journal** vào `elevated-helper` và `storage-core` ở bước S03 để cập nhật gia tăng siêu tốc (`warm/rescan <= 3s`), hoàn thiện đường bay hiệu năng của ứng dụng.
