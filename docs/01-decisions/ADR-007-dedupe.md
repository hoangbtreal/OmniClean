# ADR-007: Kiến trúc băm ba tầng và dọn tệp trùng lặp an toàn

- **Trạng thái:** Chấp nhận (Accepted) · Bước S05
- **Ngày:** 2026-11-16
- **Người quyết định:** Antigravity (NEXUS Orchestrator) & Bùi (Chủ sản phẩm)

---

## 1. Bối cảnh & Vấn đề

Ứng dụng MyOffice cần chức năng quét và dọn dẹp các tệp trùng lặp trên các ổ đĩa cố định NTFS.
Đây là chức năng có rủi ro cao vì dẫn đến xóa dữ liệu người dùng. Thách thức kỹ thuật lớn nhất bao gồm:
1. **Hiệu năng & I/O:** Trên một ổ đĩa có hàng trăm nghìn hoặc hàng triệu tệp, việc băm toàn bộ nội dung của mọi tệp sẽ làm quá tải I/O đĩa (đặc biệt là ổ HDD), gây đơ ứng dụng và tốn hàng chục phút.
2. **Độ chính xác tuyệt đối:** Thuật toán băm nhanh (như xxh3, crc32) không có tính kháng va chạm mã mật mã, tuyệt đối không được phép dùng băm nhanh để kết luận hai tệp là trùng nhau rồi xóa.
3. **An toàn dữ liệu:**
   - Tuyệt đối không bao giờ được xóa sạch mọi bản sao của một nhóm tệp trùng.
   - Các tệp cùng nội dung do hardlink (trỏ cùng một inode/file_id vật lý) không phải là tệp trùng; việc xóa một hardlink không giải phóng thêm dung lượng vật lý và có thể phá vỡ liên kết của phần mềm khác.
   - Tệp đang bị sửa đổi hoặc bị khóa trong quá trình băm phải được phát hiện và xử lý an toàn.
   - Thao tác xóa dọn phải đi qua hàng rào an toàn kép, chạy thử (`plan`), ghi trước (`manifest.json`), và hoàn tác (`undo`) của S04.

---

## 2. Quyết định kiến trúc

### 2.1. Quy trình sàng lọc ba tầng (Three-Tier Pipeline)
```
Index (S01/S02)
   │
   ▼
Tầng 0: Lọc theo kích thước (SQL `GROUP BY size HAVING count > 1`)
   │  ↳ Loại bỏ ngay ~90% tệp có kích thước đơn lẻ mà không tốn I/O đĩa
   ▼
Tầng 1: Băm nhanh 3 mẫu 16 KiB bằng xxh3_64 (hoặc cả tệp nếu < 48 KiB)
   │  ↳ Lấy mẫu: 16 KiB đầu, 16 KiB giữa, 16 KiB cuối
   │  ↳ Loại bỏ các tệp cùng kích thước nhưng khác nội dung với lượng đọc cực nhỏ
   ▼
Tầng 2: Băm mật mã BLAKE3 32-byte toàn bộ nội dung tệp
   │  ↳ CHỈ băm cho các tệp còn trùng sau Tầng 1
   │  ↳ Đọc đệm luồng 1 MiB tuần tự, TUYỆT ĐỐI KHÔNG DÙNG `mmap`
   ▼
Kết luận Trùng lặp & Lập kế hoạch Dọn dẹp qua S04
```

### 2.2. Cơ chế lưu bộ đệm băm độc lập (`hash_cache`)
- Lưu trong cơ sở dữ liệu SQLite riêng: `<data_dir>/vol_<id>.hash.db` (tách biệt hoàn toàn với DB index).
- Khi index bị quét lại hoặc hoán đổi nguyên tử, `hash_cache` vẫn tồn tại, giúp lần quét tệp trùng tiếp theo đạt tốc độ tức thì (đọc 0 byte từ đĩa).
- Khóa chính là băm blake3 của đường dẫn chuẩn hóa (`path_key`).
- Bản ghi băm chỉ hợp lệ khi bộ 3 thông số `(size, mtime, hash_ver)` trùng khớp tuyệt đối.

### 2.3. Quy tắc chọn bản giữ lại tất định (Determinism R1 – R4)
1. **R1:** Tệp nằm trong vùng được bảo vệ bởi Hàng rào S04 (`guard.rs`: Windows, Program Files...) hoặc có cờ Reparse (bit 1) / Cloud placeholder (bit 2) **luôn luôn được giữ lại**, không bao giờ bị đề xuất xóa.
2. **R2:** Ưu tiên giữ lại các tệp nằm trong danh sách thư mục ưu tiên do người dùng chỉ định (`keep_folders`).
3. **R3:** Giữ bản có thời gian tạo (`created_at`) sớm nhất. Nếu bằng nhau, giữ bản có độ dài đường dẫn ngắn nhất. Nếu vẫn bằng nhau, so sánh chuỗi đường dẫn (chữ thường) tăng dần.
4. **R4:** Mọi bản còn lại được gắn cờ đề xuất xóa (`keep = 0`). Tuy nhiên, hệ thống luôn kiểm tra bắt buộc: mỗi nhóm trùng phải có **ít nhất 1 bản giữ lại** (`E-DUP-001`).

### 2.4. Điều kiện tiên quyết khi dọn dẹp qua S04 (`preconditions`)
- Lệnh dọn dẹp không xóa trực tiếp mà sinh ra kế hoạch S04 `action::plan` với `kind = BatchKind::Dedupe`.
- Kế hoạch đính kèm danh sách điều kiện tiên quyết `preconditions` gồm `{path, size_bytes, modified_at}` của mọi bản giữ lại.
- Khi người dùng bấm thực hiện (`action::execute`), Action Engine kiểm tra các bản giữ lại trước tiên: nếu bản giữ lại bị xóa hoặc bị sửa đổi bên ngoài, lô dọn dẹp lập tức bị hủy với mã lỗi `E-QUA-011`, đảm bảo không bao giờ làm mất dữ liệu gốc của người dùng.

### 2.5. Điều tiết I/O theo loại ổ đĩa (HDD vs SSD)
- Sử dụng `DeviceIoControl` với `IOCTL_STORAGE_QUERY_PROPERTY` để kiểm tra thuộc tính `StorageDeviceSeekPenaltyProperty`.
- Ổ HDD (có seek penalty): Giới hạn nghiêm ngặt **1 luồng I/O duy nhất** để tránh hiện tượng đầu đọc cơ học nhảy loạn xạ.
- Ổ SSD (không có seek penalty): Dùng đa luồng song song với `min(nhân vật lý - 1, 4)` luồng.
- Đặt độ ưu tiên I/O của luồng ở mức nền (background) để giao diện người dùng không bị giật lag.
- Nếu dung lượng ước tính cần đọc ở Tầng 2 vượt quá 2 GiB, hệ thống tạm dừng và phát sự kiện `dup://estimate` để người dùng xác nhận trước khi tiếp tục.

---

## 3. Hệ quả & Đánh giá

- **Tích cực:** Tốc độ tìm kiếm tệp trùng cực nhanh, an toàn tuyệt đối, không có khả năng xóa nhầm hay xóa sạch nhóm tệp trùng, bảo toàn tài nguyên bộ nhớ (RAM không tăng theo số nhóm/tệp nhờ phân trang SQLite).
- **Tiêu cực:** Cần tạo thêm file cơ sở dữ liệu `vol_<id>.hash.db` trên đĩa.
