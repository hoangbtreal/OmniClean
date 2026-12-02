# Spec S08 — Ứng dụng khởi động an toàn và dịch vụ chỉ-đọc

Phiên bản 1 · Trạng thái: **Draft** · 19/11/2026 · Chế độ quy trình: **ĐẦY ĐỦ** (G1 đến G5, vì thay đổi registry hệ thống)

**Điều kiện đóng băng (G2):** B0, S00 đã qua G5; `B0-survey.md` cho biết app có màn Startup nào chưa và nơi đặt mục menu mới. Không phụ thuộc S01 đến S07. **Không có việc cần Bùi quyết định:** các lựa chọn ở mục 5 là giả định đã chọn, không đồng ý mục nào thì gạch bỏ.

**Thay đổi so với kế hoạch gốc:** bản gốc gộp «Startup/Services» và «tệp trùng nhiều ổ». Tôi **tách tệp trùng nhiều ổ thành S05b** vì quá lớn, và S08 chỉ làm phần khởi động. Dịch vụ và tác vụ lập lịch chỉ **liệt kê, không sửa** (lý do ở mục 5).

```
---
id: S08
version: 1
status: draft
depends_on: [B0, S00]
mode: full
acceptance: [S08-AC-01, S08-AC-02, S08-AC-03, S08-AC-04, S08-AC-05, S08-AC-06, S08-AC-07, S08-AC-08, S08-AC-09, S08-AC-10, S08-AC-11, S08-AC-12, S08-AC-13, S08-AC-14]
files_allowed:
  - crates/storage-core/**
  - xtask/src/**
  - tools/fixtures/**
  - Cargo.toml (gốc: chỉ thêm tính năng của crate windows đã duyệt)
  - docs/01-decisions/ADR-010-startup.md
  - docs/03-contracts/startup-history-schema.md
  - docs/03-contracts/startup-kb-schema.md
  - docs/03-contracts/tauri-commands.md
  - docs/03-contracts/error-codes.md
  - docs/05-reports/S08-*
  - <tệp Tauri đăng ký lệnh, điền từ B0-survey>
  - <tệp giao diện: màn Ứng dụng khởi động và màn Lịch sử & Khôi phục, điền từ B0-survey>
files_forbidden:
  - crates/elevated-helper/**
  - mọi tệp khác của code hiện có
invariants: [5, 7, 8]
---
```

## 2. Mục tiêu

Giúp người dùng tắt các ứng dụng tự chạy khi đăng nhập Windows mà **không xóa gì và hoàn tác được**, kèm giải thích bằng tiếng Việt bình dân (ứng dụng này là gì, tắt thì mất gì). Đồng thời cho xem danh sách dịch vụ và tác vụ lập lịch để người dùng hiểu máy đang chạy ngầm những gì.

## 3. Phạm vi

**Làm:**

- Liệt kê mục khởi động từ `Run` (HKCU, HKLM, `Wow6432Node`) và thư mục Startup (của người dùng và chung).
- Bật hoặc tắt từng mục bằng cách ghi cờ **StartupApproved**, đúng cơ chế mà Trình quản lý tác vụ dùng.
- Bảng tri thức nhúng sẵn để giải thích và khuyến nghị.
- Lịch sử thay đổi và hoàn tác.
- Dịch vụ: liệt kê chỉ-đọc. Tác vụ lập lịch có trigger đăng nhập hoặc khởi động: liệt kê chỉ-đọc (có thể cắt nếu quá tải, xem T07).

**Không làm:** xóa mục khỏi `Run`; sửa, tắt hay đổi kiểu khởi động của **dịch vụ**; tắt tác vụ lập lịch; chạm các vị trí bền vững khác (`Winlogon`, `AppInit_DLLs`, driver, dịch vụ); khởi động ứng dụng MSIX/UWP (chỉ nhận biết nếu dễ); tạo điểm khôi phục hệ thống; yêu cầu quyền Admin.

## 4. Phụ thuộc

Crate `windows` đã duyệt ở S02, thêm các tính năng: đọc/ghi registry, liệt kê dịch vụ (SCM), lập lịch tác vụ (COM), đọc thông tin phiên bản tệp. Chốt danh sách tính năng chính xác ở G3. Không thêm crate mới.

## 5. Thiết kế và quyết định (ghi vào ADR-010)

| Quyết định | Lý do |
| --- | --- |
| **Tắt bằng StartupApproved, không xóa mục `Run`** | Đây là cách Trình quản lý tác vụ làm: mục vẫn còn, chỉ gắn cờ tắt; bật lại tức thì (nguồn tra bên dưới) |
| Giá trị StartupApproved dài 12 byte: DWORD đầu `0x02` hoặc `0x06` là bật; `0x03` là tắt và 8 byte sau là FILETIME lúc tắt | Theo mô tả của cộng đồng pháp y và hướng dẫn PowerShell; xác minh ở T02 |
| Khóa dùng: `StartupApproved/Run`, `Run32` (HKLM, mục 32-bit), `StartupFolder` | Khớp các khóa thực tế Windows dùng |
| Mục nằm ở HKLM: ghi cờ vào **HKCU** (ghi đè theo người dùng) để không cần Admin | **Chưa chắc Windows tôn trọng cờ HKCU cho mục HKLM**; T02 xác minh thật. Nếu không đúng thì mục HKLM chỉ-đọc ở S08 |
| **Không dùng Restore Point** | Chỉ phục hồi registry hệ thống, không phục hồi tệp cá nhân; thường tắt sẵn; cần Admin. Thay bằng lịch sử thay đổi riêng, hoàn tác từng mục |
| **Dịch vụ chỉ-đọc ở S08** | Đổi kiểu khởi động dịch vụ cần Admin và rủi ro làm hỏng tính năng Windows hoặc driver; giá trị trên Windows hiện đại thấp. Có thể làm sau nếu cần |
| `keep` trong bảng tri thức: **chặn tắt** (E-STU-001) | Bảo mật, âm thanh, bộ gõ, GPU: tắt nhầm gây phiền toái lớn |
| Mục không có trong bảng tri thức: `unknown`, **không chọn sẵn** | Không đoán |
| Không đo «mức ảnh hưởng khởi động» thật | Trình quản lý tác vụ tính từ dữ liệu hiệu năng mà app không lấy dễ dàng; chỉ dùng mức do bảng tri thức khai báo (`low`, `medium`, `high`, `unknown`) |

**Bảng tri thức (hạt giống, chỉ để định dạng và khởi đầu; mở rộng và cập nhật ở S09).** Khớp theo **tên tệp thực thi**, không phân biệt hoa thường:

| Tệp thực thi | Mô tả ngắn | Khuyến nghị |
| --- | --- | --- |
| `spotify.exe` | Ứng dụng nghe nhạc Spotify | `safe`: tắt thì Spotify không tự mở, vẫn mở thủ công |
| `discord.exe` | Ứng dụng chat Discord | `safe` |
| `steam.exe` | Nền tảng game Steam | `safe` |
| `epicgameslauncher.exe` | Trình khởi chạy Epic Games | `safe` |
| `skype.exe` | Skype | `safe` |
| `onedrive.exe` | Đồng bộ OneDrive | `tradeoff`: tắt thì ngừng đồng bộ tự động |
| `dropbox.exe` | Đồng bộ Dropbox | `tradeoff` |
| `googledrivefs.exe` | Đồng bộ Google Drive | `tradeoff` |
| `teams.exe`, `ms-teams.exe` | Microsoft Teams | `tradeoff`: không nhận thông báo khi chưa mở |
| `zoom.exe` | Zoom | `tradeoff` |
| `jusched.exe` | Cập nhật Java | `tradeoff`: cập nhật bảo mật Java chậm hơn |
| `ituneshelper.exe` | Hỗ trợ iTunes nhận thiết bị Apple | `tradeoff` |
| `securityhealthsystray.exe` | Biểu tượng Bảo mật Windows | `keep` |
| `rtkauduservice64.exe` | Dịch vụ âm thanh Realtek | `keep` |
| `ctfmon.exe` | Bộ gõ và ngôn ngữ | `keep` |

Định dạng `startup-kb.json`: mảng `{exe, title_vi, description_vi, advice, impact, source}`; nhúng vào app lúc biên dịch.

## 6. Contract

### 6.1 API Rust (`storage-core::startup`, đồng bộ)

```
pub fn startup_list() -> Result<Vec<StartupItem>, StartupError>;
pub fn startup_set_enabled(item_id: &str, enabled: bool, expected_state: ItemState) -> Result<StartupChange, StartupError>;
pub fn startup_history(limit: usize) -> Result<Vec<StartupChange>, StartupError>;
pub fn startup_undo(change_id: &str) -> Result<(), StartupError>;
pub fn services_list() -> Result<Vec<ServiceItem>, StartupError>;        // chỉ đọc
pub fn tasks_list() -> Result<Vec<TaskItem>, StartupError>;              // chỉ đọc, có thể cắt
```

`StartupItem`: `id` (băm ổn định của nguồn và tên), `source` (`hkcu_run`, `hklm_run`, `hklm_run32`, `folder_user`, `folder_common`), `name`, `command`, `exe` (tên tệp), `company` (từ thông tin phiên bản tệp, ghi rõ «chưa xác minh chữ ký»), `state` (`enabled`, `disabled`, `unknown`), `file_exists`, `kb` (mô tả, khuyến nghị, mức ảnh hưởng), `can_toggle`, `blocked_reason?`. `ServiceItem`: `name`, `display_name`, `start_type` (`auto`, `auto_delayed`, `manual`, `disabled`), `state`, `binary_path`, `account`, `company`, `is_microsoft`, `description`.

### 6.2 Lịch sử (`docs/03-contracts/startup-history-schema.md`)

Tệp `startup-history.json` trong thư mục dữ liệu của app, ghi nguyên tử (ghi `.tmp` rồi đổi tên), giữ tối đa 1.000 bản ghi gần nhất. Mỗi bản ghi: `change_id`, `at` (i64 giây UTC), `item_id`, `source`, `name`, `registry_key`, `value_name`, `old_bytes` (hex), `new_bytes` (hex), `action` (`disable`, `enable`, `undo`).

### 6.3 Lệnh Tauri

| Lệnh | Tham số | Trả về |
| --- | --- | --- |
| `startup_list` | không | danh sách `StartupItem` |
| `startup_set_enabled` | `item_id`, `enabled`, `expected_state` | `StartupChange` |
| `startup_history` | `limit?` | danh sách thay đổi |
| `startup_undo` | `change_id` | `ok` |
| `services_list` | không | danh sách dịch vụ |
| `tasks_list` | không | danh sách tác vụ |

### 6.4 Mã lỗi

| Mã | Ý nghĩa |
| --- | --- |
| E-STU-001 | Mục được bảng tri thức gắn `keep`, bị chặn tắt |
| E-STU-002 | Không đọc hoặc ghi được registry (thiếu quyền, khóa lạ) |
| E-STU-003 | Trạng thái đã đổi từ lúc hiển thị (`expected_state` không khớp) |
| E-STU-004 | Mục HKLM không tắt được (cờ HKCU không có hiệu lực, chỉ-đọc) |
| E-STU-005 | Không hoàn tác được (mục hoặc khóa không còn) |

## 7. Hành vi

**Liệt kê:** đọc `Run` ở HKCU và HKLM (cả hai góc nhìn 32 và 64 bit), thư mục Startup của người dùng và chung. Với mỗi mục đọc cờ StartupApproved tương ứng (khóa theo nguồn, tên giá trị trùng tên mục; với thư mục Startup, tên giá trị là tên tệp). Không có giá trị StartupApproved thì mục **đang bật**. Cờ lạ (DWORD đầu khác `0x02`, `0x06`, `0x03`) thì trạng thái `unknown`, không cho đổi. Tách tên tệp thực thi khỏi dòng lệnh (có thể có dấu nháy và tham số); lấy `company` từ thông tin phiên bản tệp; kiểm tra tệp còn tồn tại.

**Tắt:** đọc lại giá trị hiện tại, so với `expected_state` (khác: E-STU-003). Mục `keep`: E-STU-001. Ghi 12 byte: `03 00 00 00` và FILETIME hiện tại. Lưu bản ghi lịch sử (byte cũ và mới) **trước** khi ghi; ghi xong xác nhận bằng đọc lại.

**Bật:** ghi `02 00 00 00` và 8 byte không; lịch sử tương tự.

**Hoàn tác:** ghi lại `old_bytes` của bản ghi, hoặc xóa giá trị StartupApproved nếu trước đó chưa có (đây là **xóa giá trị cờ của chính app ghi**, không phải xóa mục `Run`). Mục hay khóa đã mất: E-STU-005.

**Mục HKLM:** ghi vào `HKCU/.../StartupApproved/Run` (hoặc `Run32`) tên giá trị trùng tên mục. Nếu T02 chứng minh cờ này **không** có hiệu lực thì mục HKLM đặt `can_toggle = false`, `blocked_reason = E-STU-004` kèm giải thích.

**Dịch vụ và tác vụ:** liệt kê đủ thông tin và phân loại «Microsoft» hay «bên thứ ba» theo đường dẫn tệp và công ty; hiện chú thích bình dân; **không có hành động nào**.

## 8. Lỗi và trường hợp biên

- Dòng lệnh có dấu nháy, biến môi trường (`%ProgramFiles%`), tham số dài: tách đúng, mở rộng biến trước khi kiểm tra tệp.
- Mục trùng tên ở HKCU và HKLM: hiện hai mục riêng.
- Mục trỏ tệp đã bị xóa (`file_exists = false`): đánh dấu «tệp không còn», cho tắt nhưng **không tự xóa mục**.
- Tên giá trị có ký tự đặc biệt hoặc rất dài: xử lý đúng, không cắt.
- Người dùng khác trên cùng máy: chỉ thay đổi hồ sơ người dùng hiện tại.
- Phần mềm khác ghi lại giá trị `Run` hoặc StartupApproved sau khi app tắt: lần liệt kê sau phản ánh thực tế; lịch sử không giả định.
- Chính sách nhóm khóa registry: ghi lỗi E-STU-002, báo tiếng Việt.
- Windows 11 có thêm mục «Ứng dụng khởi động» cho ứng dụng đóng gói: chưa hỗ trợ, ghi vào backlog.

## 9. An toàn

- **Chỉ ghi vào các khóa StartupApproved cho phép** (HKCU, ba tên khóa ở mục 5); `cargo xtask check` dò mã và chặn mọi lời gọi ghi registry ngoài danh sách này, mọi lời gọi xóa giá trị `Run`, và mọi lời gọi thay đổi dịch vụ (`ChangeServiceConfig`, `ControlService`, `DeleteService`) hay tác vụ.
- Không yêu cầu Admin; app không bao giờ nâng quyền cho S08 (bất biến 5).
- Không bật lại hay tắt hàng loạt mà không có xác nhận; chọn sẵn chỉ cho mục `safe` và người dùng vẫn phải bấm áp dụng.
- Giải thích trung thực: khi bảng tri thức chưa biết mục thì nói «chưa rõ», không phỏng đoán.
- Không gửi dữ liệu danh sách khởi động ra ngoài máy.
- Test ghi registry chỉ chạy với giá trị thử tên `MyOfficeTest...` do script tạo và dọn.

## 10. Hiệu năng (đề xuất, **cần đo**)

| Chỉ số | Mục tiêu đề xuất |
| --- | --- |
| `startup_list` | Dưới 2 giây |
| `services_list` | Dưới 2 giây |
| `tasks_list` | Dưới 5 giây |
| Giao diện | Không giật khi liệt kê |

## 11. Tiêu chí nghiệm thu

| Mã | Tiêu chí | Cách kiểm |
| --- | --- | --- |
| S08-AC-01 | Liệt kê đủ nguồn (HKCU, HKLM, góc nhìn 32 bit, hai thư mục Startup) và trạng thái đúng theo StartupApproved | Unit test với registry giả lập (tầng trừu tượng) |
| S08-AC-02 | Giải mã và ghi 12 byte đúng: `02` và `06` là bật; `03` và FILETIME là tắt; cờ lạ là `unknown` | Unit test |
| S08-AC-03 | Tắt và bật không xóa mục `Run`; trước khi ghi đọc lại và so `expected_state` (E-STU-003) | Test tích hợp trên mục thử |
| S08-AC-04 | Bảng tri thức khớp theo tên tệp thực thi, không phân biệt hoa thường; `keep` bị chặn (E-STU-001); không có trong bảng thì `unknown` và không chọn sẵn | Unit test |
| S08-AC-05 | Mục HKLM: kiểm chứng cờ HKCU có hiệu lực hay không; nếu không thì `can_toggle = false` kèm E-STU-004 | Thăm dò T02 + thủ công trên máy Bùi |
| S08-AC-06 | Mục trỏ tệp đã mất được đánh dấu, không tự xóa | Unit test |
| S08-AC-07 | Mọi thay đổi ghi `startup-history.json` nguyên tử, hiện trong màn Lịch sử & Khôi phục, hoàn tác từng thay đổi đúng | Test tích hợp |
| S08-AC-08 | Mọi thao tác S08 chạy không cần Admin; app chính không chạy Admin | Thủ công |
| S08-AC-09 | Dịch vụ: liệt kê chỉ-đọc đúng kiểu khởi động, trạng thái, đường dẫn, công ty; phân loại Microsoft hay bên thứ ba; không có lời gọi ghi nào | Test + kiểm tra trong `cargo xtask check` |
| S08-AC-10 | Tác vụ lập lịch (nếu làm T07): chỉ-đọc, chỉ tác vụ trigger đăng nhập hoặc khởi động | Test + `cargo xtask check` |
| S08-AC-11 | Không có lời gọi ghi registry ngoài các khóa StartupApproved cho phép; không xóa giá trị `Run` | `cargo xtask check` + thử phá |
| S08-AC-12 | Hiệu năng đạt mục 10 theo số đo trên máy Bùi | Báo cáo + JSON |
| S08-AC-13 | Màn «Ứng dụng khởi động»: danh sách, trạng thái, giải thích tiếng Việt, nút Tắt, Bật, Hoàn tác, cảnh báo mục `keep`; cờ `startup_v2`; app cũ build và chạy | Thủ công + build |
| S08-AC-14 | Khởi động lại thật trên máy Bùi với một mục thử: tắt rồi khởi động lại thì không chạy; bật rồi khởi động lại thì chạy | Thủ công |

Ngoài ra: `cargo xtask check` xanh; không thêm crate ngoài danh sách đã duyệt.

## 12. Kế hoạch test

- **Tầng trừu tượng registry** (`RegistryProvider`): bản thật và bản giả lập trong bộ nhớ; toàn bộ test logic dùng bản giả lập, chạy được trên CI.
- **Mục thử thật:** script tạo giá trị `MyOfficeTestDummy` trong `HKCU Run` trỏ tới một tệp thực thi vô hại, dùng cho AC-03, 05, 14, rồi dọn sạch. **Không bao giờ chạy test ghi trên mục thật của người dùng.**
- **Dữ liệu mẫu:** tệp JSON bảng tri thức hợp lệ và không hợp lệ cho test định dạng.
- **Thủ công trên máy Bùi** (theo S00 mục 14): AC-05, 08, 12, 13, 14.

## 13. Chuyển đổi và tương thích

- Không đổi schema DB. Nếu app đã có tính năng khởi động (theo B0-survey) thì giữ lại, bật bằng cờ `startup_v2`.
- Lịch sử dùng tệp JSON riêng, không đụng DB.

## 14. Câu hỏi mở (không câu nào chặn)

1. Cờ HKCU có làm mục HKLM bị tắt thật không: Antigravity thăm dò ở T02 (ảnh hưởng AC-05).
2. Mục `RunOnce` và các biến thể: ngoài phạm vi; ghi nhận nếu thấy trên máy Bùi.
3. Cách ghi `StartupApproved\StartupFolder` (tên giá trị là tên tệp `.lnk` đầy đủ): xác minh ở T02.
4. Mở rộng bảng tri thức: nguồn nào và quy trình duyệt (S09).
5. Tác vụ lập lịch qua COM có đủ ổn định trên Windows 10 và 11 không: nếu khó, cắt T07.

**Nguồn đã tra (19/11/2026):** [Windows IR: Does «Autostart» really mean «Autostart»?](https://windowsir.blogspot.com/2022/07/does-autostart-really-mean-autostart.html) (giá trị 12 byte, `0x02` và `0x06` là bật, `0x03` là tắt kèm FILETIME, khóa `StartupFolder`); [diễn đàn PowerShell: Enable/Disable Startup Programs in Windows 10](https://forums.powershell.org/t/enable-disable-startup-programs-in-windows-10/8537) (Trình quản lý tác vụ không xóa mục `Run`, chỉ đổi StartupApproved; ví dụ lệnh); [câu hỏi trên Microsoft Learn về Autoruns](https://learn.microsoft.com/en-ie/answers/questions/2101350/windows-sysinternals-autoruns-tool-can-i-get-autor) (danh sách các khóa ảnh hưởng khởi động). Đây là nguồn cộng đồng và pháp y, chưa phải tài liệu chính thức của Microsoft nên T02 bắt buộc kiểm chứng trên máy thật.

## 15. Nhiệm vụ con

- **S08-T01** Contract, ADR-010, định dạng lịch sử và bảng tri thức, mã lỗi.
- **S08-T02** Thăm dò chỉ-đọc trên máy Bùi và trên mục thử: StartupApproved cho `Run`, `Run32`, `StartupFolder`; cờ HKCU cho mục HKLM; kết quả ghi `S08-probe.md`.
- **S08-T03** `RegistryProvider` (thật và giả lập), giải mã và ghi 12 byte, liệt kê (AC-01, 02, 06).
- **S08-T04** Bảng tri thức: nạp, khớp, chặn `keep` (AC-04).
- **S08-T05** Tắt, bật, hoàn tác, lịch sử (AC-03, 07, 11).
- **S08-T06** Dịch vụ chỉ-đọc (AC-09).
- **S08-T07** Tác vụ lập lịch chỉ-đọc, **có thể cắt** (AC-10).
- **S08-T08** Lệnh Tauri, màn «Ứng dụng khởi động», cờ `startup_v2` (AC-13).
- **S08-T09** Dừng chờ Bùi chạy thử thật (AC-05, 08, 12, 13, 14).
- **S08-T10** Báo cáo, session log, cập nhật STATE.

## 16. Prompt giao Antigravity (dùng sau khi spec đóng băng)

```
VAI TRÒ: Người thực thi dự án MyOffice OmniCleaner, bước S08 (chế độ ĐẦY ĐỦ).
Làm đúng spec S08-v1 đã đóng băng, không tự sửa, không làm ngoài phạm vi.
Đây là chức năng sửa registry hệ thống: không đi đường tắt, không thử trên mục thật của người dùng.

NẠP NGỮ CẢNH (theo thứ tự): AGENTS.md, docs/00-charter.md, docs/STATE.md,
docs/07-conventions.md, docs/glossary.md, docs/05-reports/B0-survey.md, spec S08, ADR-010.

QUY TRÌNH:
1. Chạy cargo xtask check, báo kết quả. Viết 10 dòng hiểu biết, DỪNG chờ xác nhận.
2. Lập plan (nêu tính năng crate windows sẽ bật). DỪNG chờ duyệt G3.
3. Làm T01 đến T08. Test cho từng S08-AC trước hoặc cùng lúc. Commit S08/Tnn: mô tả.
4. T02 và T09 cần tôi chạy trên máy thật: DỪNG và nói rõ cần tôi làm gì.
5. Mơ hồ, mâu thuẫn, không khả thi: DỪNG, ghi Spec Question kèm bằng chứng.

CẤM: xóa giá trị trong Run; ghi registry ngoài các khóa StartupApproved cho phép; sửa dịch vụ hoặc
tác vụ lập lịch; yêu cầu quyền Admin; test ghi trên mục khởi động thật của người dùng; tắt mục
`keep`; chọn sẵn mục không phải `safe`; thêm crate ngoài danh sách đã duyệt; báo xong khi còn tiêu chí
chưa đạt.
```
