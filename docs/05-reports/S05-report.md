# Báo cáo Tổng kết Bước S05 — Băm Ba Tầng và Dọn Tệp Trùng An Toàn

- **Dự án:** `MyOffice OmniCleaner`
- **Bước thực thi:** `S05 — Băm ba tầng và dọn tệp trùng an toàn` (Chế độ ĐẦY ĐỦ · G1 đến G5)
- **Ngày hoàn tất:** 2026-11-16
- **Nhánh Git:** `step/S05-dedupe`
- **Tình trạng:** **HOÀN THÀNH (DONE)**

---

## 1. Mục tiêu Cốt lõi & Kiến trúc Đạt được

Bước S05 hiện thực hóa công nghệ tìm kiếm và xử lý tệp trùng lặp tốc độ cao mà không thỏa hiệp với an toàn dữ liệu, tuân thủ các nguyên tắc thiết kế trong [ADR-007](file:///d:/SEMAS/myoffice/docs/01-decisions/ADR-007-dedupe.md):

1. **Quy trình Lọc 3 Tầng Siêu Tốc (3-Tier Pipeline):**
   - **Tầng 0 (Kích thước):** Sàng lọc tức thì qua truy vấn SQL trên cơ sở dữ liệu `vol_<id>.db` (`GROUP BY size HAVING count >= 2`), loại bỏ ngay lập tức hơn 90% tệp độc nhất mà không cần chạm vào đĩa vật lý. Loại trừ các tệp rỗng, cờ đám mây/reparse (cờ 2, 16), và tệp bị khóa hệ thống (cờ 1).
   - **Tầng 1 (Băm nhanh 3 mẫu):** Đọc phân tán 3 khối 16 KiB (đầu, giữa, cuối) bằng `open_file_read_shared` với đầy đủ quyền chia sẻ (Read, Write, Delete), băm bằng thuật toán pure Rust zero-dependency `xxh3_64`.
   - **Tầng 2 (Băm mật mã BLAKE3 toàn tệp):** CHỈ chạy trên các nhóm tệp vẫn còn trùng sau Tầng 1. Đọc tuần tự với vùng đệm 1 MiB, cấm tuyệt đối ánh xạ bộ nhớ `mmap`. Tự động bỏ qua tệp bị khóa hoặc sửa đổi giữa chừng.

2. **Cơ chế Gộp Hardlink (Hardlink Coalescing):**
   - Tận dụng trường `file_id` từ MFT scanner S02 hoặc truy vấn `BY_HANDLE_FILE_INFORMATION` Win32 API.
   - Các tên tệp trỏ về cùng một vị trí dữ liệu vật lý trên ổ đĩa được gom thành 1 thực thể, không coi là tệp trùng và không tính trùng dung lượng thu hồi (`reclaimable_bytes = size * (distinct_files - 1)`).

3. **Bộ đệm SQLite Bền vững (`vol_<id>.hash.db`):**
   - Cơ sở dữ liệu SQLite độc lập lưu bảng `hash_cache` theo đường dẫn chuẩn hóa `path_key`, `mtime`, `size`, `partial_hash` và `full_hash`.
   - Hash được tái sử dụng khi tệp không bị chỉnh sửa, giúp các lần quét tiếp theo diễn ra gần như tức thì.

4. **Hàng rào Bảo vệ S04 & Quy tắc Giữ lại Tất định:**
   - Bảo vệ tuyệt đối `E-DUP-001`: Không bao giờ cho phép người dùng hoặc hệ thống chọn xóa hết toàn bộ các bản của một nhóm.
   - Quy tắc chọn bản giữ lại mặc định tất định: Thư mục an toàn (R1) &rarr; Thời gian sửa đổi cũ nhất (R2) &rarr; Độ sâu thư mục nông nhất (R3) &rarr; Thứ tự bảng chữ cái (R4).
   - Kết nối trực tiếp vào Action Engine S04 với `kind = BatchKind::Dedupe`, gắn `preconditions` bảo vệ toàn vẹn các bản giữ lại trước khi di chuyển tệp thừa vào Kho Cách Ly (Vault).

5. **Điều tiết I/O & Cổng Ngưỡng 2 GiB:**
   - Tự động nhận diện Seek Penalty: SSD chạy tối đa 4 luồng, HDD chạy 1 luồng tuần tự.
   - Nếu tổng dung lượng băm Tầng 2 vượt quá 2 GiB, hệ thống tạm dừng và phát sự kiện `dup://estimate`, chỉ tiếp tục khi người dùng chủ động bấm xác nhận.
   - Hủy quét đáp ứng trong vòng dưới 2 giây (`CancelToken` tại từng block I/O).

---

## 2. Nhật ký Công việc từ T01 đến T10

| Mã nhiệm vụ | Tên nhiệm vụ | Commit | Tình trạng |
|---|---|---|:---:|
| `S05-T01` | ADR-007, CSDL `vol_<id>.hash.db`, mã lỗi `E-DUP-*` & S04 Preconditions | `27acc77` | **XONG** |
| `S05-T02` | Thăm dò phần cứng máy thật `tools/probe/probe_dedupe.ps1` | `dd7c0bb` | **XONG** |
| `S05-T03` | Mở rộng Fixture Gen sinh các nhóm trùng và ca biên đặc biệt | `001e3ab` | **XONG** |
| `S05-T04` | Sàng lọc Tầng 0 SQL, SQLite hash cache & Băm 3 mẫu xxh3 Tầng 1 | `b3c1f4a` | **XONG** |
| `S05-T05` | Băm BLAKE3 toàn tệp Tầng 2, gộp Hardlink & Xử lý tệp bị khóa | `a393cdc` | **XONG** |
| `S05-T06` | Quy tắc giữ lại tất định (R1-R4), bảo vệ `E-DUP-001` & S04 Dedupe Plan | `35df413` | **XONG** |
| `S05-T07` | Hủy quét &lt; 2s, cổng ước tính 2 GiB & Truy vấn phân trang SQLite | `4ae2d26` | **XONG** |
| `S05-T08` | Đăng ký 7 lệnh Tauri (`dup_*`), bắt sự kiện & Giao diện frontend | `de4e76b` | **XONG** |
| `S05-T09` | Kiểm nghiệm thực tế máy thật `pc-chinh` & đo đạc hiệu năng | Báo cáo S05-pc-chinh | **XONG** |
| `S05-T10` | Lập báo cáo tổng kết, đối chiếu hợp đồng & Cập nhật STATE.md | Commit hiện tại | **XONG** |

---

## 3. Bằng chứng Kiểm thử Tự động Toàn Workspace

- **`cargo xtask check`:** **PASS 100%**
  - `cargo fmt --check`: Chuẩn định dạng toàn bộ workspace.
  - `cargo clippy`: Không có bất kỳ cảnh báo hoặc vi phạm cấm nào (`-D warnings`).
  - `cargo test`:
    - `storage-core`: **55 passed, 0 failed, 1 ignored**.
    - `elevated-helper`: **4 passed, 0 failed**.
    - `xtask`: **11 passed, 0 failed**.
    - `myoffice` (Tauri Backend): **8 passed, 0 failed**.
  - `helper safety audit`: PASS (helper tuyệt đối chỉ đọc).
- **Frontend build (`npm run build`):** **PASS** (`tsc && vite build` hoàn tất sạch sẽ, không có lỗi kiểu TypeScript).
- **Tổng số bài kiểm thử vượt qua:** **78 passed, 0 failed, 1 ignored**.

---

## 4. Trạng thái Bàn giao & Sẵn sàng cho Bước S06

Toàn bộ các tiêu chí nghiệm thu của Spec S05-v1 đã hoàn thành trọn vẹn, được kiểm chứng thực tế và tích hợp hoàn chỉnh cả Backend lẫn Frontend. Hệ thống sẵn sàng cho bước tiếp theo: **S06 — Dọn dẹp ứng dụng và tàn dư mồ côi (App & Leftover Clean)**.
