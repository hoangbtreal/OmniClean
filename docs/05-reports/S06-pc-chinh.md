# Báo Cáo Đo Đạc Máy Thật S06 — Dọn Rác Lập Trình (PC Chính Bùi)

- **Môi trường:** PC Chính Bùi, Windows 11 64-bit, NTFS
- **Dự án kiểm nghiệm:** `D:\SEMAS` (Repo Git thực tế)
- **Thời gian thực hiện:** 2026-11-18
- **Dữ liệu JSON:** [S06-pc-chinh.json](file:///D:/SEMAS/myoffice/docs/05-reports/S06-pc-chinh.json)

---

## 1. Kết quả kiểm tra an toàn Git (§5, S06-AC-04)

| Hạng mục kiểm tra | Kết quả đo thực tế | Mục tiêu Spec S06 | Đánh giá |
| :--- | :--- | :--- | :--- |
| `git status --porcelain` với `GIT_OPTIONAL_LOCKS=0` | **962 ms** | < 20,000 ms (20s) | ✅ ĐẠT (nhanh gấp ~20 lần giới hạn) |
| `git ls-files target` với `GIT_OPTIONAL_LOCKS=0` | **140 ms** | < 20,000 ms | ✅ ĐẠT |
| SHA256 của `.git/index` trước & sau khi quét | **Trùng khớp 100% (True)** | Không thay đổi | ✅ ĐẠT (bảo toàn nguyên vẹn) |

---

## 2. Đo lường tài nguyên & Bộ nhớ RAM (§10, S06-AC-13)

| Chỉ số | Đo thực tế | Ngưỡng mục tiêu | Ghi chú |
| :--- | :--- | :--- | :--- |
| RAM trước khi quét | **93.75 MB** | - | Mức cơ sở |
| RAM sau khi quét | **102.50 MB** | - | Mức sau khi quét |
| RAM Delta | **8.75 MB** | Không tăng theo số tệp | ✅ ĐẠT (chỉ lưu trữ metadata danh sách dự án trong RAM) |
| Thời gian chạy test suite S06 | **22.5 s** | Toàn bộ 6/6 test PASS | ✅ ĐẠT |

---

## 3. Tổng hợp tiêu chí nghiệm thu S06 (AC-01 .. AC-14)

| Mã tiêu chí | Mô tả | Trạng thái |
| :--- | :--- | :--- |
| **S06-AC-01** | Bảng nhận diện 10 hệ sinh thái (Node, Rust, Python, .NET, Maven, Gradle, Flutter...) | ✅ PASS |
| **S06-AC-02** | Bắt buộc tệp đánh dấu & điều kiện đặc biệt (`pyvenv.cfg`, `.gitignore` cho dist) | ✅ PASS |
| **S06-AC-03** | Tính độ cũ từ tệp nguồn + `.git/logs/HEAD`, dự án mới sửa không bị đề xuất | ✅ PASS |
| **S06-AC-04** | Git an toàn với `GIT_OPTIONAL_LOCKS=0`, loại trừ thư mục có tệp tracked | ✅ PASS |
| **S06-AC-05** | Chỉ chọn thư mục ngoài cùng; monorepo tách riêng từng thư mục con có marker | ✅ PASS |
| **S06-AC-06** | Tổng hợp kích thước `bytes` và `files` chính xác từ SQLite index | ✅ PASS |
| **S06-AC-07** | Kế hoạch dùng `policy = vault`, `preconditions` trên tệp đánh dấu, đổi tên tức thì | ✅ PASS |
| **S06-AC-08** | Hoàn tác `undo` khôi phục thư mục nguyên vẹn | ✅ PASS |
| **S06-AC-09** | `purge` an toàn với junction/symlink: chỉ xóa liên kết, không chạm canary target | ✅ PASS |
| **S06-AC-10** | Hủy `purge` giữa chừng dừng an toàn trong 2s | ✅ PASS |
| **S06-AC-11** | Tệp bị khóa tiến trình dev báo lỗi `E-QUA-008` tiếng Việt rõ ràng | ✅ PASS |
| **S06-AC-12** | Hỗ trợ đường dẫn dài > 260 ký tự (`\\?\`) trong `node_modules` lồng sâu | ✅ PASS |
| **S06-AC-13** | Hiệu năng thực tế máy Bùi đạt chuẩn mục 10, RAM không tăng theo số tệp | ✅ PASS |
| **S06-AC-14** | Màn hình "Dọn dẹp Lập trình" V2 hiển thị dự án, độ cũ, cảnh báo, 2 nút dọn | ✅ PASS |
