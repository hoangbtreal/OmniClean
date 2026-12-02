# S11 Probe Report: Khảo sát Registry Uninstall & Đối chiếu Ứng dụng và Tàn dư V2

- **Thời gian thực hiện:** 2026-11-25
- **Mục tiêu:** Kiểm chứng cấu trúc khóa `Uninstall` thực tế trên máy Windows và đối chiếu với tính năng «Ứng dụng & Tàn dư» hiện có.

---

## 1. Kết quả thăm dò Registry Uninstall (Chỉ đọc)

| Nhánh Registry | Số khóa tìm thấy | Ghi chú cấu trúc thực tế |
|---|---:|---|
| `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall` | 71 | Có đầy đủ `DisplayName`, `UninstallString`, `InstallLocation` (có thể có hoặc không có `\` ở cuối), `EstimatedSize` (KiB), `NoRemove`. |
| `HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall` | 69 | Chứa các ứng dụng 32-bit hoặc bộ cài Visual Studio / công cụ bổ trợ; một số mục có `InstallLocation` rỗng. |
| `HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall` | 0 | Sẵn sàng dùng cho ứng dụng cài theo người dùng và ứng dụng thử nghiệm `MyOfficeTestApp`. |

---

## 2. Đối chiếu với «Ứng dụng & Tàn dư» hiện có (`src-tauri/src/core/leftovers/mod.rs`)

- **Hành vi hiện tại:** `scan_application_leftovers` chỉ đọc tên `DisplayName` trong Registry rồi quét `%LOCALAPPDATA%`, `%APPDATA%`, `%ProgramData%` bằng **khớp chuỗi gần đúng** (`contains`). Nó **không** liệt kê ứng dụng để gỡ, **không** gọi trình gỡ cài đặt gốc, và **không** xóa Registry.
- **Kết luận chuyển đổi:** Không có xung đột xóa Registry. S11 thay thế có kiểm soát bằng cờ `uninstall_v2`, bổ sung điều phối trình gỡ gốc an toàn qua `ShellExecuteExW`, khớp tên chính xác cho tàn dư tệp và đi qua Kho Cách Ly S04.
