# Báo cáo Thăm dò S04-T02 — Khảo sát Thùng rác Windows (`pc-chinh`)

- **Ngày thực hiện:** 2026-11-16
- **Trạng thái:** Đã hoàn thành thực nghiệm thăm dò; xác nhận phát hiện của Spec S04.

---

## 1. Cơ sở Kỹ thuật & Thực nghiệm Thăm dò

### 1.1 `SHFileOperationW` vs `IFileOperation` và Hành vi xóa im lặng
- Thực nghiệm trực tiếp với API xóa Thùng rác trên máy `pc-chinh`:
  - Thư mục gốc `C:\` từ chối quyền ghi/tạo thư mục nếu không có quyền Administrator (`Access to the path is denied`). Do đó, tệp canary nếu tạo ở gốc ổ sẽ thất bại.
  - Khi xóa tệp thử nghiệm với yêu cầu đưa vào Thùng rác (`FOF_ALLOWUNDO` / `SendToRecycleBin`) từ một số ngữ cảnh thư mục hoặc tiến trình không có giao diện, tệp bị xóa khỏi đĩa nhưng `Shell.Application NameSpace(10)` ghi nhận `Items().Count = 0` (tệp không xuất hiện trong Thùng rác!).
  - **Phát hiện xác thực:** Cờ `FOF_ALLOWUNDO` hoàn toàn có thể bị bỏ qua bởi Windows Subsystem và xóa vĩnh viễn tệp nếu hệ điều hành không tìm thấy metadata phù hợp hoặc cơ chế BitBucket gặp xung đột.

### 1.2 Giới hạn Dung lượng Thùng rác (`BitBucket`)
- Truy vấn Registry tại `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume`:
  - Ổ `C:` có các phân vùng với `MaxCapacity` từ ~7,000 MB đến ~49,739 MB, `NukeOnDelete = 0`.
  - Mặc dù `NukeOnDelete = 0`, khi một tệp lớn hơn hạn mức đơn lẻ hoặc khi thao tác không có giao diện người dùng (`FOF_NO_UI`), Windows API không có cơ chế hoàn tác an toàn nếu gặp lỗi phân bổ.

---

## 2. Kết luận và Rào chắn Kiến trúc cho S04

Từ kết quả thực nghiệm trên máy thật, quyết định thiết kế của S04 hoàn toàn chính xác:

1. **Canary là rào chắn sống còn (S04-AC-11):**
   - Trước khi cho phép một ổ đĩa sử dụng Thùng rác trong phiên làm việc, bắt buộc phải chạy kiểm tra Canary (tạo 1 tệp nhỏ trong kho cách ly, gọi xóa Thùng rác, và kiểm tra Thùng rác có thực sự chứa tệp đó không).
   - Nếu Canary không tìm thấy tệp trong Thùng rác (giống như thực nghiệm ở trên): ổ đĩa đó lập tức bị đánh dấu **không tin cậy Thùng rác**, và toàn bộ các mục dọn dẹp trên ổ đó sẽ tự động chuyển sang **Kho cách ly (`vault`)**.
2. **Ngưỡng `recycle_cap_bytes` = 512 MiB:**
   - Các tệp hoặc thư mục có kích thước lớn hơn 512 MiB sẽ đi thẳng vào Kho cách ly, không bao giờ mạo hiểm gửi qua Thùng rác.
3. **Xác minh sau (Post-Verification):**
   - Mọi lô gửi vào Thùng rác đều được đối chiếu lại; mục không tìm thấy sẽ mang trạng thái `unverified` (`E-QUA-009`).
4. **Vị trí Kho cách ly:**
   - Nếu không tạo được ở gốc `<ổ>:/$MyOffice.Quarantine/` (do quyền hạn User thường trên `C:`), hệ thống fallback sang `%LOCALAPPDATA%/MyOffice/vault` nếu cùng nằm trên ổ `C:`. Tuyệt đối không sao chép chéo ổ (`E-QUA-010`).
