# ADR-005 — Kiến trúc Action Engine: Kho cách ly, hoàn tác, chạy thử và hàng rào an toàn

- **Trạng thái:** Chấp nhận (S04-T01 · 2026-11-16)
- **Liên quan:** Spec S04 (§5, §7), [manifest-schema.md](../03-contracts/manifest-schema.md), [tauri-commands.md](../03-contracts/tauri-commands.md), [error-codes.md](../03-contracts/error-codes.md)

---

## 1. Bối cảnh
OmniCleaner thực hiện các tác vụ dọn dẹp nguy hiểm (xóa tệp rác, tệp trùng, tàn dư ứng dụng, v.v.). Trước S04, việc xóa được thực hiện rải rác hoặc phó mặc hoàn toàn cho Windows Recycle Bin (`SHFileOperationW` với cờ `FOF_ALLOWUNDO`). Tuy nhiên, theo khảo sát kỹ thuật:
1. Cờ `FOF_ALLOWUNDO` chỉ mang tính khuyến nghị; khi ổ đĩa không hỗ trợ Thùng rác (ổ mạng, ổ di động, hoặc cấu hình tắt Thùng rác) hoặc khi kích thước tệp vượt quá hạn mức Thùng rác, Windows có thể âm thầm xóa vĩnh viễn tệp (`nuke`) khi chạy không có UI (`FOF_NO_UI`).
2. Thiếu cơ chế chạy thử (dry-run) đo đạc chính xác số byte giải phóng trước khi người dùng bấm xác nhận.
3. Thiếu nhật ký ghi trước (Write-Ahead Manifest) để có thể hoàn tác (undo) hoặc phục hồi trạng thái khi ứng dụng bị tắt đột ngột (crash/power outage).

## 2. Quyết định kiến trúc

```
Chọn mục (S05, S06, UI) → plan() [dry-run + hàng rào] → người dùng xem & duyệt
  → execute(plan_id, plan_hash) → ghi manifest TRƯỚC → chuyển từng mục → cập nhật manifest
  → undo(lô)  hoặc  quarantine::purge(lô, xác nhận)
```

| Quyết định | Nội dung và Lý do |
| --- | --- |
| **Lớp hành động duy nhất (Action Engine)** | Mọi chức năng dọn dẹp từ S05 trở đi tuyệt đối không tự gọi hàm xóa của `std::fs`, mà bắt buộc phải thông qua `storage_core::action`. |
| **Hai Backend (Chính sách `auto`)** | Mặc định ưu tiên Thùng rác Windows (nếu ổ cố định, canary đạt trong phiên, kích thước mục ≤ 512 MiB và người dùng không ép dùng kho) để giữ lời hứa «Thùng rác thật». Còn lại chuyển vào Kho cách ly (`vault`). |
| **Kho cách ly đồng ổ (`rename`)** | Kho cách ly nằm cùng ổ tại `<ổ>:/$MyOffice.Quarantine/<batch_id>/`. Thao tác chuyển bằng đổi tên (`rename`), tức thì kể cả với thư mục hàng chục GB; bảo toàn quyền, thuộc tính, streams; tuyệt đối cấm chuyển chéo ổ. |
| **Hàng rào kép (`guard`)** | Kiểm tra 2 lần: lúc lập kế hoạch (`plan`) và ngay trước khi di chuyển từng mục (`execute`). Chặn tuyệt đối thư mục Windows, `Program Files`, gốc ổ, `$Recycle.Bin`, `System Volume Information`, tệp boot hệ thống, tệp giữ chỗ đám mây (bit 2). |
| **Nhật ký ghi trước (Write-Ahead Manifest)** | Ghi file `manifest.json` nguyên tử (`manifest.json.tmp` rồi rename đè) với trạng thái `planned` trước khi di chuyển bất kỳ tệp nào. Khởi động app gọi `recover()` để hòa giải các lô `open` bị gián đoạn. |
| **Toàn vẹn kế hoạch (Plan Integrity)** | Kế hoạch có `plan_id`, băm `plan_hash` (blake3 của nội dung kế hoạch đã chuẩn hóa) và `expires_at` (10 phút). `execute` bắt buộc kiểm tra khớp băm (`E-QUA-004`) và chưa hết hạn (`E-QUA-005`). |
| **Hoàn tác an toàn tuyệt đối không ghi đè (`undo`)** | Đổi tên tệp từ kho về vị trí gốc. Nếu đường dẫn đích đã bị chiếm, đổi tên kèm hậu tố `(khôi phục)` và trả mã cảnh báo `E-QUA-007`. Tự động tạo lại thư mục cha nếu bị xóa. |
| **Xóa vĩnh viễn hạn chế (`purge`)** | Chỉ thực thi trong `quarantine::purge` đối với các mục đã chuyển vào kho (`status = moved`), yêu cầu xác nhận rõ ràng `confirm` từ người dùng sau khi thông báo số byte giải phóng. Đây là điểm duy nhất cùng với `appdata` được gọi hàm xóa của `std::fs`. |
| **Luồng chuyên dụng cho Thùng rác** | Mọi thao tác gọi Thùng rác chạy trên một luồng chuyên dụng (dedicated thread) để tránh lỗi hành vi không xác định khi gọi từ nhiều luồng. |
| **Bảo vệ Canary & Xác minh sau** | Canary tạo tệp 1 byte trong kho gửi vào Thùng rác để kiểm tra khả năng hoạt động trên ổ trong phiên. Sau mỗi lô qua Thùng rác, liệt kê đối chiếu danh sách Thùng rác; nếu thiếu đánh dấu `unverified` (`E-QUA-009`). |
| **Phân quyền ACL kho cách ly bằng SID chuẩn** | Sử dụng lệnh chuẩn `icacls` với các SID độc lập ngôn ngữ Windows (`*S-1-5-18`, `*S-1-5-32-544`) để hạn chế quyền truy cập chỉ cho người dùng hiện tại, SYSTEM và Administrators; nếu thất bại đánh dấu `acl_hardened = false` và phát cảnh báo UI. |

## 3. Hệ quả
- Bất biến 1 và Bất biến 2 của Charter được bảo vệ tuyệt đối: mọi hành động đều có dry-run, có băm đối chiếu sai số, hoàn tác được và không bao giờ tự ý xóa cứng dữ liệu người dùng.
- Hệ thống có khả năng tự phục hồi (crash resilience) cao.
