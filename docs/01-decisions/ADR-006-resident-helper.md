# ADR-006 — Kiến trúc Helper thường trú, IPC Named Pipe và USN Journal Delta

- **Trạng thái:** Chấp nhận (S03-T01 · 2026-11-12)
- **Liên quan:** Spec S03 (§5, §6, §7, §9), [ADR-004](ADR-004-mft-helper.md), [CR-002](../06-changes/CR-002-s03-full-mode.md), [CR-003](../06-changes/CR-003-helper-pipe.md), [helper-protocol.md](../03-contracts/helper-protocol.md)

---

## 1. Bối cảnh
Sau lần quét toàn bộ MFT ở S02, việc quét lại ổ đĩa tốn từ vài giây đến hàng chục giây. Nhằm mang lại trải nghiệm làm mới tức thì (dưới 2 giây khi không đổi, dưới 10 giây sau 24h làm việc) mà chỉ cần yêu cầu **một hộp thoại UAC duy nhất trong suốt phiên làm việc của ứng dụng**, S03 thiết kế `elevated-helper` thành một tiến trình thường trú phục vụ App.

Do helper chạy dưới quyền Administrator, kiến trúc phải giải quyết bài toán: vừa truyền dữ liệu hiệu quả, vừa triệt tiêu mọi bề mặt tấn công leo thang đặc quyền.

## 2. Quyết định thiết kế

| Quyết định | Lý do |
| --- | --- |
| **Helper thường trú chỉ trong phiên; tự tắt khi app đóng hoặc nhàn rỗi 10 phút** | Giữ đúng nguyên tắc: 1 UAC mỗi phiên; không để tiến trình quyền cao tồn tại lâu hơn mức cần thiết; không cài đặt Windows Service vĩnh viễn |
| **App tạo Named Pipe server, helper là client kết nối** | App kiểm soát chặt chẽ ai được phép kết nối; pipe dùng cờ `FILE_FLAG_FIRST_PIPE_INSTANCE` chống hijacking |
| **Helper tuyệt đối CHỈ ĐỌC; App là bên ghi DB duy nhất** | Triệt tiêu hoàn toàn rủi ro tấn công leo thang quyền qua symlink/hardlink trong thư mục dữ liệu người dùng (`<data_dir>`). Helper không bao giờ tạo, sửa hoặc xóa tệp |
| **Mọi truy vấn tệp của helper theo `FileId`, không theo đường dẫn; cấm `open_stream`** | Helper dùng `OpenFileById` (`Win32_Storage_FileSystem`) chỉ để hỏi metadata (kích thước, thuộc tính, nlink, thời gian). Không có API nào cho phép đọc nội dung tệp hay mở đường dẫn tùy ý |
| **Giao thức đóng khung nhị phân + JSON UTF-8 (max 8MB)** | Đơn giản, an toàn, có giới hạn kích thước chống cạn kiệt bộ nhớ. Bản ghi truyền theo mảng vị trí để tối ưu tuần tự hóa |
| **Xác thực 4 bước nghiêm ngặt hai chiều** | 1. ACL pipe chỉ SID người dùng hiện tại.<br>2. App kiểm tra PID phía kết nối khớp PID helper và đường dẫn exe là `elevated-helper.exe` cạnh app.<br>3. Helper kiểm tra PID phía server khớp `--parent-pid`.<br>4. Bắt tay giao thức bắt buộc bằng lệnh `hello` đầu tiên |
| **Gộp sự kiện delta theo `FileId`** | Mỗi `FileId` trong một lô delta chỉ lấy trạng thái cuối cùng (xóa hoặc thông tin hiện tại), đảm bảo tính lũy đẳng (idempotent): áp 1 lô nhiều lần cho cùng kết quả |
| **Con trỏ USN lưu trong bảng `meta` của DB index, cùng giao dịch với delta** | Đảm bảo tính nguyên tử: nếu tiến trình bị tắt đột ngột, con trỏ và dữ liệu không bao giờ bị lệch |
| **Con trỏ đầu tiên lấy trước khi quét MFT (`usn_start`)** | Mọi thay đổi phát sinh trên ổ đĩa trong lúc quét MFT sẽ được tự động phát lại ở lần làm mới đầu tiên |
| **Sự kiện liên quan Hardlink (`E-USN-005`) → đặt cờ `dirty_hardlinks` và quét lại** | Hardlink có nhiều tên cho cùng một `FileId`, việc cập nhật từng sự kiện rất dễ sai lệch; quét lại MFT qua S02 vừa nhanh vừa bảo đảm toàn vẹn |
| **Lô delta vượt ngưỡng (>200.000 bản ghi hoặc >5%) → tự động quét lại** | Khi có quá nhiều biến động, việc quét lại MFT nhanh hơn và ít rủi ro hơn việc áp hàng trăm nghìn sự kiện delta |
| **Không tự tạo USN Journal nếu ổ chưa bật** | Tự tạo/bật nhật ký là thay đổi cấu hình volume, vượt quá phạm vi chỉ đọc. Nếu chưa bật thì tự động fallback về quét thường/quét MFT |

## 3. Rủi ro & Giới hạn
- Helper chưa ký số: Khuyến nghị cài đặt vào thư mục `Program Files` và sẽ được ký số chính thức ở bước S09.
- Ổ NTFS có nhật ký quá nhỏ hoặc tắt: Sẽ fallback về quét lại toàn phần và hiển thị thông báo tiếng Việt kèm gợi ý cho người dùng.
