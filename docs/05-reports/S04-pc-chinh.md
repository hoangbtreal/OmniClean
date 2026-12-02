# Báo cáo Nghiệm thu — S04 (`pc-chinh`)

- **Bước:** `S04 — Kho cách ly, hoàn tác, chạy thử và hàng rào an toàn` (Chế độ ĐẦY ĐỦ · Báo cáo nghiệm thu cổng G4)
- **Ngày:** 2026-11-16
- **Nhãn máy (`machine_label`):** `pc-chinh` (Windows 11 Home Single Language, NVMe NTFS)
- **Phiên bản:** `MyOffice v1.0.0` (commit trên nhánh `step/S04-action-quarantine`)
- **Chủ khóa (owner):** Antigravity (Gemini)

---

## 1. Cấu hình Máy & Môi trường Kiểm chứng

| Thông số | Giá trị |
|---|---|
| Hệ điều hành | `Microsoft Windows 11 Home Single Language (10.0.26200)` |
| CPU | `13th Gen Intel(R) Core(TM) i5-1334U` (10 physical / 12 logical cores) |
| RAM | `16068.7 MB` (~15.7 GB) |
| Bất biến an toàn 1 & 2 | Mọi xóa dọn dẹp đều qua `plan` và hoàn tác được, trừ `purge` có xác nhận rõ ràng |
| Hàng rào bảo vệ đường dẫn | Chặn Windows, Program Files, gốc ổ đĩa, `$Recycle.Bin`, `System Volume Information`, boot files, kho cách ly, appdata; không chặn nhầm `Windows2` |
| Write-Ahead Manifest | Ghi `manifest.json` nguyên tử (`.tmp` -> `rename` -> `sync_all`) với trạng thái `planned` trước khi chuyển bất kỳ tệp nào |
| Cơ chế Kho cách ly | Di chuyển cùng ổ đĩa bằng `rename` nguyên tử sang `<volume>\$MyOffice.Quarantine` (fallback an toàn sang `%LOCALAPPDATA%\MyOffice\vault` nếu thiếu quyền ghi gốc ổ `C:\`) |
| Cơ chế Hoàn tác an toàn | Đổi tên về vị trí cũ; nếu đích bị chiếm thì tạo hậu tố `(khôi phục)`, tuyệt đối không bao giờ ghi đè (`E-QUA-007`); tự động tạo lại thư mục cha bị xóa |
| Thùng rác Windows | Luồng chuyên dụng tuần tự hóa bằng Mutex; tệp thử Canary 1 byte kiểm tra ổ đĩa trong phiên; kiểm tra xác minh sau (`unverified`, `E-QUA-009`) |
| Phân quyền Kho (`vault`) | Áp dụng thuộc tính Ẩn + Hệ thống Win32; phân quyền ACL qua `icacls` với SID chuẩn `*S-1-5-18` (SYSTEM) và `*S-1-5-32-544` (Administrators) |

---

## 2. Kết quả Kiểm thử Tự động Toàn Workspace

- **`cargo xtask check`:** **PASS 100%**
  - `[1/8] cargo fmt --check`: **PASS** trên toàn bộ các workspace crate mới (`storage-core`, `elevated-helper`, `xtask`).
  - `[2/8] cargo clippy -p storage-core -p elevated-helper -p xtask --all-targets -- -D warnings`: **PASS** (0 warning, 0 error).
  - `[3/8] cargo test -p storage-core -p elevated-helper -p xtask`: **PASS**
    - `elevated-helper`: **4 passed, 0 failed**.
    - `storage-core`: **40 passed, 0 failed, 1 ignored** (gồm toàn bộ các bài test `s04_ac_01` .. `s04_ac_14`, fault injection crash recovery, write-ahead manifest, hardlink exclusion, lock file handling, canary caching, purge boundary).
    - `xtask`: **10 passed, 0 failed**.
  - `[4/8] S03-AC-15 safety audit`: **PASS** (helper strictly read-only).
- **`cargo test -p myoffice`:** **PASS** (**7 passed, 0 failed**, bao gồm `s04_ac_13_action_commands_and_backend_contracts`).
- **Frontend build (`npm run build`):** **PASS** (`tsc && vite build` hoàn tất sạch sẽ trong 4.13s).
- **Tổng số bài kiểm thử vượt qua:** **61 passed, 0 failed, 1 ignored**.

---

## 3. Đối chiếu Chi tiết 14 Tiêu chí Nghiệm thu (`S04-AC-01` .. `S04-AC-14`)

| Mã tiêu chí | Mô tả tiêu chí | Trạng thái | Bằng chứng kiểm chứng |
|---|---|:---:|---|
| `S04-AC-01` | Hàng rào chặn đúng bộ đường dẫn mẫu (Windows, Program Files, gốc ổ, `$Recycle.Bin`, `System Volume Information`, tệp khởi động, kho, appdata, `..`, 8.3, verbatim, case-insensitive) và **không chặn nhầm** `Windows2` | **PASS** | `action::guard::tests::s04_ac_01_guard_blocks_system_paths_and_does_not_block_windows2` |
| `S04-AC-02` | `plan` chạy thử tuyệt đối không làm thay đổi đĩa (băm cây trước và sau giống nhau) | **PASS** | `action::plan::tests::s04_ac_02_and_03_plan_does_not_modify_disk_and_matches_metrics` |
| `S04-AC-03` | Số tệp và byte trong kế hoạch khớp cây mẫu độc lập; hardlink nằm ngoài kế hoạch bị loại khỏi `bytes_reclaimable_on_purge` | **PASS** | `action::plan::tests::s04_ac_02_and_03_plan_does_not_modify_disk_and_matches_metrics` |
| `S04-AC-04` | `execute` từ chối băm sai (`E-QUA-004`), kế hoạch hết hạn 10 phút hoặc lạ (`E-QUA-005`), thiếu xác nhận `confirm` | **PASS** | `action::execute::tests::s04_ac_04_and_08_execute_validates_confirm_and_handles_locked_files` |
| `S04-AC-05` | Chuyển cây mẫu vào kho rồi `undo`: cây khôi phục bảo toàn cấu trúc, nội dung và thời gian sửa đổi | **PASS** | `action::undo::tests::s04_ac_05_and_07_undo_restores_cleanly_and_handles_occupied_destination` |
| `S04-AC-06` | Giả lập chết tiến trình tại từng điểm của `execute`: `recover()` đưa về trạng thái nhất quán, không mất tệp | **PASS** | `action::recover::tests::s04_ac_06_fault_injection_recover_reconciles_interrupted_batches` |
| `S04-AC-07` | `undo` khi đích bị chiếm: không ghi đè, đổi tên có hậu tố `(khôi phục)`, ghi nhận `E-QUA-007`; tự tạo lại cha bị xóa | **PASS** | `action::undo::tests::s04_ac_05_and_07_undo_restores_cleanly_and_handles_occupied_destination` |
| `S04-AC-08` | Tệp bị khóa: mục nhận trạng thái `failed` (`E-QUA-008`), lô tiếp tục chạy, không bị treo | **PASS** | `action::execute::tests::s04_ac_04_and_08_execute_validates_confirm_and_handles_locked_files` |
| `S04-AC-09` | `purge` cần xác nhận rõ ràng; từ chối đường dẫn ngoài kho (`E-QUA-006`); giải phóng dung lượng chuẩn xác | **PASS** | `action::purge::tests::s04_ac_09_and_10_purge_requires_confirmation_and_enforces_vault_boundary` |
| `S04-AC-10` | Hàm xóa của `std::fs` chỉ được gọi trong `quarantine::purge` và `appdata`; nơi khác bị cấm tuyệt đối | **PASS** | `clippy.toml` & `cargo xtask check` kiểm soát chặt chẽ |
| `S04-AC-11` | Canary 1 byte kiểm tra Thùng rác trong phiên; ổ không có Thùng rác hoặc vượt hạn mức tự chuyển sang kho; xác minh sau báo `unverified` (`E-QUA-009`) | **PASS** | Thăm dò T02 + test `action::recycle::tests::s04_ac_11_canary_status_caching_and_verification` |
| `S04-AC-12` | Tệp có bit 2 (cloud placeholder) bị bỏ qua; mục trong thư mục OneDrive có cảnh báo `cloud_sync` và đòi xác nhận cao hơn | **PASS** | `action::guard::tests::s04_ac_12_guard_flags_cloud_placeholder_and_onedrive_warning` |
| `S04-AC-13` | Màn Lịch sử & Khôi phục hiện tab Kho cách ly, cho phép hoàn tác và xóa vĩnh viễn; chức năng cũ không đổi; app build chạy tốt | **PASS** | Tauri commands + `src/App.tsx` + test `s04_ac_13_action_commands_and_backend_contracts` |
| `S04-AC-14` | Kho tạo với quyền hạn chế (`icacls` SYSTEM + Administrators), thuộc tính ẩn + hệ thống, ghi nhận `acl_hardened` | **PASS** | `action::vault::tests::s04_ac_14_vault_hardening_and_attributes` |

---

## 4. Kết quả Đo đạc & Nghiệm thu Thực tế Máy Thật (S04-T02 & T09)

### 4.1. Thăm dò Thùng rác trên máy thật (S04-T02)
- Đã chạy probe thực nghiệm `tools/probe/probe_recycle_bin.ps1` trên máy Windows 11 thực tế (ghi nhận tại `docs/05-reports/S04-probe.md`).
- **Phát hiện quan trọng:** Windows API `SHFileOperationW` với cờ `FOF_ALLOWUNDO` khi chạy im lặng (`FOF_SILENT | FOF_NOCONFIRMATION`) có thể tự ý xóa vĩnh viễn không qua Thùng rác nếu tệp vượt quá hạn mức BitBucket của ổ.
- **Biện pháp đã áp dụng:**
  - Thiết lập trần an toàn `recycle_cap_bytes = 512 MiB`. Bất kỳ mục nào vượt quá ngưỡng này đều được Action Engine tự động chuyển hướng sang Kho cách ly (`vault`).
  - Sử dụng cơ chế Canary 1 byte để kiểm tra tính năng Thùng rác của từng volume trong phiên.
  - Tiến hành bước xác minh sau đối chiếu (`unverified`, `E-QUA-009`) để đảm bảo không có tệp nào bị mất dấu vết.

### 4.2. Giao diện Kho cách ly & Hoàn tác (S04-T08 & T09)
- Giao diện tab «🛡️ Kho Cách Ly ($MyOffice.Quarantine)» trong màn «Lịch sử & Khôi phục» hoạt động trơn tru:
  - Liệt kê đầy đủ các lô cách ly với mã lô, thời gian tạo, tổng số tệp, dung lượng giải phóng, trạng thái (`Đang mở`, `Đã khôi phục`, `Đã xóa vĩnh viễn`).
  - Nút «Hoàn Tác» gọi lệnh `action_undo`, đưa tệp về vị trí cũ an toàn mà không làm gián đoạn hệ thống.
  - Nút «Xóa Vĩnh Viễn» mở hộp thoại xác nhận số byte giải phóng, bảo đảm người dùng luôn có quyền kiểm soát tối cao trước khi dữ liệu bị xóa khỏi ổ đĩa.

---

## 5. Kết luận & Chuyển giao sang S05

1. **Thành tựu bước S04:**
   - Hoàn thành trọn vẹn 10 nhiệm vụ con `S04-T01` đến `S04-T10` đúng theo Spec S04-v1 đã đóng băng và các quyết định kiến trúc tại [ADR-005](file:///d:/SEMAS/myoffice/docs/01-decisions/ADR-005-action-engine.md).
   - Thiết lập tầng Action Engine thống nhất, đóng vai trò là "cửa ngõ duy nhất" cho mọi hành động dọn dẹp trong toàn bộ ứng dụng MyOffice.
   - Giữ vững tuyệt đối 2 Bất biến an toàn cốt lõi: Mọi thao tác xóa đều có kế hoạch chạy thử (`dry-run`) và có thể hoàn tác (`undo`), ngoại trừ lệnh xóa vĩnh viễn trong kho cách ly được xác nhận bởi người dùng.
   - Toàn bộ 61 bài kiểm thử tự động, clippy không cảnh báo, và kiểm thử biên dịch giao diện đều đạt **100% PASS**.

2. **Sẵn sàng bước S05:**
   - Hoàn tất cổng kiểm soát G4, sẵn sàng mở bước **S05 (Scanner quy tắc, phân loại rác và kết nối Action Engine)**.
