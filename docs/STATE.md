# STATE — cập nhật lần cuối: 2026-12-01

## Takeover sync — TASK-20260829-OMNICLEANER-TAKEOVER-02
- Project owner/runtime target: `D:\SEMAS\omnicleaner`.
- Đã đối chiếu với MyOffice sau separation: không phát hiện source/spec/contract OmniCleaner còn thiếu cần copy từ MyOffice.
- MyOffice chỉ còn boundary/integration references; không dùng làm source of truth cho OmniCleaner.
- Prompt tiếp quản ThinkRail: `.thinkrail/context/TASK-20260829-OMNICLEANER-TAKEOVER-02.md`.
- Baseline 2026-12-01: `cargo metadata --no-deps` PASS; `cargo fmt --all -- --check` PASS; `npm run build` PASS.
- Lần chạy lại sau khi đóng Edge: `cargo xtask check` hoàn tất với các active checks PASS; 147 storage-core tests, 5 elevated-helper tests, 4 WSL E2E tests và 21 xtask tests PASS, 1 test symlink bị ignore do quyền môi trường. Hai bước diff/spec và STATE merge bị SKIPPED vì chưa có spec đóng băng.
- Clippy remediation 2026-12-01: `cargo clippy -p storage-core -p elevated-helper -p xtask --all-targets -- -D warnings` PASS; đã xử lý mechanical lint, startup Mutex/SCM errors, orphan deletion boundary, sandbox cleanup và WSL E2E fixture errors.
- Boundary audit không phát hiện source/build tree OmniCleaner cần copy từ MyOffice. Residual `MyOffice` được giữ nguyên vì thuộc historical/spec, test fixture, storage-path hoặc integration/license context; chưa có Change Request cho việc đổi identity/contract.
- Artifact untracked `nul` đã được Human Owner phê duyệt và xóa; không còn là blocker workspace. `cargo xtask check` đã đạt active checks; hai bước spec/diff và STATE merge vẫn SKIPPED vì chưa có spec đóng băng.

## Bước hiện tại
- Bước vừa hoàn tất: **S11 (Gỡ cài đặt sâu — Deep Uninstaller: điều phối trình gỡ gốc, dọn tàn dư tệp qua S04)** (hoàn tất toàn bộ `S11-T01`..`S11-T09`, báo cáo `docs/05-reports/S11-report.md` và `docs/05-reports/S11-probe.md`, kiểm toán tĩnh `S11-AC-05` & `S11-AC-10` qua `cargo xtask check` đạt 100%).
- Chủ khóa (owner): Antigravity (Gemini)   Khóa (lock): có

## Đã hoàn thành (qua G5 / G4 bước Gọn)
- B0 — Bộ tệp nền (hoàn thành bản local; Bùi xác nhận khất `B0-AC-02` GitHub CI tới khi push lên GitHub)
- S00 — Baseline và đo lường (Bùi duyệt G4/G5 ngày 2026-11-11; báo cáo `docs/05-reports/S00-baseline-pc-chinh.md`)
- S01 — Storage Core & Index SQLite cục bộ (hoàn thành code `S01-T01`..`S01-T07`; báo cáo `docs/05-reports/S01-pc-chinh.md`; đã merge `step/S01-storage-core` → `main`)
- S02 — MFT + USN Journal qua Helper quyền cao (hoàn thành code `S02-T01`..`S02-T07`; crate `elevated-helper`, `MftSource`, migration DB v2; báo cáo `docs/05-reports/S02-pc-chinh.md`)
- S03 — Helper thường trú, USN Journal và cập nhật theo thay đổi (hoàn tất `S03-T01`..`S03-T10`; IPC Named Pipe, daemon thường trú, USN delta engine, Schema v3; báo cáo `docs/05-reports/S03-pc-chinh.md`)
- S04 — Kho cách ly, hoàn tác, chạy thử và hàng rào an toàn (hoàn tất `S04-T01`..`S04-T10`; Action Engine duy nhất với `plan`, `execute`, `undo`, `purge`, `recover`, `recycle`; Write-Ahead Manifest `manifest.json`; báo cáo `docs/05-reports/S04-pc-chinh.md`)
- S05 — Băm ba tầng và dọn tệp trùng an toàn (hoàn tất `S05-T01`..`S05-T10` ngày 2026-11-16; quy trình lọc 3 tầng Tầng 0 SQL -> Tầng 1 3 mẫu 16 KiB xxh3 -> Tầng 2 BLAKE3 toàn tệp; SQLite `hash_cache` trong `vol_<id>.hash.db`; gộp Hardlink FileId; quy tắc chọn bản giữ lại tất định R1-R4; bảo vệ `E-DUP-001`; kết nối S04 với `preconditions`; điều tiết I/O, cổng ước tính 2 GiB `dup://estimate` và hủy quét < 2s; giao diện tab Tệp trùng lặp phân trang; 78 bài test PASS 100%; báo cáo `docs/05-reports/S05-report.md` và `docs/05-reports/S05-pc-chinh.md`)
- S06 — Dọn rác lập trình — thư mục build và phụ thuộc của dự án cũ (hoàn tất `S06-T01`..`S06-T09` ngày 2026-11-18; bảng nhận diện 10 hệ sinh thái Node, Rust, Python, .NET, Maven, Gradle, Flutter...; bắt buộc tệp đánh dấu marker file; điều kiện đặc thù `pyvenv.cfg` và `.gitignore` cho dist; độ cũ tệp nguồn + `.git/logs/HEAD`; an toàn Git `GIT_OPTIONAL_LOCKS=0`, timeout 20s, concurrency max 2, hash `.git/index` bảo toàn 100%; lọc outermost và monorepo; kết nối S04 `BatchKind::Devclean` với chính sách `vault` và đổi tên tức thì; `purge` an toàn junction; giao diện V2; 14/14 AC PASS; báo cáo `docs/05-reports/S06-report.md` và `docs/05-reports/S06-pc-chinh.md`)
- S07 — Thu gọn đĩa ảo WSL2 an toàn (hoàn tất `S07-T01`..`S07-T10` ngày 2026-11-18; cấm tuyệt đối `--allow-unsafe` và sparse tự co giãn; helper riêng biệt `--mode wsl-compact` không nhận path từ app; tự tra cứu Registry theo GUID; kiểm tra chữ ký `vhdxfile` 8 byte trước và sau; diskpart qua stdin có detach bảo đảm; bảo vệ Docker Desktop không render nút thu gọn; bộ giải mã kép UTF-16LE / UTF-8; giao diện Fluent UI V2 cờ `wsl_compact_v2` bật mặc định, xem trước 4 cảnh báo đỏ; 14/14 AC PASS; báo cáo `docs/05-reports/S07-report.md` và `docs/05-reports/S07-pc-chinh.md`)
- S08 — Ứng dụng khởi động an toàn và dịch vụ chỉ-đọc (hoàn tất `S08-T01`..`S08-T10` ngày 2026-11-19; cấm xóa giá trị trong khóa `Run`; tắt qua `StartupApproved` 12-byte DWORD 3 + FILETIME giữ nguyên vẹn 100% Run; KB 18 hạt giống chặn tắt mục `keep` `E-STU-001`; dịch vụ và tác vụ lập lịch chỉ-đọc 100% Zero Mutation; Zero Elevation quyền người dùng thường; hoàn tác ghi-trước `startup-history.json`; kiểm toán tĩnh `xtask` bảo đảm 0 API biến đổi dịch vụ; giao diện Fluent UI V2 3 tab; 14/14 AC PASS; báo cáo `docs/05-reports/S08-report.md` và `docs/05-reports/S08-pc-chinh.md`)
- S10 — Dọn bộ nhớ đệm trình duyệt (hoàn tất `S10-T01`..`S10-T09` ngày 2026-11-24; Chrome, Edge, Brave, Firefox; allowlist tường minh; cấm đụng dữ liệu người dùng Cookies, History, Login Data, IndexedDB; kiểm tra tiến trình `running` ToolHelp Windows chặn `E-BRW-001`; phân biệt chính xác loại trừ `msedgewebview2.exe`; tạo kế hoạch S04 Vault `purge_now`; đối chiếu Smart Clean V2; kiểm toán tĩnh `xtask` xanh 100%; 12/12 AC PASS; báo cáo `docs/05-reports/S10-report.md` và `docs/05-reports/S10-probe.md`)
- S11 — Gỡ cài đặt sâu (hoàn tất ngày 2026-11-25; module `crates/storage-core/src/uninstall/`; đọc 3 nhánh Registry `HKLM 64-bit`, `HKLM 32-bit`, `HKCU`; phân loại `Hidden`/`Blocked`/`Warn`/`Normal`; phân tích lệnh và chặn trình thông dịch script `E-UNI-003`; thực thi duy nhất qua `ShellExecuteExW` không kill tiến trình gỡ; quét tàn dư khớp chính xác tên thư mục và chuyển xóa qua S04 Action Engine Vault; lịch sử nguyên tử `uninstall-history.json`; giao diện V2 dưới cờ `uninstall_v2`; kiểm toán tĩnh `xtask` xanh 100%; báo cáo `docs/05-reports/S11-report.md` và `docs/05-reports/S11-probe.md`)

## Số liệu S08 mới nhất (`pc-chinh`, `2026-11-19`, nhánh `step/S08-startup`)
- `Kiểm thử tự động`: Toàn bộ test suite trong `storage-core` (89 tests), `elevated-helper` (5 tests), `omnicleaner` (9 tests), và `xtask` (14 tests) PASS 100%. `npm run build` thành công trong 1.52s.
- `Khởi động (Startup)`: 12 mục được quét từ 4 nguồn (`HKCU Run`, `HKLM Run`, `HKCU Run32`, `HKCU StartupFolder`). Nhận diện và bảo vệ mục `keep` (SecurityHealth) thành công.
- `Dịch vụ (Services)`: 295 dịch vụ (165 đang chạy, 130 đã dừng; 236 Microsoft, 59 3rd-party). Phân loại chính xác, 100% chỉ-đọc.
- `Tác vụ lập lịch (Tasks)`: 402 tác vụ (73 tác vụ kích hoạt lúc Logon/Boot). 100% chỉ-đọc qua `schtasks.exe`.
- `Thử nghiệm máy thật T09`: Tạo dummy key `MyOfficeTestDummy` trong `HKCU Run`, mô phỏng tắt qua `StartupApproved`, xác nhận Task Manager và giá trị nhị phân, hoàn tác khôi phục và dọn sạch dummy key 100%.
- `Kiểm toán tĩnh an toàn`: `xtask::safety::audit_startup_safety` quét toàn bộ codebase xác nhận 0 hàm biến đổi dịch vụ (`ChangeServiceConfig`, `ControlService`, `DeleteService`).

## Contract hiện hành
- `docs/01-decisions/ADR-010-startup-and-services.md` — Quyết định kiến trúc Ứng dụng khởi động qua StartupApproved và Dịch vụ chỉ-đọc
- `docs/01-decisions/ADR-009-wsl-compact.md` — Quyết định kiến trúc Thu gọn đĩa ảo WSL2 qua Helper cô lập và loại trừ Sparse rủi ro
- `docs/01-decisions/ADR-008-devclean.md` — Quyết định kiến trúc Dọn rác lập trình, nhận diện marker files và an toàn Git
- `docs/01-decisions/ADR-007-dedupe.md` — Quyết định kiến trúc Băm ba tầng, nhận diện Hardlink và dọn tệp trùng lặp an toàn
- `docs/01-decisions/ADR-005-action-engine.md` — Quyết định kiến trúc tầng Action Engine duy nhất cho toàn bộ sản phẩm
- `docs/03-contracts/error-codes.md` — Bổ sung mã lỗi `E-STU-001` .. `E-STU-005`
- `docs/03-contracts/tauri-commands.md` — Bổ sung 6 Tauri commands `startup_*`, `services_list`, `tasks_list`
- `docs/03-contracts/schemas/startup.json` — Hợp đồng cấu trúc dữ liệu ứng dụng khởi động và lịch sử
- `docs/03-contracts/schemas/services.json` — Hợp đồng cấu trúc dữ liệu dịch vụ và tác vụ lập lịch

## Nợ kỹ thuật / Bước tiếp theo
- Chuẩn bị nghiệm thu G4/G5 cho bước S08 và merge `step/S08-startup` vào nhánh chính.
