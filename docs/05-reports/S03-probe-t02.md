# Báo cáo Thăm dò S03-T02 (Spike & Windows Probing)

- **Ngày thực hiện:** 2026-11-16
- **Trạng thái:** Đã phân tích mã nguồn `ntfs-reader 0.6.0`; chờ kết quả thực thi máy thật có quyền Admin.

---

## 1. Kết quả phân tích Crate `ntfs-reader 0.6.0` (Đã xác minh qua registry source)

### 1.1 Cấu trúc `UsnRecord`
Nằm trong `ntfs_reader::UsnRecord`:
- `pub usn: i64`: Vị trí con trỏ bản ghi trong USN journal.
- `pub timestamp: OffsetDateTime`: Thời điểm thay đổi (UTC).
- `pub file_id: FileId`: Danh tính tệp phát sinh thay đổi.
- `pub parent_id: FileId`: Danh tính thư mục cha chứa tệp tại thời điểm thay đổi.
- `pub reason: Reason`: Cờ bitmask (`USN_REASON_*`), hỗ trợ `.intersects(Reason::...)` và `.contains(Reason::...)`. Các hằng số quan trọng:
  - `Reason::FILE_CREATE` (0x00000100)
  - `Reason::FILE_DELETE` (0x00000200)
  - `Reason::RENAME_OLD_NAME` (0x00001000)
  - `Reason::RENAME_NEW_NAME` (0x00002000)
  - `Reason::HARD_LINK_CHANGE` (0x00010000) -> kích hoạt `E-USN-005`
  - `Reason::REPARSE_POINT_CHANGE` (0x00100000)
  - `Reason::DATA_OVERWRITE`, `DATA_EXTEND`, `DATA_TRUNCATION`
  - `Reason::BASIC_INFO_CHANGE` (0x00008000)
- `pub file_attributes: u32`: Thuộc tính Windows của tệp tại thời điểm ghi nhật ký (giúp nhận biết thư mục bị xóa: `file_attributes & 0x10 != 0`).
- `pub name: OsString`: Tên tệp hoặc thư mục (không kèm đường dẫn cha).

### 1.2 Kiểu `FileId`
Nằm trong `ntfs_reader::FileId`:
- Bọc giá trị 128-bit (`u128`).
- `.as_reference(&self) -> Option<u64>`: Trả về 64-bit file reference trên NTFS (`sequence << 48 | record number`).
- Để lấy `dir.id` hoặc `entry.file_id` (48 bit thấp khớp với S02):
  `let record_id = file_id.as_reference().map(|r| r & 0x0000_FFFF_FFFF_FFFF);`

### 1.3 Đọc Journal với `Journal` và `JournalPosition`
- `JournalPosition { journal_id: u64, usn: i64 }`
- Khởi tạo:
  ```rust
  let volume = Volume::new(Path::new("C:"))?;
  let options = JournalOptions {
      reason_mask: Reason::ALL,
      next_usn: NextUsn::Custom(JournalPosition { journal_id, usn }),
      max_history_size: HistorySize::Limited(0), // Không cần cache rename vì ta gộp theo FileId
  };
  let mut journal = Journal::new(volume, options)?;
  ```
- Đọc từng trang:
  ```rust
  let result = journal.read_sized(65536)?;
  // result.records: Vec<UsnRecord>
  // result.caught_up: bool
  ```

---

## 2. Các việc cần chạy trên máy thật (Cần quyền Administrator)

1. **Kiểm tra trạng thái USN Journal trên ổ C:**
   - Chạy PowerShell/CMD (Run as Administrator):
     ```cmd
     fsutil usn queryjournal C:
     ```
   - Ghi lại các thông số:
     - `Usn Journal ID`
     - `First Usn`
     - `Next Usn`
     - `Lowest Valid Usn`
     - `Max Usn`
     - `Maximum Size`
     - `Allocation Delta`

2. **Đánh giá dung lượng Journal:**
   - Xác định xem `Next Usn - Lowest Valid Usn` đủ phủ khoảng thời gian bao lâu trong điều kiện làm việc bình thường.
