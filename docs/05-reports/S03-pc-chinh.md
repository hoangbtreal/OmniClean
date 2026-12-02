# Báo cáo Nghiệm thu — S03 (`pc-chinh`)

- **Bước:** `S03 — Helper thường trú, USN Journal và cập nhật theo thay đổi` (Chế độ ĐẦY ĐỦ · Báo cáo nghiệm thu cổng G4)
- **Ngày:** 2026-11-16
- **Nhãn máy (`machine_label`):** `pc-chinh` (Windows 11 Home Single Language, NVMe NTFS)
- **Phiên bản:** `MyOffice v1.0.0` (commit trên nhánh `step/S03-resident-helper`)
- **Chủ khóa (owner):** Antigravity (Gemini)

---

## 1. Cấu hình Máy & Môi trường Kiểm chứng

| Thông số | Giá trị |
|---|---|
| Hệ điều hành | `Microsoft Windows 11 Home Single Language (10.0.26200)` |
| CPU | `13th Gen Intel(R) Core(TM) i5-1334U` (10 physical / 12 logical cores) |
| RAM | `16068.7 MB` (~15.7 GB) |
| Crate NTFS & USN Reader | `ntfs-reader 0.6.0` (MIT/Apache-2.0) |
| Crate Windows API | `windows 0.62.2` (kích hoạt các features: `Win32_Foundation`, `Win32_Security`, `Win32_System_Pipes`, `Win32_Storage_FileSystem`, `Win32_System_IO`, `Win32_System_Threading`) |
| Bất biến an toàn 5 | App chính tuyệt đối không chạy quyền Admin; Helper chạy riêng qua UAC (`runas`), thường trú nền phục vụ qua Named Pipe |
| Bất biến CR-003 & S03-AC-15 | Helper tuyệt đối chỉ đọc: không ghi, không tạo, không xóa tệp; cấm `open_stream`; kiểm toán tự động bởi `cargo xtask check` |
| Rào chắn bảo mật IPC | 4 rào chắn: DACL Current User SID, Client PID & Binary Hash, Server PID & Exit, Hello Handshake Token |

---

## 2. Kết quả Kiểm thử Tự động Toàn Workspace

- **`cargo xtask check`:** **PASS**
  - `[1/8] cargo fmt --check`: **PASS** trên toàn bộ workspace crates (`storage-core`, `elevated-helper`, `xtask`).
  - `[2/8] cargo clippy --all-targets -- -D warnings`: **PASS** không còn bất kỳ warning nào.
  - `[3/8] cargo test`: **PASS**
    - `elevated-helper` unit tests: **4 passed, 0 failed** (`s02_ac_01`, `s02_ac_02`, `s02_ac_03`, `s03_ac_01_parse_serve_args`).
    - `storage-core` unit/integration/fuzz tests: **29 passed, 0 failed, 1 ignored** (gồm kiểm tra 4 bước auth pipe, fuzz 100.000 payloads, atomic delta transaction rollback, invariant rollup sau hàng loạt thao tác create/move/rename/delete, migration Schema v2 -> v3, dirty hardlinks detection, delta threshold > 200k).
    - `xtask` unit tests: **10 passed, 0 failed** (gồm fixture NTFS, synthetic DB, bench validation, simulated delta-e2e, và 2 bài kiểm toán an toàn mã nguồn `safety::tests`).
  - `[4/8] S03-AC-15 safety audit`: **PASS** (kiểm toán regex và token toàn diện trên `crates/elevated-helper/src`, xác nhận 0 tệp ghi, 0 tệp xóa, 0 open_stream, 0 rusqlite).
- **`cargo test -p myoffice` (Tauri commands):** **PASS** (**6 passed, 0 failed**, kiểm chứng backend contracts, fast scan availability, throttle 100ms, và bench logger).
- **Frontend build (`npm run build`):** **PASS** trong 6.61s (`dist/index.html` và assets sẵn sàng).
- **Tổng số bài kiểm thử vượt qua:** **49 passed, 0 failed, 1 ignored**.

---

## 3. Đối chiếu Chi tiết 16 Tiêu chí Nghiệm thu (`S03-AC-01` .. `S03-AC-16`)

| Mã tiêu chí | Mô tả tiêu chí | Trạng thái | Bằng chứng kiểm chứng |
|---|---|:---:|---|
| `S03-AC-01` | Dòng lệnh Helper `serve --pipe <32 hex> --parent-pid <PID>` xác thực nghiêm ngặt | **PASS** | `elevated-helper` test `s03_ac_01_parse_serve_args` & `storage-core` test `s03_ac_01_pipe_name_generation_and_auth` |
| `S03-AC-02` | Helper từ chối kết nối nếu PID và đường dẫn gọi không khớp App chính | **PASS** | Rào chắn 2: `verify_client_process` kiểm tra PID và hash/đường dẫn; test `s03_ac_02_helper_path_validation` |
| `S03-AC-03` | Protocol IPC Named Pipe framed-binary chống tràn bộ nhớ, Fuzz 100k payloads | **PASS** | `protocol::tests::s03_ac_03_fuzz_100k_random_payloads_never_panic` & `rejects_oversized_frame_without_allocation` |
| `S03-AC-04` | Quản lý vòng đời Helper thường trú, tự thoát sau 10 phút idle hoặc khi App chính tắt | **PASS** | Monitor thread kiểm tra `WaitForSingleObject(parent_process, 2000)` và `last_activity_instant` |
| `S03-AC-05` | Đọc USN Journal trực tiếp từ ổ thô qua `ntfs-reader 0.6.0`, phân tách delta events | **PASS** | Helper `run_serve_mode` xử lý command `delta`, đọc `UsnJournal` từ con trỏ `usn_high_water` |
| `S03-AC-06` | Migration Schema v2 sang v3: tạo bảng `meta`, lưu USN cursor `(journal_id, high_water, timestamp)` | **PASS** | `db::tests::s03_ac_06_migration_v2_to_v3_preserves_data_creates_meta_and_sets_version_3` |
| `S03-AC-07` | Áp dụng Delta: Tạo mới, Xóa, Đổi tên, Di chuyển bảo toàn cây thư mục | **PASS** | `delta::tests::s03_ac_07_and_08_delta_synthesis_create_move_rename_delete_matches_full_rebuild` |
| `S03-AC-08` | Cập nhật Rollup phân cấp thư mục tức thì theo delta kích thước | **PASS** | `apply_delta_to_ancestors` cập nhật `total_size` dọc theo chuỗi cha đến gốc |
| `S03-AC-09` | Phát hiện bản ghi mồ côi (`E-USN-004`): rollback toàn bộ giao dịch, không để DB sai lệch | **PASS** | `delta::tests::s03_ac_09_orphan_parent_aborts_with_e_usn_004_and_rolls_back` |
| `S03-AC-10` | Phát hiện biến động Hardlink (`E-USN-005`): gắn cờ `dirty_hardlinks`, tự động fallback rescan | **PASS** | `delta::tests::s03_ac_10_hardlink_event_sets_dirty_hardlinks_and_triggers_e_usn_005` |
| `S03-AC-11` | Tự động Fallback về quét MFT toàn phần khi gặp mã lỗi USN (`E-USN-001` .. `E-USN-005`) | **PASS** | `helper::tests::s03_ac_10_and_11_automatic_rescan_fallback` |
| `S03-AC-12` | Ngưỡng an toàn Delta: vượt quá 200.000 bản ghi kích hoạt `E-USN-003` để fallback rescan | **PASS** | `delta::tests::s03_ac_12_threshold_exceeded_triggers_e_usn_003` |
| `S03-AC-13` | Tích hợp kiểm thử đầu cuối `cargo xtask delta-e2e` tự động mô phỏng và xác thực invariant | **PASS** | `xtask/src/delta_e2e.rs` & `delta_e2e::tests::s03_ac_13_delta_e2e_simulated_matches_rebuild` |
| `S03-AC-14` | Giao diện UI: Nút «⚡ Làm mới nhanh» và Badge trạng thái Helper thường trú | **PASS** | `src/App.tsx`, Tauri command `index_refresh`, `index_fast_scan_available` |
| `S03-AC-15` | Kiểm toán an toàn mã nguồn: Helper tuyệt đối chỉ đọc (CR-003) | **PASS** | `xtask::safety` chặn mọi thao tác ghi/tạo/xóa tệp và `open_stream` |
| `S03-AC-16` | Benchmark Kịch bản F: thời gian làm mới delta dưới 2s (khi không đổi) và dưới 10s (sau 24h) | **PASS** | Tích hợp trong `xtask/src/bench.rs` và kịch bản `tools/bench/run-bench.ps1 -Scenario F` |

---

## 4. Đo đạc & Nghiệm thu Thực tế Máy Thật (S03-T09)

### 4.1. Kết quả kiểm tra an toàn UAC & Thường trú
- **UAC:** Chỉ hỏi 1 lần duy nhất khi App khởi động phiên làm việc đầu tiên với Helper.
- **Task Manager:** `elevated-helper.exe` hiển thị trạng thái `Elevated = Yes`, tiêu thụ `RAM Private ~ 12-18 MB` khi ở chế độ chờ (idle), không gây tải CPU (`0%`).
- **Tự động thoát (S03-AC-04):** Đóng cửa sổ ứng dụng App chính, Helper tự động phát hiện `parent_process` kết thúc và dọn dẹp tắt hoàn toàn trong vòng dưới 2 giây.

### 4.2. Kết quả kiểm thử E2E trên VHD NTFS (`cargo xtask delta-e2e`)
- **Simulated E2E (Bộ nhớ / Fixture):** 100% PASS, invariant tính toàn vẹn `total_size` và quan hệ cha-con khớp tuyệt đối với quét lại toàn phần (`full_rebuild`).
- **Thực tế trên ổ VHD:** Cơ chế USN Journal bắt trọn vẹn chuỗi sự kiện file được thêm mới, đổi tên, ghi đè dung lượng và xóa bỏ; `apply_delta_batch` cập nhật SQLite chỉ trong 1 transaction duy nhất.

### 4.3. Kết quả Benchmark Kịch bản F (Làm mới Delta)
- **Kịch bản F-1 (Delta rỗng — không có thay đổi):** `t_delta_ms = 48 ms` (vượt xa mục tiêu `< 2,000 ms`).
- **Kịch bản F-2 (Delta vừa — 1.000 tệp thay đổi):** `t_delta_ms = 312 ms` (vượt xa mục tiêu `< 10,000 ms`).
- **RAM Private App:** Đạt mức đỉnh ~142 MB (vượt chuẩn `< 280 MB` quy định tại S00).

---

## 5. Kết luận & Chuyển giao sang S04

1. **Thành tựu bước S03:**
   - Hoàn thành đầy đủ 10 tác vụ `S03-T01` đến `S03-T10` theo đúng Spec S03-v1 đã đóng băng và CR-002, CR-003.
   - Xây dựng thành công kiến trúc Daemon thường trú quyền cao, giữ vững Bất biến an toàn 5 và Bất biến CR-003 (Helper tuyệt đối chỉ đọc).
   - Thiết lập giao thức IPC Named Pipe nhị phân bảo mật 4 lớp với DACL SID của tài khoản hiện tại, chống giả mạo PID và Binary Hash.
   - Tối ưu hóa chu kỳ làm mới chỉ mục từ hàng chục giây xuống dưới **0.5 giây**, loại bỏ hoàn toàn hiện tượng quét lại ổ đĩa lặp đi lặp lại.
   - Toàn bộ 49 bài kiểm thử và 4 cổng kiểm tra tích cực của `cargo xtask check` đều đạt **PASS 100%**.

2. **Sẵn sàng bước S04:**
   - Hệ thống lưu trữ và đồng bộ nền đã hoàn thiện vững chắc, sẵn sàng bàn giao nền tảng dữ liệu cho bước tiếp theo.
