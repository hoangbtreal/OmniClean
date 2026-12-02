---
id: myoffice-architecture
type: architecture-design
status: draft
title: MyOffice — kiến trúc quan sát và ranh giới an toàn
parent: myoffice-goals
---

## Drivers

`myoffice-goals` sở hữu yêu cầu sản phẩm đã xác nhận. Tài liệu này ghi kiến trúc quan sát bằng source, không chứng nhận runtime và không phê duyệt thay đổi kiến trúc.

## Observed topology

React 18/TypeScript chạy qua Vite 5, gọi Tauri 2 IPC tới Rust (`package.json`, `src/main.tsx`, `src-tauri/src/main.rs`). Backend phân chia command adapter, core scanner/developer/cleaner/storage và các utility Windows/WSL/duplicate cũ. Cấu trúc này được suy ra từ source, chưa được tác giả xác nhận về chủ đích thiết kế.

Frontend (`myoffice-frontend`) gọi backend (`myoffice-backend`) qua IPC, không trực tiếp dùng SQLite. Backend gọi storage (`myoffice-storage`) để đọc/ghi snapshot và audit; storage không điều khiển UI hoặc scheduler. Các dependency này là cạnh hiện có, không phải thiết kế một index mới.

## Safety gaps against confirmed intent

- IPC và UI vẫn cung cấp tác vụ xóa/co WSL (`src-tauri/src/commands.rs:76`, `:154`; `src/App.tsx:200`); chưa có report-only gate được cưỡng chế tại backend.
- `scan_wsl_distros` gọi hàm ghi đè `.wslconfig`, bỏ qua lỗi ghi (`commands.rs:66`; `cleanup/wsl_docker.rs:15`). Nhãn scan không bảo đảm chỉ đọc.
- Getter history có thể tạo thư mục/DB/schema và bật WAL (`core/storage/db.rs:35`, `:42`, `:95`). Phải phân biệt đọc dữ liệu khách hàng với ghi state của ứng dụng; chính sách state cho index mới chưa được duyệt.
- Duplicate detector hiện đọc nội dung để hash (`cleanup/duplicates.rs:31`, `:40`), trái lựa chọn metadata-only cho tính năng mục tiêu.
- Một số luồng hardcode C:\\ hoặc D:\\SEMAS; chưa thấy hợp đồng enumerate toàn bộ volume (`commands.rs:23`; `src/App.tsx:219`, `:234`).

Không khoảng cách nào trên đã được sửa bởi việc tạo spec.

## Indexing boundary

Scanner hiện trả cây thư mục tổng hợp, không phải bản ghi index từng file (`core/scanner/walker.rs:7`). Storage hiện lưu snapshot dung lượng và cleanup audit; chưa thấy schema index metadata hay lịch sử thay đổi từng file (`myoffice-storage`). Chưa quyết định dùng engine/schema mới, native watcher hoặc lịch quét nền. Không suy diễn snapshot hiện có thành file-change history.

## Takeover boundary

Root duy nhất là `D:/SEMAS/myoffice`. Hồ sơ takeover cũ ghi chưa nối Antigravity cho MyOffice; người dùng đã cập nhật rằng bridge/MCP hiện đã hoàn thành. Chưa có kết quả tool xác minh workspace và identity trong phiên này, nên không kết luận kênh đã sẵn sàng hoặc phải xây lại. Trạng thái bằng chứng và gate bàn giao được sở hữu bởi `myoffice-task-antigravity-handoff`.

Không dùng queue, grants, worker hoặc deployment Frappe của GARA; không coi status DONE của worker là bằng chứng nghiệm thu độc lập. Thay đổi giao thức hoặc tooling ngoài root cần duyệt riêng.

## Scoped upgrade research

`myoffice-task-clean-rules-leftovers` ghi bằng chứng và hợp đồng cần chốt cho rule age/exclusions và nhận diện Leftovers. `myoffice-task-doc-studio` sở hữu yêu cầu Before/After và từ điển mới; chưa có quyết định đưa model AI, dịch vụ ngoài hoặc UI library vào ứng dụng. Việc bổ sung phạm vi tài liệu không làm thay đổi source hay biến các khoảng cách đã nêu thành tính năng được xác minh.
