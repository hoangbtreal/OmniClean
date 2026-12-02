# Spec S07 — Thu gọn đĩa ảo WSL2

Phiên bản 1 · Trạng thái: **Draft** · 12/11/2026 · Chế độ quy trình: **ĐẦY ĐỦ** (G1 đến G5, vì có quyền cao và sửa đĩa ảo chứa dữ liệu người dùng)

**Điều kiện đóng băng (G2):** B0, S00, S02 đã qua G5 (S02 cung cấp khung pipe và xác thực cho helper); `B0-survey.md` cho biết app có tính năng WSL2 nào. S04 không bắt buộc vì S07 không xóa tệp người dùng. **Không có việc cần Bùi quyết định:** các lựa chọn ở mục 5 là giả định đã chọn, không đồng ý mục nào thì gạch bỏ.

```
---
id: S07
version: 1
status: draft
depends_on: [B0, S00, S02]
mode: full
acceptance: [S07-AC-01, S07-AC-02, S07-AC-03, S07-AC-04, S07-AC-05, S07-AC-06, S07-AC-07, S07-AC-08, S07-AC-09, S07-AC-10, S07-AC-11, S07-AC-12, S07-AC-13, S07-AC-14]
files_allowed:
  - crates/storage-core/**
  - crates/elevated-helper/**
  - xtask/src/**
  - tools/fixtures/**
  - Cargo.toml (gốc: không dự kiến thêm crate mới)
  - docs/01-decisions/ADR-009-wsl-compact.md
  - docs/03-contracts/helper-protocol.md
  - docs/03-contracts/tauri-commands.md
  - docs/03-contracts/error-codes.md
  - docs/05-reports/S07-*
  - <tệp Tauri đăng ký lệnh, điền từ B0-survey>
  - <tệp giao diện WSL2, điền từ B0-survey>
files_forbidden:
  - mọi tệp khác của code hiện có
invariants: [5, 6, 7, 8]
---
```

## 2. Mục tiêu

Lấy lại dung lượng ổ Windows bị đĩa ảo WSL2 (`ext4.vhdx`) chiếm dư. Đĩa này chỉ phình ra khi Linux ghi dữ liệu và **không tự co lại** khi xóa tệp bên trong, nên có thể giữ hàng chục GB vô ích. S07 thu gọn đĩa an toàn, có xem trước, có cảnh báo rõ ràng, và nói trung thực rằng thao tác này **không hoàn tác được và không hủy giữa chừng được**.

## 3. Phạm vi

**Làm:** liệt kê bản phân phối WSL2 và đĩa ảo (đọc registry); đo dung lượng thực dùng bên trong (có đồng ý); xem trước kế hoạch; cắt tỉa trống (`fstrim`) bên trong; tắt WSL; nâng quyền một lần để thu gọn bằng `diskpart`; kiểm tra sau; chuyển đĩa sparse về thường (có xác nhận); phát hiện đĩa của Docker Desktop và chỉ hướng dẫn.

**Không làm:** **bật chế độ sparse** hoặc dùng `--allow-unsafe` (xem mục 5); thu gọn đĩa của Docker Desktop; chạy `docker` hoặc dọn bên trong Linux ngoài `fstrim`; thay đổi `.wslconfig`; thu gọn đĩa của bản phân phối WSL1; sao lưu bản phân phối (chỉ khuyến cáo); `Optimize-VHD` (cần Hyper-V, không có trên Windows Home).

## 4. Phụ thuộc

S02 (khung pipe, xác thực, `runas`). Dùng crate `windows` đã duyệt, thêm tính năng đọc registry; không thêm crate mới. Gọi `wsl.exe` và `diskpart` bằng `std::process::Command`.

## 5. Thiết kế và quyết định (ghi vào ADR-009)

```
App (quyền thường)                                      Helper (quyền cao, MỘT LẦN, chế độ wsl-compact)
 1. wsl_list: đọc registry → danh sách + đĩa ảo
 2. wsl_analyze (có đồng ý): df trong distro
 3. wsl_compact_plan → người dùng xem + xác nhận
 4. UAC → hello → wsl_prepare {GUID} ─────────────────► tự tra registry, kiểm tra tệp  → prepared
 5. fstrim trong distro → wsl --shutdown → chờ đĩa nhả
 6. wsl_compact ─────────────────────────────────────► diskpart: attach, compact, detach → done
 7. app kiểm tra sau, báo kết quả
```

| Quyết định | Lý do |
| --- | --- |
| **Không bao giờ bật sparse**, không dùng `--allow-unsafe` | WSL tự cảnh báo chế độ sparse có thể gây **hỏng dữ liệu** (đã tra, xem nguồn); đây là dữ liệu của người dùng |
| Dùng **`diskpart compact vdisk`** | Chạy trên mọi phiên bản Windows kể cả Home; `Optimize-VHD` cần Hyper-V |
| Đĩa **đã là sparse thì chặn** và đề nghị chuyển về thường | `diskpart` và `Optimize-VHD` từ chối đĩa sparse; chuyển lại bằng `wsl --manage <tên> --set-sparse false` (cần WSL 2.0 trở lên) |
| **Nâng quyền trước, tắt WSL sau** (bước 4 trước bước 5) | Nếu người dùng từ chối UAC thì WSL chưa bị tắt oan |
| Helper **một lần**, chế độ `wsl-compact`, **không thêm lệnh vào helper thường trú của S03** | Giữ helper thường trú tối thiểu lệnh; thao tác này hiếm nên một UAC mỗi lần chấp nhận được |
| Helper **tự suy đường dẫn đĩa từ registry theo GUID**, không nhận đường dẫn từ app | Giải mâu thuẫn «helper không nhận đường dẫn» (Phụ lục D.5) |
| `diskpart` nhận lệnh **qua stdin**, helper **không ghi tệp tạm** | Giữ nguyên quy tắc helper không ghi tệp |
| **Không cho hủy** khi `diskpart compact` đang chạy; đóng app giữa chừng không giết `diskpart` | Dừng đột ngột có thể làm hỏng đĩa ảo |
| Docker Desktop: **chỉ thông tin** | Docker quản lý đĩa riêng; thu gọn bên ngoài dễ hỏng; khuyên dùng công cụ dọn của Docker |
| Phân tích bằng `df` (có đồng ý) | Phải **khởi động** bản phân phối nên hỏi trước; chỉ đọc |

**Sự thật đã tra (12/11/2026):** thu gọn gồm ba việc: dọn bên trong Linux, `wsl --shutdown` để tệp không bị khóa, rồi thu gọn từ Windows; `fstrim -av` giúp thu hồi khối trống; `Optimize-VHD` cần Hyper-V; chế độ sparse mặc định bị chặn vì nguy cơ hỏng dữ liệu và đĩa sparse không thu gọn được bằng công cụ cũ. Chi tiết chính xác của WSL có thể đã đổi, nên mục 14 yêu cầu thăm dò trên máy thật.

## 6. Contract

### 6.1 API Rust (`storage-core::wsl`, đồng bộ)

```
pub fn wsl_list() -> Result<Vec<WslDistro>, WslError>;                 // đọc registry, không cần quyền cao
pub fn wsl_analyze(id: &str, cancel: &CancelToken) -> Result<WslUsage, WslError>;   // có đồng ý, khởi động distro, df
pub fn wsl_compact_plan(id: &str, opts: CompactOptions) -> Result<WslPlan, WslError>;
pub fn wsl_compact_execute(plan_id: &str, plan_hash: &str, confirm: Confirm,
                           on_progress: &dyn Fn(WslProgress)) -> Result<WslResult, WslError>;
pub fn wsl_convert_nonsparse(id: &str, confirm: Confirm) -> Result<(), WslError>;
```

`WslDistro`: `id` (GUID), `name`, `version` (chỉ liệt kê WSL2), `vhdx_path`, `vhdx_bytes`, `sparse` (true nếu thuộc tính tệp có cờ sparse), `is_docker`, `can_compact`, `blocked_reason?`. `WslPlan`: `plan_id`, `plan_hash`, `expires_at` (10 phút), `vhdx_bytes`, `used_bytes?`, `estimate_reclaim?` (tham khảo), `steps[]`, `warnings[]`, `blocked[]`. `CompactOptions`: `trim` (mặc định true).

### 6.2 Giao thức helper (mở rộng khung và xác thực của S02 mục 6.2)

Khởi chạy: `elevated-helper serve --mode wsl-compact --pipe <32 ký tự hex> --parent-pid <PID app>`. Ở chế độ này helper chỉ nhận:

| Lệnh app gửi | Helper trả |
| --- | --- |
| `hello {proto, app_pid}` | `ready {helper_version, proto}` |
| `wsl_prepare {distro_guid}` | `prepared {vhdx_bytes}` hoặc `error {code}` |
| `wsl_compact` (không tham số, dùng kết quả của `wsl_prepare`) | luồng `progress {phase}` (`checking`, `compacting`, `verifying`), rồi `done {size_before, size_after, duration_ms}` |
| `shutdown` | helper thoát |

Mã thoát: 0 xong; 2 tham số không hợp lệ; 4 không có quyền; 7 lỗi kết nối pipe; **8** GUID không khớp registry hoặc không phải WSL2; **9** đĩa đang bị dùng hoặc đang attach; **10** `diskpart` thất bại; **11** kiểm tra sau thất bại.

### 6.3 Lệnh Tauri và sự kiện

| Lệnh | Tham số | Trả về |
| --- | --- | --- |
| `wsl_list` | không | danh sách `WslDistro` |
| `wsl_analyze` | `id`, `consent` | `WslUsage {used_bytes, total_bytes}` |
| `wsl_compact_plan` | `id`, `trim?` | `WslPlan` |
| `wsl_compact_execute` | `plan_id`, `plan_hash`, `confirm` | kết quả |
| `wsl_convert_nonsparse` | `id`, `confirm` | `ok` |

Sự kiện `wsl://progress`: `{phase, message}` với `phase` là `analyzing`, `trim`, `shutdown`, `waiting_release`, `elevating`, `compacting`, `verifying`. Không có tiến độ phần trăm cho `compacting` (hiện vòng chờ và thời gian đã trôi), và giao diện vô hiệu nút hủy ở pha này.

### 6.4 Mã lỗi

| Mã | Ý nghĩa |
| --- | --- |
| E-WSL-001 | Không có WSL hoặc không có bản phân phối WSL2 |
| E-WSL-002 | Không tìm thấy đĩa ảo hoặc tệp không phải VHDX hợp lệ |
| E-WSL-003 | Đĩa là sparse, cần chuyển về thường trước |
| E-WSL-004 | Không đủ dung lượng trống trên ổ chứa đĩa ảo |
| E-WSL-005 | `wsl --shutdown` thất bại hoặc đĩa chưa nhả sau 20 giây |
| E-WSL-006 | Phân tích thất bại (bản phân phối không khởi động được) |
| E-WSL-007 | `diskpart` thất bại |
| E-WSL-008 | Kiểm tra sau thất bại (chữ ký sai, kích thước tăng, tệp bị khóa) |
| E-WSL-009 | Người dùng từ chối UAC |
| E-WSL-010 | Helper từ chối (registry không khớp, tên tệp không đúng) |

## 7. Hành vi

**Liệt kê:** đọc các khóa con dưới `HKCU/Software/Microsoft/Windows/CurrentVersion/Lxss` (mỗi khóa là một GUID, có `DistributionName`, `BasePath`, `Version`); chỉ lấy `Version = 2`. Đĩa là `BasePath` ghép với `ext4.vhdx` (bỏ tiền tố verbatim). Tên bắt đầu bằng `docker-desktop` gắn `is_docker = true`, `can_compact = false`. Đọc kích thước tệp và thuộc tính (cờ sparse) bằng thông tin tệp thông thường, không cần quyền cao.

**Phân tích (có đồng ý):** nói rõ sẽ khởi động bản phân phối; chạy `wsl.exe -d <tên> -- df -B1 --output=used,size /`, hạn 60 giây, chỉ đọc. `estimate_reclaim = vhdx_bytes - used_bytes` (tham khảo, thực tế đo bằng chênh lệch kích thước tệp).

**Kế hoạch:** chặn khi: sparse (E-WSL-003), không tìm thấy hoặc chữ ký tệp không phải `vhdxfile` (E-WSL-002), ổ trống ít hơn `max(2 GiB, 5% kích thước đĩa)` (E-WSL-004), là đĩa Docker. Cảnh báo bắt buộc hiển thị bằng tiếng Việt: **thao tác sẽ tắt toàn bộ WSL** (kể cả Docker Desktop, VS Code Remote WSL, tiến trình đang chạy trong Linux); không tắt máy hay rút điện lúc đang thu gọn; **không thể hủy và không thể hoàn tác**; nên sao lưu dữ liệu quan trọng; thời gian có thể từ vài phút đến vài chục phút.

**Thực hiện:**

1. Kiểm tra `plan_id`, băm, hạn dùng, `confirm`.
2. **Pha nâng quyền:** UAC, chờ kết nối, xác thực (S02 6.2), `hello`, `wsl_prepare`. Từ chối UAC: E-WSL-009, **chưa thay đổi gì**.
3. Nếu `trim`: `wsl.exe -d <tên> -u root -- fstrim -av`. Lỗi hoặc mã thoát khác 0 chỉ là cảnh báo (một số điểm gắn không hỗ trợ).
4. `wsl.exe --shutdown`; chờ tối đa 20 giây đến khi đĩa nhả (mở độc quyền được); không nhả: E-WSL-005, **chưa compact**.
5. Gửi `wsl_compact`.
6. Nhận `done`, app tự kiểm tra lại: chữ ký `vhdxfile` còn đó, kích thước sau không lớn hơn trước, tệp mở được. Báo bằng tiếng Việt kích thước trước, sau, dung lượng lấy lại và dung lượng trống mới của ổ.

**Helper `wsl_prepare`:** kiểm tra GUID đúng dạng; tra registry (khớp, `Version = 2`); suy ra đường dẫn; yêu cầu tên tệp **đúng** `ext4.vhdx`, là tệp thường, không reparse, không sparse, không nén hay mã hóa, chữ ký `vhdxfile`, không chứa dấu nháy hay xuống dòng trong đường dẫn. Thử mở không chia sẻ để biết đĩa đang bị dùng (khi chưa tắt WSL, kết quả này chỉ để ghi nhận ở bước chuẩn bị).

**Helper `wsl_compact`:** kiểm tra lại không bị dùng (mã 9 nếu còn); chạy `diskpart` nhận lệnh qua stdin: `select vdisk file="<đường dẫn>"`, `attach vdisk readonly`, `compact vdisk`, `detach vdisk`, `exit`. Sau đó **luôn** chạy thêm một lượt `select vdisk ...`, `detach vdisk` để chắc chắn đĩa không còn attach, kể cả khi lượt đầu lỗi. Đo kích thước trước và sau, kiểm tra chữ ký. Không giết `diskpart` dù app đã đóng.

## 8. Lỗi và trường hợp biên

- `wsl.exe` in thông báo dạng UTF-16 khi bị bắt đầu ra: giải mã cả UTF-16 (có hoặc không BOM) và UTF-8; **không phân tích chữ** của thông báo (ngôn ngữ Windows có thể là tiếng Việt), chỉ dùng mã thoát và kết quả `df` từ Linux.
- Bản phân phối được cài ở thư mục tùy chọn trên ổ khác: đường dẫn lấy từ `BasePath`, không giả định `LocalAppData`.
- Đĩa đã sparse từ trước: E-WSL-003, hướng dẫn chuyển về thường (cần xác nhận riêng).
- WSL cũ không có `--manage`: chuyển sparse về thường không dùng được, báo cần cập nhật WSL.
- Nhiều bản phân phối: thu gọn từng cái một; `wsl --shutdown` tắt tất cả nên giao diện nói rõ và đề nghị làm lần lượt.
- Mất điện hoặc máy sập lúc `diskpart` đang chạy: ngoài kiểm soát của app; cảnh báo ở kế hoạch là biện pháp chính.
- `diskpart` chạy lâu trên đĩa lớn: giữ tiến độ không xác định, hiển thị thời gian đã trôi.
- Đĩa đã nhỏ sát dữ liệu: vẫn chạy được nhưng kết quả lấy lại gần 0; ước tính cho người dùng biết trước.
- Helper chạy dưới tài khoản khác (người dùng chuẩn nhập mật khẩu Admin khác): HKCU khác nên không tìm thấy GUID, mã thoát 8; ghi nhận là chưa hỗ trợ.

## 9. An toàn

- Đĩa ảo chứa dữ liệu người dùng: mọi thao tác phá hủy bị chặn bằng kế hoạch, băm, hạn dùng, xác nhận, và cảnh báo trung thực.
- Helper **không nhận đường dẫn**, chỉ GUID; tự tra registry; tên tệp phải đúng `ext4.vhdx`. **Rủi ro còn lại:** mã độc cùng người dùng có thể ghi khóa registry giả trỏ tới tệp tên `ext4.vhdx` khác; hậu quả giới hạn ở việc thu gọn một tệp đĩa ảo, ghi nhận trong báo cáo.
- Xác thực pipe theo S02 6.2; helper một lần, thoát khi xong.
- **Không có tệp tạm** do helper tạo; không `--allow-unsafe`; `cargo xtask check` dò mã của app và helper để chặn chuỗi `--allow-unsafe` và `--set-sparse true`.
- Không đọc nội dung bên trong distro ngoài `df`; `fstrim` chỉ cắt tỉa khối trống.
- Log mức `info` không ghi đường dẫn đầy đủ.
- Test phá hủy chỉ trên **bản phân phối thử** tạo tạm; không bao giờ trên bản phân phối thật.

## 10. Hiệu năng (đề xuất, **cần đo**)

| Chỉ số | Mục tiêu đề xuất |
| --- | --- |
| `wsl_list` | Dưới 1 giây |
| `wsl_analyze` | Dưới 60 giây (gồm khởi động distro) |
| Chờ đĩa nhả sau `wsl --shutdown` | Tối đa 20 giây |
| Thu gọn | Ghi nhận thời gian theo kích thước; không có mốc cứng trước khi đo |
| Dung lượng lấy lại trên distro thử | Tối thiểu 70% phần đã xóa bên trong |

## 11. Tiêu chí nghiệm thu

| Mã | Tiêu chí | Cách kiểm |
| --- | --- | --- |
| S07-AC-01 | Liệt kê đúng: chỉ WSL2, nhận ra Docker, lấy đúng `BasePath` (registry giả lập) | Unit test |
| S07-AC-02 | Đĩa có cờ sparse bị chặn E-WSL-003 kèm hướng dẫn tiếng Việt | Unit test |
| S07-AC-03 | Giải mã đầu ra UTF-16 và UTF-8 đúng, không phụ thuộc ngôn ngữ Windows | Test với dữ liệu mẫu |
| S07-AC-04 | `plan` không đổi gì; hết hạn 10 phút; băm khớp; chặn khi thiếu dung lượng; đủ các cảnh báo bắt buộc | Unit test |
| S07-AC-05 | Phân tích cần đồng ý và chỉ chạy lệnh `df` | Unit test + xem xét mã |
| S07-AC-06 | Helper chỉ nhận GUID đúng dạng; GUID không có trong registry mã 8; tên tệp khác `ext4.vhdx`, sparse, reparse, đang bị dùng bị từ chối; xác thực kết nối như S02 | Unit test + test mô phỏng |
| S07-AC-07 | `diskpart` nhận lệnh qua stdin, không ghi tệp tạm, luôn detach sau cùng (đĩa không còn attach) | Test + kiểm tra thủ công |
| S07-AC-08 | Trên bản phân phối thử: ghi 2 GiB rồi xóa trong distro, chạy luồng: đĩa nhỏ đi rõ rệt (từ 70% phần đã xóa), distro khởi động lại bình thường, băm vài tệp mẫu trước và sau **giống nhau** | Thủ công trên máy Bùi |
| S07-AC-09 | Kiểm tra sau: chữ ký `vhdxfile`, kích thước sau không lớn hơn trước, tệp mở được; sai thì E-WSL-008 | Unit test + thủ công |
| S07-AC-10 | Giao diện vô hiệu nút hủy khi đang thu gọn; đóng app giữa chừng không giết `diskpart` | Thủ công |
| S07-AC-11 | Từ chối UAC: E-WSL-009 và WSL **chưa bị tắt** | Thủ công |
| S07-AC-12 | Đĩa Docker chỉ hiển thị thông tin và hướng dẫn tiếng Việt, không có nút thu gọn | Thủ công + test giao diện |
| S07-AC-13 | Không có `--allow-unsafe` hay `--set-sparse true` trong mã; `cargo xtask check` xanh; không thêm crate mới | `cargo xtask check` |
| S07-AC-14 | Màn WSL2 hiển thị danh sách, ước tính, kế hoạch, kết quả; chức năng cũ không đổi; có thể bật hoặc tắt bằng cờ `wsl_compact_v2`; app cũ build và chạy | Thủ công + build |

## 12. Kế hoạch test

- **Chạy được trên CI:** đọc registry giả lập, giải mã đầu ra, kế hoạch, kiểm tra tham số helper, nhận diện sparse bằng thuộc tính giả.
- **Bản phân phối thử:** script `tools/fixtures` tạo một distro tạm bằng `wsl --import` vào thư mục thử từ một rootfs nhỏ (cách lấy rootfs do Antigravity chọn, ghi Spec Question nếu không lấy được), ghi rồi xóa dữ liệu bên trong, chạy luồng, rồi gỡ distro thử. **Chỉ chạy trên bản thử.**
- **Thủ công trên máy Bùi:** AC-08, 10, 11, 12, 14, kèm một lần chạy chỉ xem kế hoạch trên distro thật (không bấm xác nhận).

## 13. Chuyển đổi và tương thích

- Không thay đổi schema DB. Tính năng WSL2 hiện có (nếu có theo B0-survey) giữ lại, bật bằng cờ `wsl_compact_v2`, gỡ ở bước sau.
- Không thay đổi cấu hình WSL của người dùng.

## 14. Câu hỏi mở (không câu nào chặn)

1. Khóa registry `Lxss` và tên các giá trị có đúng như mô tả trên Windows hiện tại không: Antigravity xác minh ở S07-T02 (chỉ đọc).
2. Phiên bản WSL trên máy Bùi, đĩa của Bùi có đang sparse không, vị trí đĩa ảo thật: ghi ở T02.
3. `wsl.exe` có biến môi trường ép đầu ra UTF-8 trên phiên bản hiện tại không: thử ở T02, nếu có thì dùng, nếu không giữ bộ giải mã kép.
4. Mã thoát của `diskpart` khi lệnh con thất bại: thử ở T02; nếu không đáng tin thì dựa vào kiểm tra sau (kích thước, chữ ký, trạng thái attach).
5. Vị trí đĩa Docker Desktop hiện hành: chỉ để hiển thị thông tin, không bắt buộc đúng.

**Nguồn đã tra (12/11/2026):** [Managing WSL Disk Space](https://dev.to/octasoft-ltd/managing-wsl-disk-space-fm9) (quy trình ba bước, `fstrim`, `diskpart`, `--set-sparse`); [hướng dẫn thu gọn VHDX của WSL2 và Docker](https://woshub.com/shrink-wsl2-and-docker-desktop-vhdx-files-in-windows/) (cảnh báo sparse có thể hỏng dữ liệu, `--allow-unsafe`); [bàn luận trên r/bashonubuntuonwindows về sparse VHD](https://redlib.ssps.io/r/bashonubuntuonwindows/comments/1lhpcnm/managing_virtual_disk_size_and_sparse_vhds) (đĩa sparse không thu gọn được bằng `Optimize-VHD`, chuyển về thường để thu gọn). Đây là nguồn cộng đồng, chưa phải tài liệu chính thức của Microsoft nên cần thăm dò ở T02.

## 15. Nhiệm vụ con

- **S07-T01** Contract, ADR-009, giao thức helper (chế độ `wsl-compact`), mã lỗi.
- **S07-T02** Thăm dò chỉ đọc trên máy Bùi: registry `Lxss`, phiên bản WSL, cờ sparse, vị trí đĩa, đầu ra `wsl.exe`, mã thoát `diskpart` trên distro thử.
- **S07-T03** Module `wsl`: liệt kê, giải mã đầu ra, phân tích, kế hoạch (AC-01 đến 05).
- **S07-T04** Chế độ `wsl-compact` của helper: `wsl_prepare`, `wsl_compact`, kiểm tra, detach (AC-06, 07, 09).
- **S07-T05** Điều phối phía app: UAC trước, `fstrim`, `wsl --shutdown`, chờ nhả, gọi helper, kiểm tra sau (AC-09, 10, 11).
- **S07-T06** Chuyển sparse về thường có xác nhận (AC-02).
- **S07-T07** Giao diện, đĩa Docker chỉ thông tin, cờ `wsl_compact_v2` (AC-12, 14).
- **S07-T08** Script tạo và gỡ bản phân phối thử; quy trình E2E.
- **S07-T09** Dừng chờ Bùi chạy E2E trên bản thử và xem kế hoạch trên distro thật (AC-08, 10, 11, 12, 14).
- **S07-T10** Báo cáo, session log, cập nhật STATE.

## 16. Prompt giao Antigravity (dùng sau khi spec đóng băng)

```
VAI TRÒ: Người thực thi dự án MyOffice OmniCleaner, bước S07 (chế độ ĐẦY ĐỦ).
Làm đúng spec S07-v1 đã đóng băng, không tự sửa, không làm ngoài phạm vi.
Đây là chức năng sửa đĩa ảo chứa dữ liệu người dùng: không đi đường tắt, không chạy thử trên
bản phân phối thật.

NẠP NGỮ CẢNH (theo thứ tự): AGENTS.md, docs/00-charter.md, docs/STATE.md,
docs/07-conventions.md, docs/glossary.md, docs/05-reports/B0-survey.md,
docs/05-reports/S02-report.md, spec S07, ADR-004, ADR-009.

QUY TRÌNH:
1. Chạy cargo xtask check, báo kết quả. Viết 10 dòng hiểu biết, DỪNG chờ xác nhận.
2. Lập plan. DỪNG chờ duyệt G3.
3. Làm T01 đến T08. Test cho từng S07-AC trước hoặc cùng lúc. Commit S07/Tnn: mô tả.
4. T02 và T09 cần tôi chạy trên máy thật: DỪNG và nói rõ cần tôi làm gì.
5. Mơ hồ, mâu thuẫn, không khả thi: DỪNG, ghi Spec Question kèm bằng chứng.

CẤM: bật sparse hoặc dùng --allow-unsafe; chạy thu gọn trên bản phân phối thật khi test; để helper
nhận đường dẫn từ app; để helper ghi tệp; thêm lệnh vào helper thường trú của S03; cho hủy khi
diskpart đang compact; thu gọn đĩa Docker; thêm crate ngoài danh sách đã duyệt; báo xong khi còn
tiêu chí chưa đạt.
```
