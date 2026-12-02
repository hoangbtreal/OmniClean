---
id: myoffice-storage
type: submodule-design
status: draft
title: MyOffice — snapshot và audit storage
parent: myoffice-backend
---

## Responsibility

Storage SQLite hiện lưu snapshot dung lượng ổ đĩa kèm cây JSON và biên nhận cleanup. Đây là state cục bộ của ứng dụng, không phải index từng file. Nhận định dựa trên `db.rs:52`; chưa xác nhận chủ đích thiết kế hoặc tính đúng runtime.

## Boundary

Storage nhận dữ liệu từ caller, không tự scan filesystem hoặc điều khiển UI/hệ thống. Vị trí trong kiến trúc và cạnh phụ thuộc được ghi tại `myoffice-architecture`. Chính sách index và lịch sử mới chưa được quyết định bằng tài liệu này.

## Existing persistence contract

`get_db_path` tạo thư mục dưới LOCALAPPDATA/MyOffice; fallback là C:\\Temp/MyOffice (`db.rs:35`). `open_db` mở/tạo DB, bật WAL và khởi tạo schema (`:42`). Vì vậy getter snapshot/audit không bảo đảm zero-write.

Snapshot lưu tổng/free/used và `tree_json`, nhưng getter snapshot chỉ trả metadata tổng, không trả cây JSON (`:95`). Cleanup audit ghi những phiên đã thao tác; không phải lịch sử thêm/sửa/xóa/di chuyển từng file. Không diễn giải hai loại dữ liệu này thành tính năng theo dõi thay đổi metadata đã được yêu cầu.

## Unsettled contracts

Chưa có quyết định về schema index file/folder, nhận dạng file khi đổi tên, phân biệt lỗi truy cập với xóa thật, retention, xóa lịch sử riêng tư hoặc migration. Yêu cầu theo dõi thay đổi không tự cấp quyền tạo DB mới hay truy cập dữ liệu ngoài phạm vi đã duyệt. Không tạo DB thực hoặc chạy migration trong khảo sát/spec draft.
