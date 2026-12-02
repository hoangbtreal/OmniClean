---
id: myoffice-backend
type: module-design
status: draft
title: MyOffice — backend Tauri
parent: myoffice-architecture
---

## Responsibility

Backend Rust/Tauri đăng ký command cho frontend, gọi scanner và bộ phát hiện ứng viên rác/dev/leftovers, tính cây dung lượng và truy cập state snapshot/audit. Backend hiện cũng chứa xử lý tài liệu, giấy phép và thao tác filesystem/system; những phần đó không được kích hoạt hoặc sửa trong tiếp quản này. Ranh giới được suy ra từ `src/main.rs`, `src/commands.rs` và các module core, chưa xác nhận chủ đích tác giả.

## Boundary

`myoffice-architecture` sở hữu dependency edges và các sai lệch chính sách xuyên module. `myoffice-goals` sở hữu yêu cầu đã chốt. Backend phải là biên cưỡng chế cho hợp đồng mục tiêu, không dựa vào UI để ngăn thao tác ngoài quyền; đây là yêu cầu chưa được source hiện tại đáp ứng.

## Observed scan semantics

Cây scanner tổng hợp dung lượng/số lượng theo thư mục, bỏ symlink trong vòng duyệt trực tiếp; giới hạn độ sâu hiển thị vẫn gọi hàm tính tổng cho cây sâu hơn (`src/core/scanner/walker.rs:16`, `:55`). Điều này chưa chứng minh an toàn reparse point/junction hay giới hạn tài nguyên cho toàn máy.

Developer scanner giới hạn độ sâu và có thể dừng nhánh khi nhận diện artifacts (`src/core/developer/mod.rs:29`, `:99`). Duplicate detector cũ đọc prefix/toàn tệp để hash (`src/cleanup/duplicates.rs:31`, `:40`); không được coi là thực thi hợp đồng nghi-trùng metadata-only mới.

## Execution gaps

Chưa thấy lớp index metadata từng file hoặc hợp đồng cancel/resume, coverage khi gặp lỗi quyền truy cập, file đang thay đổi và volume không sẵn sàng. Không chọn giải pháp hoặc tự đặt chính sách cho các trường hợp chưa chốt. Các đường scan có side effect và command destructive được ghi tập trung tại `myoffice-architecture`; không chạy chúng để khảo sát.
