---
id: myoffice-goals
type: goal-and-requirements
status: draft
title: MyOffice — mục tiêu và yêu cầu
---

## Goal

MyOffice hướng tới khách hàng bên ngoài cần hiểu dữ liệu nào đang chiếm dung lượng máy tính và tìm file/folder nhanh, trước khi tự quyết định cách xử lý. Các yêu cầu dưới đây đã được người dùng xác nhận trong chat tiếp quản; đây là mục tiêu sản phẩm, không phải chứng nhận source hiện tại đã đáp ứng. Spec giữ `draft` cho đến khi người dùng review nội dung.

## Scope

- Báo cáo ứng viên rác thông thường, rác lập trình và tệp lớn; không mặc định ứng viên là an toàn để xóa.
- Index file/folder toàn máy để tra cứu tên/đường dẫn/thuộc tính, lập bản đồ dung lượng và theo dõi thay đổi giữa các lần index.
- Chỉ dùng metadata để báo **nghi trùng**. Không hash hoặc đọc nội dung tệp để kết luận giống nhau; metadata trùng không chứng minh nội dung trùng.
- **Cleaner/index chỉ báo cáo**: không xóa, chuyển vào thùng rác/cách ly, co ổ WSL, sửa cấu hình hệ thống hay tự dọn nền.
- Doc Studio đối chiếu tài liệu gốc vừa mở với các sửa đổi người dùng chấp nhận trong cùng phiên; không mặc định so hai file DOCX bất kỳ. Hợp đồng semantic và bảo toàn bản lưu đang được nghiên cứu tại `myoffice-task-doc-studio`.
- Từ điển chuyên ngành cá nhân gồm whitelist và ánh xạ biến thể → thuật ngữ chuẩn để gợi ý; không tự sửa nội dung.

## Non-goals

Index toàn máy không tìm kiếm trong nội dung hoặc đọc nội dung để xác minh tệp trùng. Hợp đồng metadata-only không cấm Doc Studio đọc tài liệu do người dùng chủ động chọn, nhưng không cấp quyền đọc nội dung ngoài tài liệu đó. Doc Studio đã được bổ sung vào phạm vi nghiên cứu/spec; chưa có quyền implementation hay thao tác tài liệu thật. AI/model và giấy phép chưa có yêu cầu triển khai được duyệt; giữ nguyên code hiện có.

## Meaning of whole-machine indexing

“Toàn máy” là phạm vi sản phẩm được xác nhận, không phải quyền cho agent quét máy đang làm việc hoặc quyền vượt ACL. Loại ổ (cố định/rời/mạng), ngoại lệ riêng tư, xử lý reparse point, ngân sách tài nguyên và chính sách lưu giữ lịch sử chưa được chốt; chưa có hợp đồng thực thi cho các trường hợp này.

## Verification boundary

Bằng chứng hiện tại chỉ là khảo sát tĩnh. Không chạy ứng dụng, build/test, quét máy, thao tác giấy phép hoặc deploy. MYOFFICE-SPEC-01 đã cho tạo năm spec draft. MYOFFICE-UPGRADE-01 bổ sung quyền tạo ba TASK draft, hai HTML mockup và cập nhật goal/architecture; không cấp quyền implementation, queue/worker, stage/commit. Ranh giới kỹ thuật hiện hành và các khoảng cách nằm tại `myoffice-architecture`.
