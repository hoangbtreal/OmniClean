# CR-002 — Nâng bước S03 từ chế độ GỌN lên chế độ ĐẦY ĐỦ

- **Trạng thái:** **Đã duyệt** (Bùi phê duyệt ngày 12/11/2026 cùng Spec S03-v1)
- **Bước liên quan:** `S03`
- **Phạm vi tác động:** Quy trình phát triển, yêu cầu kiểm thử và cổng kiểm soát bảo mật của S03

---

## 1. Bối cảnh
Theo Điều lệ dự án (`docs/00-charter.md`), bước S03 ban đầu được dự kiến ở chế độ GỌN (Light mode) với giả định cập nhật delta từ USN Journal là một tính năng tối ưu trải nghiệm đọc đơn giản.

Tuy nhiên, trong quá trình thiết kế chi tiết bước S02 và S03, để tối ưu trải nghiệm quét lại và làm mới (dưới 2 giây khi không có thay đổi, dưới 10 giây sau 24h) đồng thời chỉ yêu cầu đúng **một hộp thoại UAC cho mỗi phiên làm việc**, kiến trúc đã chọn chuyển `elevated-helper` thành **tiến trình thường trú có quyền cao (Administrator)**.

## 2. Lý do nâng lên chế độ ĐẦY ĐỦ
1. **Tiến trình quyền cao thường trú:** Helper quyền Admin chạy xuyên suốt phiên làm việc của người dùng là bề mặt tấn công tiềm ẩn lớn nhất của sản phẩm nếu bị lạm dụng hoặc khai thác leo thang đặc quyền.
2. **Yêu cầu kiểm soát nghiêm ngặt:** Cần thiết lập các hàng rào an toàn tuyệt đối:
   - Helper chỉ đọc, cấm mọi thao tác tạo, ghi, hoặc xóa tệp.
   - App tạo Named Pipe và là bên ghi SQLite duy nhất.
   - Xác thực hai chiều 4 bước (ACL SID, PID, Image Path, Handshake).
   - Cơ chế tự hủy khi nhàn rỗi (10 phút) hoặc khi App cha đóng.
3. **Tuân thủ quy trình ĐẦY ĐỦ:** Mọi thay đổi kiến trúc và mã nguồn liên quan đến tiến trình quyền cao phải trải qua đầy đủ các cổng: Lập plan G3, viết test AC trước/cùng lúc, đo đạc nghiệm thu trên môi trường thật (G4/G5).

## 3. Quyết định
- Chuyển `S03` sang chế độ **ĐẦY ĐỦ (Full mode)**.
- Mọi tiêu chí từ `S03-AC-01` đến `S03-AC-16` phải được kiểm chứng đầy đủ bằng automated test và kiểm thử trên máy thật.
