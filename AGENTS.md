# AGENTS.md — đọc trước khi làm bất cứ việc gì

Dự án: OmniCleaner (Windows, Tauri v2, lõi Rust).
Vai trò của bạn do Bùi giao trong prompt. Bạn KHÔNG quyết định phạm vi.

## Thứ tự đọc
1. docs/00-charter.md
2. docs/STATE.md
3. docs/07-conventions.md
4. docs/glossary.md
5. Spec + contract + task packet của bước được giao

## 8 bất biến (chi tiết ở charter)
1. Không xóa cứng dữ liệu người dùng; xóa đi qua quarantine/Recycle Bin, có manifest hoàn tác.
2. Luôn dry-run trước khi xóa; byte báo cáo khớp byte thực (sai số tối đa 1%).
3. DB index chỉ nằm ổ cục bộ; từ chối đường dẫn mạng.
4. Whitelist hệ thống mặc định chặn; không động tới tệp OneDrive chỉ-có-trên-cloud.
5. App chính không chạy Admin; việc cần quyền cao đi qua helper riêng.
6. Tệp khóa, symlink/junction loop, đường dẫn dài phải được xử lý; không treo, không lỗi im lặng.
7. Số liệu hiệu năng đo trên máy thật, ghi vào docs/05-reports/.
8. storage-core không phụ thuộc UI.

## Lệnh
- Kiểm tra toàn bộ: cargo xtask check   (phải xanh trước khi báo xong)

## Việc cấm
- Sửa spec đã đóng băng, contract hoặc ADR.
- Thêm dependency ngoài allowlist (ADR-002).
- Gọi hàm xóa tệp ngoài module storage_core::quarantine.
- unwrap / expect / panic ngoài test.
- Thêm tính năng ngoài spec; đổi tên công khai mà spec không nói.
- Chạy test phá hủy ngoài thư mục sandbox.

## Quy tắc dừng
Mơ hồ, mâu thuẫn, không khả thi, hoặc cần quyết định ngoài spec:
DỪNG, ghi Spec Question vào báo cáo, không tự đoán.

## Kết thúc phiên
- cargo xtask check xanh.
- Viết báo cáo theo mẫu trong docs/05-reports/.
- Ghi docs/08-session-log/, cập nhật docs/STATE.md.
- Không tự tuyên bố hoàn thành khi còn tiêu chí chưa đạt.

