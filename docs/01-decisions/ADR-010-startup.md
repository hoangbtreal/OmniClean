# ADR-010 — Quản lý ứng dụng khởi động an toàn và dịch vụ chỉ-đọc (`startup`)

- **Trạng thái:** Chấp nhận (S08-T01 · 2026-11-19)
- **Liên quan:** Spec S08, [ADR-002](ADR-002-workspace.md), [ADR-005](ADR-005-action-engine.md), [startup-history-schema.md](../03-contracts/startup-history-schema.md), [startup-kb-schema.md](../03-contracts/startup-kb-schema.md), [error-codes.md](../03-contracts/error-codes.md), [tauri-commands.md](../03-contracts/tauri-commands.md)

---

## 1. Bối cảnh
Người dùng Windows thường xuyên gặp tình trạng máy tính khởi động chậm do quá nhiều ứng dụng bên thứ ba tự ý thêm mục khởi động tự động. Các công cụ dọn dẹp hệ thống truyền thống thường giải quyết vấn đề này bằng cách **xóa thẳng giá trị** trong các khóa Registry `Run`. Cách tiếp cận này có nhược điểm chí mạng:
- **Mất cấu hình vĩnh viễn:** Người dùng không thể bật lại ứng dụng nếu không cài đặt lại hoặc tự tìm hiểu cú pháp tham số dòng lệnh phức tạp.
- **Rủi ro xóa nhầm:** Xóa nhầm các tiến trình nền của driver âm thanh, bảo mật Windows hoặc bộ gõ tiếng Việt khiến hệ điều hành gặp trục trặc ngay sau lần khởi động kế tiếp.

Trong khi đó, kể từ Windows 8 trở đi, chính công cụ **Task Manager (Trình quản lý tác vụ)** của Microsoft đã áp dụng một cơ chế thông minh và an toàn hơn: **Không bao giờ xóa mục trong `Run`**, mà chỉ gắn cờ nhị phân bật/tắt vào phân nhánh `StartupApproved`.

MyOffice OmniCleaner Bước S08 chọn triển khai chuẩn hóa theo phương pháp này, kết hợp cơ sở tri thức (Knowledge Base) nhúng sẵn để bảo vệ an toàn cho người dùng bình dân.

---

## 2. Quyết định Thiết kế

| Quyết định | Lý do & Lợi ích |
|---|---|
| **Bật/Tắt bằng cờ `StartupApproved`, tuyệt đối không xóa mục `Run`** | Giữ nguyên vẹn đường dẫn, tham số dòng lệnh và cấu hình của nhà phát triển. Bật lại tức thì mà không cần cài đặt lại phần mềm. |
| **Giá trị nhị phân 12-byte chuẩn Windows** | DWORD đầu `0x02` hoặc `0x06` là Bật; `0x03` là Tắt kèm 8 byte Windows `FILETIME` ghi mốc thời gian tắt. DWORD lạ được gắn trạng thái `unknown` và chặn thay đổi để bảo toàn dữ liệu lạ. |
| **Không yêu cầu quyền Administrator (Zero Elevation)** | Toàn bộ thao tác ghi cờ thực hiện trong phân nhánh `HKEY_CURRENT_USER`. Ứng dụng chạy quyền người dùng thông thường, bảo vệ nguyên tắc đặc quyền tối thiểu. |
| **Mục nguồn HKLM: Thao tác ghi đè theo người dùng tại HKCU** | Nếu cờ HKCU có hiệu lực ghi đè mục HKLM (xác minh ở T02), người dùng có thể tắt mục HKLM mà không cần Admin. Nếu Windows không tôn trọng cờ này, mục HKLM sẽ được cố định là chỉ-đọc (`can_toggle = false`, `E-STU-004`). |
| **Không dùng Windows System Restore Point** | System Restore Point chỉ phục hồi registry hệ thống, không phục hồi dữ liệu cá nhân, thường bị tắt sẵn trên Windows hiện đại và bắt buộc quyền Administrator. Thay thế bằng sổ nhật ký lịch sử riêng của OmniCleaner. |
| **Sổ nhật ký lịch sử nguyên tử & Hoàn tác độc lập (`startup-history.json`)** | Lưu tối đa 1.000 bản ghi thay đổi nguyên tử (`.tmp` &rarr; rename), lưu cặp byte cũ/mới (`old_bytes`/`new_bytes`), hỗ trợ lệnh `startup_undo` khôi phục chính xác trạng thái trước đó. |
| **Bảng tri thức nhúng tĩnh (`startup-kb.json`) & Bảo vệ bất biến `keep`** | Nhận diện ứng dụng theo tên tệp thực thi (không phân biệt hoa thường). Khóa cứng mọi tiến trình thuộc danh mục `keep` (âm thanh, bảo mật, bộ gõ tiếng Việt...), kiên quyết chặn tắt với mã lỗi `E-STU-001`. |
| **Chọn sẵn an toàn (Safe-only auto-selection)** | Khi người dùng muốn dọn nhanh, hệ thống chỉ chọn sẵn các mục được bảng tri thức xác nhận là `safe`. Các mục `tradeoff` và `unknown` không bao giờ được chọn sẵn. |
| **Hàng rào kiểm tra trạng thái (`expected_state`)** | Đọc lại giá trị registry thực tế ngay trước khi ghi và so sánh với `expected_state`; nếu có ứng dụng khác thay đổi ngoài luồng, từ chối với mã lỗi `E-STU-003`. |
| **Dịch vụ Windows & Tác vụ lập lịch CHỈ-ĐỌC** | Đổi kiểu khởi động dịch vụ tiềm ẩn nguy cơ làm hỏng Windows hoặc driver phần cứng và đòi hỏi Admin. S08 chỉ liệt kê minh bạch để người dùng theo dõi; tuyệt đối không cung cấp bất kỳ API ghi/sửa/tắt dịch vụ nào. |
| **Kiểm toán an toàn tĩnh qua `cargo xtask check`** | Quét tự động mã nguồn, chặn đứng mọi lời gọi xóa giá trị `Run`, chặn ghi ngoài 3 khóa `StartupApproved` cho phép, và chặn các API thay đổi dịch vụ (`ChangeServiceConfig`, `ControlService`, `DeleteService`). |

---

## 3. Rủi ro & Giới hạn Ghi nhận
1. **Phần mềm bên thứ ba tự đăng ký lại vào `Run`:** Một số ứng dụng (ví dụ các trình cập nhật ngầm) có thể tự ghi lại giá trị vào `Run` khi chúng được mở thủ công. Khi đó, lần quét tiếp theo của OmniCleaner sẽ phản ánh trạng thái thực tế mới nhất.
2. **Ứng dụng đóng gói MSIX / UWP trên Windows 11:** Ứng dụng cài qua Microsoft Store có cơ chế khởi động riêng trong Package Family. S08 tập trung vào các ứng dụng Desktop truyền thống (Run keys và Startup folders); ứng dụng UWP sẽ được ghi nhận và nghiên cứu ở giai đoạn kế tiếp.
3. **Cờ HKCU đối với mục HKLM:** Khả năng ghi đè phụ thuộc vào phiên bản build Windows; được khảo sát đo lường cụ thể ở T02 để quyết định chính sách `can_toggle`.
