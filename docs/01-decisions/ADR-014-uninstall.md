# ADR-014: Gỡ cài đặt sâu (Deep Uninstaller & Safe Leftovers)

- **Trạng thái:** Được chấp thuận (S11-T01 · 2026-11-25)
- **Thuộc Spec:** S11 (Chế độ đầy đủ G1 -> G5)
- **Tác giả:** Antigravity / NEXUS Orchestrator

---

## 1. Ngữ cảnh

Tính năng «Ứng dụng & Tàn dư» cũ chỉ quét thư mục rác trong AppData bằng khớp chuỗi gần đúng (fuzzy substring) và không hỗ trợ khởi chạy trình gỡ cài đặt gốc của ứng dụng. S11 thiết kế lại hoàn chỉnh luồng Gỡ cài đặt sâu theo nguyên tắc an toàn tối đa.

---

## 2. Các Quyết định Kiến trúc Cốt lõi

| Quyết định | Lý do & Cơ chế bảo vệ |
|---|---|
| **Chỉ chạy trình gỡ gốc qua `ShellExecuteExW`** | Không tự đoán cấu trúc ứng dụng để xóa thẳng. Tách rõ `lpFile` và `lpParameters`, cấm tuyệt đối `cmd /c` hoặc ghép chuỗi qua shell. `ShellExecuteExW` tự kích hoạt UAC khi trình gỡ cần Admin, giữ ứng dụng chính chạy ở quyền người dùng thường (Bất biến 5). |
| **Chặn trình thông dịch script** | Từ chối (`E-UNI-003`) mọi lệnh gỡ gọi `cmd`, `powershell`, `pwsh`, `wscript`, `cscript`, `mshta`, `rundll32`, `regsvr32`. |
| **Phân tích lệnh theo tiền tố dài dần** | Xử lý chuẩn `UninstallString` có dấu cách nhưng thiếu dấu ngoặc kép; MSI (`WindowsInstaller = 1`) luôn chạy `msiexec.exe /x {GUID}` lấy từ tên khóa. |
| **Không xóa Registry** | Module `uninstall` chỉ đọc Registry (HKLM 64/32-bit, HKCU). Các khóa còn sót sau gỡ chỉ được liệt kê cho người dùng xem. |
| **Chỉ quét tàn dư khi khóa Uninstall đã biến mất** | Hoặc khi người dùng xác nhận thủ công («Tôi đã gỡ xong»). Không bao giờ kết thúc tiến trình trình gỡ thay người dùng. |
| **Khớp tên chính xác cho thư mục tàn dư** | Tuyệt đối không khớp chuỗi gần đúng. Chỉ quét trong các vị trí cho phép; thư mục trong `AppData`/`ProgramData` không chọn sẵn, luôn đi qua Kho Cách Ly (S04 `policy = vault`). |
