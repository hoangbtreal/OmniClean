# Báo cáo Bước S11 — Gỡ cài đặt sâu (Deep Uninstaller)

- **Ngày hoàn tất:** 2026-11-25
- **Phạm vi:** Nghiên cứu sự phù hợp và triển khai Spec S11 (`S11-AC-01` .. `S11-AC-14`) trên `storage-core::uninstall`, `src-tauri`, `xtask::safety`, và giao diện `src/App.tsx` dưới cờ `uninstall_v2`.

## 1. Kết quả nghiên cứu sự phù hợp với codebase hiện có
- **Module cũ (`src-tauri/src/core/leftovers/mod.rs`):** Chỉ quét `%LOCALAPPDATA%`, `%APPDATA%`, `%ProgramData%` bằng so khớp chuỗi mờ (fuzzy substring) để tìm thư mục mồ côi. Module cũ **không** liệt kê ứng dụng từ Registry `Uninstall`, **không** điều phối trình gỡ cài đặt gốc, và **không** có cơ chế khóa/chặn hay lịch sử gỡ.
- **Kết luận tương thích:** S11 hoàn toàn tương thích và bổ sung phần lõi còn thiếu. Tích hợp dưới chế độ `uninstall_v2` (mặc định bật `🛡️ Gỡ Cài Đặt Sâu (V2)` trong tab "Gỡ Cài Đặt & Tàn Dư"), vẫn giữ chuyển mạch về `📦 Tàn Dư Mồ Côi (Cũ)` để không làm gián đoạn luồng cũ.

## 2. Kiến trúc & Hợp đồng đã triển khai
- **ADR & Contracts:**
  - `docs/01-decisions/ADR-014-uninstall.md`
  - `docs/03-contracts/uninstall-history-schema.md`
  - `docs/03-contracts/error-codes.md` (`E-UNI-001` .. `E-UNI-007`)
  - `docs/03-contracts/tauri-commands.md` (Section 9: `uninstall_list`, `uninstall_plan`, `uninstall_run`, `leftovers_scan`, `leftovers_make_plan`, `uninstall_history`)
  - `docs/05-reports/S11-probe.md` (Khảo sát Registry máy thật: `HKLM` 64-bit 71 khóa, `WOW6432Node` 69 khóa, `HKCU` 0 khóa)
- **Rust Core (`crates/storage-core/src/uninstall/`):**
  - `list.rs`: Đọc 3 nhánh (`HKLM 64-bit`, `HKLM 32-bit`, `HKCU`), phân loại `Hidden` / `Blocked` / `Warn` / `Normal`, không gộp chéo hive, kiểm tra tiến trình đang chạy qua ToolHelp.
  - `parse.rs`: Phân tích `UninstallString` / `QuietUninstallString`, chặn tuyệt đối trình thông dịch script (`cmd`, `powershell`, `pwsh`, `wscript`, `cscript`, `mshta`, `rundll32`, `regsvr32`) với mã `E-UNI-003`.
  - `run.rs`: Thực thi trình gỡ gốc duy nhất qua `ShellExecuteExW`, không bao giờ kill tiến trình gỡ, đối chiếu xóa khóa Registry sau khi thoát, trả `E-UNI-005` kèm luồng xác nhận thủ công nếu khóa chưa mất.
  - `leftovers.rs`: Quét tàn dư khớp chính xác tên thư mục trên `InstallLocation`, `AppData\Local`, `AppData\Roaming`, `ProgramData`, gắn cờ `may_contain_user_data`, không chọn sẵn mục `AppData`/`ProgramData`, chuyển xóa qua **S04 Action Engine** (`vault` mặc định, không gọi `std::fs::remove_*` trực tiếp).
  - `history.rs`: Ghi nguyên tử `<data_dir>/uninstall-history.json` (tối đa 1000 bản ghi).

## 3. Kiểm thử & Kiểm toán tĩnh
- `npm run build`: `tsc && vite build` thành công (`dist/assets/index-BfwtSmj9.js` built in 5.67s).
- `cargo test -p storage-core -- uninstall`: **5/5 tests PASS** (`test_s11_ac01_ac03_list_classification_and_no_merge_across_hives`, `test_s11_ac04_command_parsing_and_script_blocking`, `test_s11_ac06_uninstall_completion_and_not_completed`, `test_s11_ac02_ac08_ac09_ac12_leftovers_exact_match_and_s04_vault`, `test_s11_ac11_uninstall_history_atomic_persistence`).
- `cargo xtask check`:
  - `[1/8] cargo fmt --check`: PASS.
  - `[3/8] cargo test -p storage-core -p elevated-helper -p xtask`: `145 passed; 0 failed; 1 ignored` (`storage-core`), `4 passed` (`wsl_e2e`), `21 passed` (`xtask`).
  - `[6/8] S11-AC-05 & S11-AC-10: uninstall safety audit`: PASS (0 lệnh ghi/xóa Registry, 0 `cmd /c`, `ShellExecuteExW` cô lập trong `uninstall/run.rs` và `helper.rs`).
