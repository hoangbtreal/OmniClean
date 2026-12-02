# CR-003 — Chuyển đổi giao tiếp Helper sang Local Named Pipe và bổ sung vị trí USN trước quét

- **Trạng thái:** **Đã duyệt** (Bùi phê duyệt ngày 12/11/2026 cùng Spec S03-v1)
- **Bước liên quan:** `S02`, `S03`
- **Phạm vi tác động:** Cơ chế IPC giữa ứng dụng Tauri và `elevated-helper`, giao thức quét MFT và đọc USN

---

## 1. Bối cảnh
Ở bước S02, `elevated-helper` là tiến trình chạy một lần (one-shot), giao tiếp với App thông qua các tệp `.tmp` đặt trong `<data_dir>/helper/` (`progress-<id>.tmp`, `cancel-<id>.tmp`, `result-<id>.tmp`) và helper trực tiếp tạo/ghi tệp cơ sở dữ liệu `vol_<id>.db.new`.

Tuy nhiên, khi nâng cấp helper lên thường trú (resident daemon) ở S03:
1. Giao tiếp qua file-polling không đáp ứng được tính thời gian thực, tốn I/O đĩa và không phù hợp với việc truyền luồng sự kiện delta liên tục.
2. Việc để tiến trình quyền Admin tạo và ghi tệp vào thư mục người dùng (`<data_dir>`) tiềm ẩn nguy cơ bảo mật nghiêm trọng (symlink/hardlink race condition để ghi đè tệp hệ thống).
3. Khi quét MFT lần đầu, nếu không lưu vị trí con trỏ USN Journal **trước khi quét**, các thay đổi phát sinh trên ổ đĩa trong lúc quét MFT sẽ bị bỏ sót, dẫn đến index bị lệch so với thực tế ở lần làm mới đầu tiên.

## 2. Thay đổi được phê duyệt
1. **Chuyển IPC sang Local Named Pipe:**
   - App (quyền thường) tạo Named Pipe server ngẫu nhiên 128-bit hex với cờ `FILE_FLAG_FIRST_PIPE_INSTANCE`, Security Descriptor chỉ cấp quyền cho SID người dùng hiện tại, từ chối kết nối remote.
   - Helper khởi chạy bằng lệnh: `elevated-helper serve --pipe <32 ký tự hex> --parent-pid <PID app>`.
   - Helper chỉ đóng vai trò client kết nối vào pipe của App.
2. **Helper tuyệt đối CHỈ ĐỌC, App là bên ghi DUY NHẤT:**
   - Helper không tạo, ghi hoặc xóa bất kỳ tệp nào trên hệ thống tệp.
   - Khi quét MFT (`scan`) hoặc đọc USN (`delta`), helper streaming các bản ghi qua Named Pipe. App nhận dữ liệu và là bên duy nhất ghi vào SQLite DB `vol_<id>.db.new` hoặc cập nhật `vol_<id>.db`.
3. **Bổ sung vị trí USN trước khi quét MFT (`usn_start`):**
   - Trước khi bắt đầu đọc MFT, helper truy vấn con trỏ USN hiện tại của volume (`usn_start`, `journal_id`).
   - Khi lệnh `scan` kết thúc, helper trả về `done` chứa `journal_id` và `usn_start`.
   - App lưu con trỏ này vào bảng `meta` để lần cập nhật delta đầu tiên phát lại toàn bộ biến động xảy ra trong thời gian quét MFT.
