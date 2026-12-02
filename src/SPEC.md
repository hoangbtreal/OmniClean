---
id: myoffice-frontend
type: module-design
status: draft
title: MyOffice — frontend
parent: myoffice-architecture
---

## Responsibility

Frontend React trình bày kết quả scan, cây dung lượng, lịch sử và lựa chọn thao tác qua Tauri IPC. `App.tsx` hiện gộp nhiều nhóm chức năng; sự hiện diện của trang hoặc nút không chứng minh tính năng đã chạy đúng. Ranh giới này suy ra từ source, chưa được tác giả xác nhận về chủ đích thiết kế.

## Boundary

Quan hệ phụ thuộc nằm tại `myoffice-architecture`; yêu cầu sản phẩm nằm tại `myoffice-goals`. UI không phải biên kiểm soát quyền: ẩn nút hoặc dialog xác nhận không thể thay thế cưỡng chế chính sách ở command backend.

## Observed limitations

`App.tsx:177` gọi scan smart-clean và `:179` chọn sẵn toàn bộ ứng viên; `:200` gọi thực thi dọn dẹp. Cây dung lượng và dev scan dùng đường dẫn cố định (`:219`, `:234`). Treemap còn cung cấp mở Explorer/xóa (`components/treemap/TreemapCanvas.tsx:430`, `:506`). Chưa xác minh runtime hoặc tính đầy đủ của error/loading/cancellation states.

Chưa thấy luồng tra cứu index metadata toàn máy hoặc so sánh thay đổi từng file trong UI đã khảo sát. Không coi các màn hình tìm kiếm nội dung/DOCX/AI hiện có là yêu cầu bổ sung đã được duyệt.
