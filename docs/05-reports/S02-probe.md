# Báo cáo Thăm dò S02-T02 (`ntfs-reader 0.6.0` & `windows 0.62`)

- **Ngày:** 2026-11-12
- **Nhánh:** `step/S02-mft-helper`

## 1. Kết quả thăm dò `ntfs-reader 0.6.0`
- **`FileInfo::size`:** Là kích thước logic của **luồng dữ liệu mặc định (unnamed `$DATA` stream)**, không bao gồm alternate data streams (`data_streams()`).
- **Dung lượng chiếm đĩa (`allocated size`):** `FileInfo` không cung cấp trực tiếp; giữ nguyên kích thước logic theo Spec S02.
- **Hardlink & Tên:** `NtfsFile::hard_links()` trả về danh sách `NtfsFileName` (đã loại DOS alias; có thể kiểm thêm `is_dos_alias()`), mỗi mục có `parent_number()` và `to_os_string()`. `NtfsFile::number()` trả 48-bit MFT record number; `NtfsFile::reference()` trả 64-bit `file_id` (record + sequence).
- **Cờ thuộc tính:** `NtfsStandardInformation::file_attributes()` (hoặc `FileInfo::file_attributes`) trả về `u32` Windows `FILE_ATTRIBUTE_*` trên đĩa (để tách bit `1` reparse, `2` cloud offline/recall, `4` hidden, `8` system).
- **Đường dẫn thiết bị:** `Volume::new(r"\\.\C:")` (không có dấu `\` cuối), đồng thời nhận trực tiếp đường dẫn tệp ảnh NTFS phẳng để test không cần Admin.

## 2. Kết quả `cargo tree` với `windows 0.62`
- Trong workspace hiện tại có **2 phiên bản `windows`** do Tauri (`windows@0.61.3` transitive) và `storage-core` (`windows@0.62.2` với 6 feature tối thiểu đã duyệt). Đây là bản ghi nhận trung thực cho câu hỏi mở #3 của Spec S02 §14.
