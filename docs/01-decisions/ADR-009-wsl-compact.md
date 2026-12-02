# ADR-009 — Thu gọn đĩa ảo WSL2 an toàn (`wsl-compact`)

- **Trạng thái:** Chấp nhận (S07-T01 · 2026-11-18)
- **Liên quan:** Spec S07, [ADR-002](ADR-002-workspace.md), [ADR-004](ADR-004-mft-helper.md), [ADR-005](ADR-005-action-engine.md), [helper-protocol.md](../03-contracts/helper-protocol.md), [error-codes.md](../03-contracts/error-codes.md)

---

## 1. Bối cảnh
Đĩa ảo WSL2 (`ext4.vhdx`) hoạt động theo cơ chế cấp phát động (dynamically expanding): kích thước tệp tự tăng khi Linux ghi dữ liệu, nhưng **không tự co lại** khi người dùng xóa tệp bên trong Linux. Sau thời gian dài phát triển phần mềm, tệp `.vhdx` có thể chiếm giữ hàng chục đến hàng trăm GB trên ổ đĩa Windows máy chủ.

Trong phiên bản mã nguồn cũ của OmniCleaner, chức năng dọn WSL đã gọi lệnh cực kỳ nguy hiểm:
`wsl --manage <name> --set-sparse true --allow-unsafe`
và tự ý ghi `sparseVhd=true` vào `%USERPROFILE%\.wslconfig`. Cả Microsoft và cộng đồng kỹ thuật đều cảnh báo chế độ sparse có thể gây **hỏng cấu trúc hệ điều hành và dữ liệu người dùng**.

OmniCleaner cần một giải pháp thu gọn đĩa ảo an toàn, độc lập với phiên bản Windows (hỗ trợ cả Windows Home không có Hyper-V), không làm mất dữ liệu và tuân thủ tuyệt đối các nguyên tắc an toàn của Charter.

---

## 2. Quyết định Thiết kế

| Quyết định | Lý do & Lợi ích |
|---|---|
| **Cấm tuyệt đối chế độ Sparse và cờ `--allow-unsafe`** | Tránh nguy cơ hỏng hệ thống tệp và dữ liệu của người dùng. Kiểm toán tĩnh `cargo xtask check` tự động dò quét để chặn đứng chuỗi này. |
| **Dùng lệnh chuẩn `diskpart compact vdisk`** | Hoạt động trên mọi phiên bản Windows kể cả Windows 11 Home; lệnh PowerShell `Optimize-VHD` đòi hỏi module Hyper-V vốn không có trên bản Home. |
| **Chặn đĩa đã có cờ Sparse (`E-WSL-003`)** | `diskpart` và `Optimize-VHD` từ chối đĩa sparse; người dùng được hướng dẫn chủ động chuyển về thường bằng `wsl --manage <tên> --set-sparse false` nếu muốn compact. |
| **Quy trình 3 bước chặt chẽ:**<br>1. `fstrim -av` trong distro<br>2. `wsl.exe --shutdown`<br>3. `diskpart compact vdisk` | `fstrim` giải phóng các khối trống bên trong ext4; `wsl --shutdown` bảo đảm đĩa không bị khóa; `compact vdisk` thu hồi không gian vật lý từ phía Windows. |
| **Helper một lần (`wsl-compact`), tách biệt khỏi daemon thường trú S03** | Thao tác thu gọn đĩa diễn ra rất hiếm khi; tách biệt một lần qua UAC giúp giữ helper thường trú S03 ở mức tối thiểu quyền và lệnh, thu hẹp bề mặt tấn công. |
| **Helper Zero-Trust về đường dẫn (chỉ nhận GUID)** | Helper chỉ nhận `distro_guid` từ app, tự tra cứu registry `HKCU\Software\Microsoft\Windows\CurrentVersion\Lxss` để lấy `BasePath`, bắt buộc tên tệp kết thúc bằng `ext4.vhdx`, kiểm tra chữ ký `vhdxfile`. App không thể chỉ định đường dẫn tệp tùy ý. |
| **Truyền lệnh `diskpart` qua `stdin`, helper không ghi tệp đĩa tạm** | Tuân thủ tuyệt đối nguyên tắc helper không ghi tệp; lệnh được nạp thẳng qua stream stdin của tiến trình `diskpart.exe`. |
| **Bảo đảm Detach sau cùng trong mọi trường hợp** | Luôn chạy chuỗi lệnh `detach vdisk` sau khi hoàn thành hoặc khi phát sinh lỗi, tránh đĩa bị treo ở trạng thái gắn kết. |
| **Nâng quyền UAC trước, tắt WSL sau** | Nếu người dùng từ chối UAC (`E-WSL-009`), môi trường WSL và các tiến trình làm việc của người dùng chưa bị tắt oan. |
| **Bất biến không thể hủy trong pha Compact** | Đang compact mà dừng đột ngột có thể làm hỏng tệp đĩa ảo; vô hiệu hóa nút hủy trên UI và đóng app không terminate tiến trình `diskpart`. |
| **Docker Desktop chỉ hiển thị thông tin** | Docker quản lý đĩa ảo theo cơ chế riêng; can thiệp từ bên ngoài dễ gây lỗi container engine; khuyên dùng công cụ dọn dẹp chính chủ của Docker Desktop. |
| **Kiểm tra sau nghiêm ngặt (Post-verification)** | Xác minh lại chữ ký `vhdxfile`, kích thước sau không lớn hơn kích thước trước và tệp mở lại được bình thường; nếu sai báo `E-WSL-008`. |

---

## 3. Rủi ro & Giới hạn Ghi nhận
1. **Mất điện hoặc sự cố phần cứng trong lúc `diskpart` compact:** Đây là rủi ro vật lý ngoài tầm kiểm soát của phần mềm; biện pháp phòng vệ cốt lõi là hiển thị cảnh báo đỏ bắt buộc trên giao diện, yêu cầu cắm sạc laptop và khuyến nghị sao lưu trước khi thực hiện.
2. **Nhiều bản phân phối WSL cùng tồn tại:** Do lệnh `wsl --shutdown` sẽ tắt toàn bộ hệ thống WSL, app hiển thị cảnh báo rõ ràng và xử lý từng distro một cách tuần tự.
3. **Mã hóa đầu ra `wsl.exe`:** `wsl.exe` có thể xuất dữ liệu dạng UTF-16LE hoặc UTF-8 tùy thuộc ngữ cảnh; hệ thống tích hợp bộ giải mã kép hỗ trợ cả hai định dạng mà không dựa vào việc phân tích văn bản tiếng Anh để tránh lỗi trên Windows tiếng Việt.
