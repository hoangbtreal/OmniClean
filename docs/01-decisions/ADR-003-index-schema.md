# ADR-003 — Kiến trúc schema index SQLite và luồng ghi

- **Trạng thái:** Chấp nhận (S01-T01 · 2026-11-11)
- **Liên quan:** Spec S01 (§3), [db-schema.md](../03-contracts/db-schema.md), [ADR-002](ADR-002-workspace.md)

---

## 1. Bối cảnh
OmniCleaner hiện quét lại toàn bộ cây thư mục qua `std::fs::read_dir` + `rayon` và bỏ kết quả sau khi đóng phiên (đã đo baseline tại [S00-baseline-pc-chinh.md](../05-reports/S00-baseline-pc-chinh.md): `A cold = 47.55s`, `C warm = 34.29s`, `RAM Private đỉnh = 234–266 MB`, từng sập app ở `B-2`). Cần một bộ index SQLite cục bộ mỗi `volume` để mở app lần hai dưới 1 giây và phục vụ Treemap phân trang theo cấp mà không nạp cả cây vào RAM.

## 2. Quyết định thiết kế

| Quyết định | Lý do |
| --- | --- |
| Tách bảng `dir` (thư mục) và `entry` (tệp); bỏ cờ `is_dir` | Gọn hơn bản nháp v2.0; Treemap và bộ cộng dồn truy vấn hai bảng riêng với chỉ mục tối ưu riêng |
| Chỉ lưu `path` đầy đủ ở bảng `dir`, không lưu ở bảng `entry` | Tiết kiệm hàng trăm MB trên ~1 triệu tệp trở lên (đường dẫn tệp ghép từ `dir.path` + `entry.name` khi cần) |
| Dùng `PRAGMA user_version` làm số phiên bản schema | Đơn giản, nguyên bản SQLite, không cần tạo thêm bảng metadata |
| Khóa `volume` là chữ ổ chuẩn hóa (ví dụ `"C:"`) ở S01; serial ổ bổ sung ở S02 | Không cần thêm crate Windows API ở bước S01 |
| Quét ghi vào `vol_<id>.db.new`, xong mới đóng kết nối và `rename` đè `vol_<id>.db` | Hủy giữa chừng hoặc hết đĩa không làm hỏng index cũ; Treemap vẫn đọc bản cũ trong lúc quét lại |
| Không đi sâu vào reparse point (symlink, NTFS junction; đánh dấu bit `1`) | Tránh vòng lặp vô hạn và tránh đếm trùng dung lượng |
| Nhiều luồng duyệt (`rayon`) + kênh có giới hạn (64 lô × 5000 dòng) + 1 luồng ghi SQLite duy nhất | RAM không tăng tuyến tính theo số tệp; SQLite tránh tranh chấp khóa ghi (`SQLITE_BUSY`) |
| Đặt `PRAGMA mmap_size = 0` | Tránh memory-mapped I/O đội vào bộ nhớ tiến trình khi đo RAM, đánh đổi tốc độ đọc nhỏ có thể kiểm soát |

## 3. Giới hạn đã biết ở S01
1. **Hardlink bị đếm nhiều lần:** S01 chưa thu thập `file_id` và `nlink` (sẽ thêm qua migration ở S02 khi đọc MFT). Do đó thư mục hệ thống có nhiều hardlink như `WinSxS` sẽ báo tổng `size` lớn hơn con số của Windows Explorer.
2. **Kích thước logic (`size`) vs dung lượng chiếm trên đĩa (allocated size):** `entry.size` lưu kích thước logic (`metadata.len()`), không phản ánh nén NTFS, tệp thưa (sparse file), hay bội số cỡ cụm (cluster size). Cần ghi chú rõ khi đối chiếu với số liệu Windows Properties.
3. **Không đọc nội dung tệp & không động tệp đám mây:** Bit `flags & 2` (tệp giữ chỗ OneDrive chỉ-có-trên-cloud) được ghi nhận nhưng loại trừ khỏi `own_size`, `own_files` và `total_*`.
