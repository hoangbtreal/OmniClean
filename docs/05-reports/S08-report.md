# Báo Cáo Tổng Kết Bước S08 — Ứng Dụng Khởi Động An Toàn và Dịch Vụ Chỉ-Đọc

- **Dự án:** `MyOffice OmniCleaner`
- **Bước thực thi:** `S08 — Ứng dụng khởi động an toàn và dịch vụ chỉ-đọc (startup)` (Chế độ ĐẦY ĐỦ · G1 đến G5)
- **Ngày hoàn tất:** 2026-11-19
- **Nhánh Git:** `step/S08-startup`
- **Tình trạng:** **HOÀN THÀNH (DONE)**

---

## 1. Mục tiêu Cốt lõi & Kiến trúc Đạt được

Bước S08 giải quyết bài toán tối ưu hóa thời gian khởi động hệ thống Windows và giám sát các thành phần tự chạy một cách an toàn tuyệt đối, tuân thủ nghiêm ngặt các rào chắn kỹ thuật tại [ADR-010](file:///D:/SEMAS/myoffice/docs/01-decisions/ADR-010-startup-and-services.md):

1. **Tuyệt đối không xóa giá trị trong các khóa `Run` (Bảo toàn 100% nguyên bản):**
   - Các công cụ dọn dẹp truyền thống thường xóa thẳng registry entry trong `Run`, dẫn đến việc người dùng mất vĩnh viễn đường dẫn và tham số dòng lệnh khởi động nếu muốn khôi phục.
   - S08 tuân thủ cơ chế chuẩn của Windows Task Manager: **giữ nguyên vẹn 100% giá trị trong khóa `Run`**, chỉ điều khiển trạng thái bật/tắt thông qua khóa `StartupApproved` (`StartupApproved\Run`, `StartupApproved\Run32`, `StartupApproved\StartupFolder` ở `HKCU`).

2. **Cấu trúc nhị phân 12-byte của `StartupApproved`:**
   - Byte 0..3: DWORD (Little-Endian) = `0x00000002` hoặc `0x00000006` (Đang bật / Enabled), `0x00000003` (Đã tắt / Disabled).
   - Byte 4..11: 8 byte `FILETIME` ghi nhận thời điểm tắt (chỉ số mili-giây từ 1601-01-01).
   - Nếu DWORD mang giá trị khác (ví dụ trạng thái quản trị GPO), hệ thống gắn nhãn `Unknown` và khóa cứng `can_toggle = false` để phòng ngừa rủi ro sai lệch quyền quản trị.

3. **Thư viện tri thức an toàn (Startup Knowledge Base) & Rào chắn `keep`:**
   - Cơ sở tri thức `startup-kb.json` hạt giống (18 quy tắc) phân loại các mục theo 4 mức độ: `safe` (an toàn để tắt), `keep` (hệ thống/bảo mật, bắt buộc giữ), `review` (cân nhắc theo nhu cầu), `unknown` (chưa rõ).
   - **Bất biến an toàn:** Hệ thống kiên quyết chặn đứng mọi hành vi tắt mục mang nhãn `keep` (ví dụ Windows Security Health Systray, âm thanh, card đồ họa hệ thống), trả về mã lỗi bảo vệ `E-STU-001`.
   - Trên giao diện UI, tuyệt đối không chọn sẵn (pre-select) bất kỳ mục nào không mang nhãn `safe`.

4. **Zero Mutation đối với Dịch vụ (Services) & Tác vụ lập lịch (Tasks):**
   - 100% Chế độ Chỉ-đọc (Read-only monitoring). Không bao giờ có logic sửa đổi, dừng, khởi động lại, hay xóa dịch vụ hoặc tác vụ (`ChangeServiceConfig`, `ControlService`, `DeleteService`).
   - Kiểm toán an toàn tĩnh tự động (`xtask::safety::audit_startup_safety`) quét toàn bộ codebase đảm bảo không tồn tại bất kỳ API làm biến đổi dịch vụ (AC-09).

5. **Zero Elevation (Quyền hạn tối thiểu):**
   - Toàn bộ tính năng khởi động, dịch vụ và tác vụ lập lịch đều thực thi 100% ở quyền người dùng thông thường (Standard User), không bao giờ kích hoạt hộp thoại UAC hay yêu cầu Administrator.

6. **Lịch sử thao tác Write-Ahead & Hoàn tác tức thì:**
   - Mọi thao tác bật/tắt đều được lưu vào `startup-history.json` trước khi thực hiện thông qua cơ chế ghi nguyên tử (atomic rename swap). Người dùng có thể hoàn tác ngay lập tức với nút Hoàn tác trên giao diện.

---

## 2. Nhật ký Công việc từ T01 đến T10

| Mã nhiệm vụ | Tên nhiệm vụ | Commit | Tình trạng |
|---|---|---|:---:|
| `S08-T01` | ADR-010, mã lỗi `E-STU-*`, hợp đồng JSON schemas, kích hoạt `Win32_System_Services` | `15fc473` | **XONG** |
| `S08-T02` | Thăm dò máy thật `probe_startup.ps1`, xuất `S08-probe.json` và `S08-pc-chinh.md` | `7f447e0` | **XONG** |
| `S08-T03` | Codec nhị phân `StartupApproved`, `RegistryProvider` trait, đọc 5 nguồn khởi động | `e5de0cb` | **XONG** |
| `S08-T04` | Thư viện tri thức `startup-kb.json` (18 hạt giống), rào chắn chặn tắt `keep` &rarr; `E-STU-001` | `d8ec1e7` | **XONG** |
| `S08-T05` | Bộ thực thi `startup_set_enabled`, kiểm tra đối chiếu `expected_state`, lịch sử `startup-history.json` | `028f118` | **XONG** |
| `S08-T06` | Dịch vụ chỉ-đọc `services.rs` qua Windows SCM và fallback Registry, phân loại Microsoft | `09d40a8` | **XONG** |
| `S08-T07` | Tác vụ lập lịch chỉ-đọc `tasks.rs` qua `schtasks.exe /query /fo CSV /v` | `7e9f13f` | **XONG** |
| `S08-T08` | 6 Tauri commands, UI Fluent V2 phân 3 tab, kiểm toán an toàn `xtask`, build frontend | `2d3d057` | **XONG** |
| `S08-T09` | Thử nghiệm máy thật trên dummy key `MyOfficeTestDummy` qua `verify_startup_dummy.ps1` | `7458f87` | **XONG** |
| `S08-T10` | Báo cáo tổng kết S08, cập nhật `docs/STATE.md`, kiểm tra toàn diện `cargo xtask check` | *(commit này)* | **XONG** |

---

## 3. Nghiệm thu Toàn diện 14 Tiêu chí Chấp thuận (S08-AC-01 .. S08-AC-14)

| Tiêu chí | Mô tả nghiệm thu | Kết quả | Bằng chứng kiểm chứng |
|:---:|---|:---:|---|
| **S08-AC-01** | Liệt kê đầy đủ 5 nguồn khởi động (HKCU Run, HKLM Run, HKCU Run32, HKLM Run32, StartupFolder); đọc đúng tên, lệnh, trạng thái | **PASS** | `test_startup_list_sources`, `test_startup_list_smoke_ac01` trong `crates/storage-core/src/startup/list.rs` |
| **S08-AC-02** | Giải mã dữ liệu nhị phân `StartupApproved` 12 byte (DWORD 2/6 = enabled, DWORD 3 = disabled, DWORD khác = unknown & `can_toggle=false`) | **PASS** | `test_decode_startup_approved_all_cases`, `test_encode_startup_approved_disabled_and_enabled` trong `decode.rs` |
| **S08-AC-03** | Thư viện tri thức phân loại 4 mức (`safe`, `keep`, `review`, `unknown`), so khớp theo target path, file name, entry name | **PASS** | `test_kb_classification` trong `crates/storage-core/src/startup/kb.rs` |
| **S08-AC-04** | Cấm tắt mục `keep` — trả về lỗi `E-STU-001` kèm giải thích an toàn | **PASS** | `test_kb_blocks_keep_items` trong `kb.rs`, `test_startup_set_enabled_and_undo_flow` trong `execute.rs` |
| **S08-AC-05** | Tắt mục khởi động chỉ ghi vào `StartupApproved` (DWORD=3 + 8-byte FILETIME), tuyệt đối không xóa/sửa giá trị trong `Run` | **PASS** | Thử nghiệm máy thật T09 xác nhận: khóa HKCU Run `MyOfficeTestDummy` nguyên vẹn 100% giá trị lệnh |
| **S08-AC-06** | Bật lại mục khởi động ghi DWORD=2 (hoặc xóa cờ khỏi `StartupApproved` nếu trước đó chưa có cờ) | **PASS** | `test_startup_set_enabled_and_undo_flow` trong `execute.rs`, bước [4/5] thử nghiệm máy thật T09 |
| **S08-AC-07** | Lưu lịch sử thao tác vào `startup-history.json` (ghi nguyên tử atomic swap), cho phép hoàn tác chính xác | **PASS** | `test_history_save_and_load` trong `crates/storage-core/src/startup/history.rs` |
| **S08-AC-08** | Thao tác tắt được Windows nhận diện chính xác (Task Manager hiển thị Disabled) | **PASS** | Bước [3/5] thử nghiệm máy thật T09: Windows nhận diện chuỗi 12-byte DWORD 3 chính xác |
| **S08-AC-09** | Dịch vụ Windows chỉ-đọc 100% (Zero Mutation), không sửa đổi / dừng / xóa | **PASS** | `safety::tests::s08_startup_safety_audit` quét AST mã nguồn xác nhận 0 hàm biến đổi dịch vụ |
| **S08-AC-10** | Tác vụ lập lịch chỉ-đọc 100% qua `schtasks /query /fo CSV /v` | **PASS** | `test_parse_schtasks_csv` và `test_tasks_list_smoke` trong `crates/storage-core/src/startup/tasks.rs` |
| **S08-AC-11** | Thử nghiệm hoàn tác trên máy thật với dummy key thành công 100%, dọn dẹp sạch sau test | **PASS** | Script `verify_startup_dummy.ps1` chạy trên máy thật, xác nhận hoàn tác và dọn sạch dummy key 100% |
| **S08-AC-12** | Zero Elevation: toàn bộ tính năng chạy ở quyền người dùng thông thường, không yêu cầu Admin | **PASS** | Không sử dụng manifest requireAdministrator, `OpenSCManagerW` mở quyền đọc `SC_MANAGER_ENUMERATE_SERVICE`, fallback Registry khi cần |
| **S08-AC-13** | UI Fluent V2 phân 3 tab (Khởi động / Dịch vụ / Tác vụ), hiển thị badge phân loại, lý do KB, nút toggle, hoàn tác tức thì; chỉ chọn sẵn mục `safe` | **PASS** | `src/App.tsx` (giao diện tab `startup`, các bảng lọc, nút hoàn tác, modal chi tiết dịch vụ/tác vụ); `npm run build` thành công |
| **S08-AC-14** | Bộ kiểm thử đơn vị & tích hợp kiểm chứng đầy đủ 100% các luồng logic và bất biến an toàn | **PASS** | 89 tests trong `storage-core`, 14 tests trong `xtask` PASS 100% |

---

## 4. Dữ liệu Khảo sát Thực tế trên Máy pc-chinh

Dựa trên kết quả khảo sát thực tế tại [S08-pc-chinh.md](file:///D:/SEMAS/myoffice/docs/05-reports/S08-pc-chinh.md) và [S08-probe.json](file:///D:/SEMAS/myoffice/docs/05-reports/S08-probe.json):
- **Ứng dụng khởi động:** Phát hiện **12 mục khởi động** từ 4 nguồn:
  - `HKCU Run` (7 mục): Microsoft Edge AutoLaunch, Steam, Update (Discord), Spotify, OneDrive, v.v.
  - `HKLM Run` (1 mục): SecurityHealth (Windows Security Systray - được hệ thống bảo vệ ở mức `keep`).
  - `HKCU Run32` (1 mục): Zalo.
  - `HKCU StartupFolder` (3 mục): Shortcut Zalo, Send to OneNote, v.v.
- **Dịch vụ hệ thống:** Phát hiện **295 dịch vụ**:
  - 165 dịch vụ đang chạy (`Running`), 130 dịch vụ đang dừng (`Stopped`).
  - 236 dịch vụ cốt lõi của Microsoft, 59 dịch vụ bên thứ ba (Docker, Steam, Google, v.v.).
- **Tác vụ lập lịch:** Phát hiện **402 tác vụ hệ thống**:
  - 73 tác vụ có trigger kích hoạt lúc Đăng nhập (Logon) hoặc Khởi động máy (Boot).

---

## 5. Kết luận

Bước **S08 — Ứng dụng khởi động an toàn và dịch vụ chỉ-đọc** đã hoàn thành 100% kế hoạch và các mục tiêu kiến trúc. Hệ thống mang lại khả năng quản lý ứng dụng tự chạy tin cậy, an toàn, có thể hoàn tác ngay lập tức mà không bao giờ làm hỏng cấu hình hệ điều hành Windows của người dùng.
