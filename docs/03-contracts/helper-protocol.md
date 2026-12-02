# Contract Giao thức Helper quyền cao (`helper-protocol`)

- **Trạng thái:** Hiệu lực (Cập nhật S03-T01 · 2026-11-12)
- **Liên quan:** Spec S02 (§6.2), Spec S03 (§6.2, §6.3), [ADR-004](../01-decisions/ADR-004-mft-helper.md), [ADR-006](../01-decisions/ADR-006-resident-helper.md), [error-codes.md](error-codes.md)

---

## 1. Dòng lệnh khởi chạy (`elevated-helper`)

### 1.1 Chế độ một lần (S02 legacy scan)
```text
elevated-helper scan --volume <X:> --volume-id <id> [--threads N]
```

### 1.2 Chế độ thường trú (S03 resident daemon)
```text
elevated-helper serve --pipe <32 ký tự hex> --parent-pid <PID app>
```
- **Không nhận bất kỳ tham số đường dẫn nào.** Helper kiểm tra tên pipe đúng 32 ký tự hex và tự ghép đường dẫn pipe: `\\.\pipe\myoffice-cleaner-<32 hex>`.
- Mọi tham số lạ, thiếu, hoặc có dấu hiệu truyền đường dẫn tệp đều bị từ chối với mã thoát `2`.

### 1.3 Chế độ thu gọn đĩa ảo WSL2 một lần (S07 wsl-compact)
```text
elevated-helper serve --mode wsl-compact --pipe <32 ký tự hex> --parent-pid <PID app>
```
- Helper chạy quyền Administrator một lần duy nhất qua UAC, tự thoát sau khi hoàn tất.
- Tuyệt đối không nhận tham số đường dẫn đĩa; chỉ nhận GUID bản phân phối qua lệnh `wsl_prepare` và tự tra cứu registry.
- Mã thoát chuẩn hóa:
  - `0`: Thành công
  - `2`: Tham số dòng lệnh không hợp lệ
  - `4`: Không có quyền Administrator (chưa nâng quyền)
  - `7`: Lỗi kết nối hoặc bắt tay Named Pipe
  - `8`: GUID không khớp registry hoặc không phải WSL2 (`Version != 2`)
  - `9`: Đĩa đang bị khóa hoặc đang attach độc quyền
  - `10`: `diskpart` thất bại trong quá trình attach / compact
  - `11`: Kiểm tra sau (post-verification) thất bại (chữ ký sai hoặc kích thước tăng)

---

## 2. Giao thức Đóng khung IPC Named Pipe (S03)

### 2.1 Định dạng Khung (Framing)
- **4 byte đầu:** Độ dài tải trọng JSON tính bằng byte (little-endian `u32`).
- **Tải trọng:** Chuỗi UTF-8 JSON.
- **Giới hạn an toàn:** Tối đa 8 MiB (`8 * 1024 * 1024` bytes) mỗi khung. Nếu nhận khung vượt quá 8 MiB hoặc JSON không hợp lệ, lập tức đóng kết nối ngay (`E-PIPE-002`).

### 2.2 Các Lệnh và Phản hồi

| Lệnh App gửi (Client -> Server) | Helper phản hồi |
|---|---|
| `{"cmd":"hello","proto":1,"app_pid":<u32>}` | `{"res":"ready","helper_version":"0.1.0","proto":1}` |
| `{"cmd":"scan","volume_key":"C:","volume_id":"<id>"}` | Luồng `{"res":"progress",...}`, nhiều lô `{"res":"records","data":[[...], ...]}` rồi `{"res":"done","files":u64,"dirs":u64,"bytes":u64,"errors":u64,"orphans":u64,"hardlink_secondary":u64,"journal_id":u64,"usn_start":i64}` |
| `{"cmd":"delta","volume_key":"C:","journal_id":u64,"usn_next":i64}` | Luồng `{"res":"progress",...}`, nhiều lô `{"res":"events","data":[[...], ...]}` rồi `{"res":"done","journal_id":u64,"usn_next":i64,"records_read":u64,"files_touched":u64}` hoặc `{"res":"error","code":"E-USN-..."}` |
| `{"cmd":"status"}` | `{"res":"state","busy":bool,"idle_secs":u64}` |
| `{"cmd":"cancel"}` | Dừng thao tác đang thực hiện, trả về `{"res":"done","cancelled":true}` |
| `{"cmd":"shutdown"}` | Helper dọn dẹp và thoát tiến trình ngay lập tức |

### 2.3 Định dạng Dữ liệu Tối ưu theo Mảng Vị trí
Để đạt tốc độ truyền tải tối đa và giảm kích thước JSON:
- **Bản ghi quét (`records`):**
  `[kind, file_id, parent_id, name, size, created_at, modified_at, attrs, nlink, link_secondary]`
  - `kind`: `0` = thư mục, `1` = tệp.
  - `file_id`: `u64` (48-bit MFT record number).
  - `parent_id`: `u64`.
  - `name`: chuỗi tên tệp/thư mục.
  - `size`: `u64` kích thước byte.
  - `created_at`, `modified_at`: `i64` giây UTC.
  - `attrs`: `u32` thuộc tính Windows.
  - `nlink`: `u32` số liên kết cứng.
  - `link_secondary`: `bool` (`true` nếu là hardlink phụ cần gắn cờ `16`).
- **Sự kiện delta (`events`):**
  `[op, file_id, parent_id, name, is_dir, size, created_at, modified_at, attrs, nlink]`
  - `op`: `0` = xóa (chỉ cần `file_id`), `1` = tạo hoặc cập nhật theo trạng thái hiện tại.
  - `file_id`: `u64`.
  - `parent_id`: `u64` (thư mục cha hiện tại).
  - `name`: chuỗi tên hiện tại.
  - `is_dir`: `bool`.
  - `size`: `u64`.
  - `created_at`, `modified_at`: `i64` giây UTC.
  - `attrs`: `u32`.
  - `nlink`: `u32`.

### 2.4 Các Lệnh trong Chế độ Thu gọn WSL2 (`wsl-compact`)

Trong chế độ `--mode wsl-compact`, helper **chỉ chấp nhận duy nhất** tập lệnh sau:

| Lệnh App gửi (Client -> Server) | Helper phản hồi | Mô tả hành vi |
|---|---|---|
| `{"cmd":"hello","proto":1,"app_pid":<u32>}` | `{"res":"ready","helper_version":"0.1.0","proto":1}` | Khung bắt tay bắt buộc đầu tiên. |
| `{"cmd":"wsl_prepare","distro_guid":"<GUID>"}` | `{"res":"prepared","vhdx_bytes":<u64>}` hoặc `{"res":"error","code":"E-WSL-..."}` | Tra registry tìm `BasePath`, kiểm tra tên tệp `ext4.vhdx`, cờ sparse/reparse/nén/mã hóa, chữ ký `vhdxfile`. Thử mở không chia sẻ để kiểm tra trạng thái khóa tệp. |
| `{"cmd":"wsl_compact"}` | Luồng `{"res":"progress","phase":"checking"|"compacting"|"verifying"}`, rồi `{"res":"done","size_before":<u64>,"size_after":<u64>,"duration_ms":<u64>}` | Kiểm tra đĩa không bị dùng; chạy `diskpart` qua stdin: `select vdisk`, `attach vdisk readonly`, `compact vdisk`, `detach vdisk`, `exit`. Luôn chạy thêm lượt detach dọn dẹp. Đo kích thước và kiểm tra chữ ký. |
| `{"cmd":"shutdown"}` | Helper thoát | Đóng kết nối IPC và thoát tiến trình sạch sẽ. |

---

## 3. Quy trình Xác thực Kết nối Bắt buộc (4 bước)

1. **Rào chắn 1 (Hệ điều hành):** App tạo Named Pipe với cờ `FILE_FLAG_FIRST_PIPE_INSTANCE`, Security Descriptor chỉ cấp quyền cho SID người dùng hiện tại, từ chối mọi kết nối mạng từ xa (`Deny Remote`).
2. **Rào chắn 2 (App kiểm tra Helper):** Khi có kết nối vào pipe, App lấy PID của client qua `GetNamedPipeClientProcessId`. App xác minh PID này khớp chính xác PID của tiến trình helper mà App vừa khởi chạy bằng `ShellExecuteExW` / `CreateProcess`, đồng thời đọc `QueryFullProcessImageNameW` của tiến trình đó để đảm bảo tệp `.exe` đang chạy nằm trong cùng thư mục với App.
3. **Rào chắn 3 (Helper kiểm tra App):** Helper lấy PID của Server qua `GetNamedPipeServerProcessId` (hoặc kiểm tra PID của pipe host) và đối chiếu với giá trị `--parent-pid` đã nhận khi khởi chạy. Nếu sai lệch, helper ngắt kết nối ngay.
4. **Rào chắn 4 (Bắt tay giao thức):** Khung đầu tiên App gửi bắt buộc phải là `hello {proto: 1, app_pid: <PID>}`. Nếu nhận bất kỳ lệnh nào khác trước `hello`, helper đóng kết nối ngay lập tức.
