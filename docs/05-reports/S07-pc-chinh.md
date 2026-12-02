# Báo Cáo Thăm Dò Thực Tế Môi Trường WSL2 — S07-T02 (`pc-chinh`)

- **Ngày thăm dò:** 2026-11-18
- **Thiết bị:** `pc-chinh` (Windows 11 Home Single Language 10.0.26200)
- **Thực thi:** Antigravity (NEXUS Orchestrator) — Nhiệm vụ S07-T02 (chỉ đọc, không can thiệp đĩa thật)
- **Dữ liệu JSON chi tiết:** [docs/05-reports/S07-probe.json](file:///D:/SEMAS/myoffice/docs/05-reports/S07-probe.json)

---

## 1. Trả Lời 5 Câu Hỏi Mở (§14 của Spec S07)

| Câu hỏi mở | Kết quả thực tế trên máy Bùi | Đánh giá & Ảnh hưởng thiết kế |
|---|---|---|
| **1. Khóa Registry `Lxss` và tên giá trị** | Khóa `HKCU\Software\Microsoft\Windows\CurrentVersion\Lxss` tồn tại. Các subkeys là các GUID (`{6f1040e8-...}`, `{9974e484-...}`). Các giá trị `DistributionName`, `BasePath`, `Version` hoàn toàn khớp 100% với đặc tả. | `storage-core` và `elevated-helper` duyệt subkey qua Windows Registry API chuẩn xác định. |
| **2. Phiên bản WSL & Đĩa thật** | `WSL version: 2.7.13.0`, `Kernel version: 6.18.33.2-2`.<br>- Distro `Ubuntu`: Đĩa `ext4.vhdx` dung lượng **27.175 GB** (`29,178,724,352` bytes), `is_sparse = false` (đĩa thường).<br>- Distro `docker-desktop`: Đĩa tại `D:\n8n-data\DockerDesktopWSL\main\ext4.vhdx` dung lượng **0.094 GB**, `is_sparse = true`, `is_docker = true`. | Máy Bùi có bản phân phối Ubuntu WSL2 thật cỡ lớn (27 GB), đĩa thường (không sparse), rất thích hợp để kiểm chứng sau này qua mock distro. Đĩa Docker nằm trên ổ D: tùy chọn, cờ sparse được phát hiện chính xác. |
| **3. Mã hóa đầu ra của `wsl.exe`** | Đầu ra khi redirect từ `wsl.exe` là **UTF-16LE** (mỗi ký tự có byte rỗng `\0` xen kẽ). | Bắt buộc phải có bộ giải mã kép UTF-16LE / UTF-8 trong `storage-core::wsl` (khớp tiêu chí `S07-AC-03`). |
| **4. Quyền thực thi của `diskpart.exe`** | Chạy `diskpart.exe` từ quyền người dùng thông thường bị từ chối với lỗi: `The requested operation requires elevation`. | Xác nhận 100% lý do `diskpart` bắt buộc phải được điều phối qua `elevated-helper` (quyền Administrator qua UAC). |
| **5. Tệp cấu hình `.wslconfig`** | Tệp tồn tại tại `C:\Users\DELL\.wslconfig` với nội dung `[wsl2]\n[experimental]\nsparseVhd=true\n`. | Đây là tàn dư từ quy tắc cũ của OmniCleaner trước Bước 0. Spec S07 cấm ghi thêm hoặc tự ý sửa `.wslconfig`. |

---

## 2. Kết Luận Khảo Sát T02
Mọi giả định kiến trúc trong Spec S07 và ADR-009 đều khớp 100% với thực tế hệ thống máy `pc-chinh`. Hệ thống sẵn sàng cho việc triển khai module `storage-core::wsl` ở bước T03.
