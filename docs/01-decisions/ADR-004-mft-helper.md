# ADR-004 — Kiến trúc Helper quyền cao và đọc MFT (`elevated-helper`)

- **Trạng thái:** Chấp nhận (S02-T01 · 2026-11-12)
- **Liên quan:** Spec S02 (§5, §9), [ADR-002](ADR-002-workspace.md), [ADR-003](ADR-003-index-schema.md), [helper-protocol.md](../03-contracts/helper-protocol.md)

---

## 1. Bối cảnh
S01 dùng `std::fs::read_dir` kết hợp ghi SQLite mất `104s` (cold) và `50–67s` (warm) trên `~1.52M` tệp (`docs/05-reports/S01-pc-chinh.md`), đồng thời đếm trùng hardlink. Để quét lần đầu ổ NTFS nhanh hơn và lấy chính xác `file_id` + `nlink`, cần đọc thẳng Master File Table (MFT) với quyền Administrator, nhưng vẫn giữ vững **Bất biến 5**: ứng dụng chính không bao giờ chạy quyền Admin.

## 2. Quyết định thiết kế

| Quyết định | Lý do |
| --- | --- |
| Dùng crate `ntfs-reader` 0.6.0 (MIT/Apache-2.0) | Tránh tự viết bộ phân tích NTFS (fixup, runlist, attribute list). Có `MftScan` (RAM vài MiB), `FileId`, hardlink và đọc ảnh phẳng để test không cần Admin |
| Chỉ dùng `MftScan` + `DefaultPathCache` giới hạn, cấm `Mft::new` | `Mft::new` nạp toàn bộ MFT vào RAM (~1 GB / 1M tệp) |
| Cấm `ntfs_reader::NtfsFile::open_stream` qua `clippy.toml` | Chặn tuyệt đối việc đọc nội dung tệp từ ổ thô bằng quyền Admin (`S02-AC-05`) |
| Nâng quyền từng lần bằng `ShellExecuteExW` (`runas`) qua crate `windows` 0.62 | `std` không nâng quyền được; tránh cài Windows Service ở S02 |
| Giao tiếp app ↔ helper qua tệp `.tmp` trong `<data_dir>/helper/` | Không dùng named pipe; giảm dependency và bề mặt tấn công |
| Helper không nhận tham số đường dẫn, tự suy `storage_core::data_dir()` | Chặn lạm dụng helper để ghi/xóa tệp tùy ý bằng quyền Admin |
| Helper ghi thẳng `vol_<id>.db.new` bằng writer của S01 | Tránh đẩy hàng triệu bản ghi qua IPC |
| `dir.id` = 48 bit thấp của MFT record (gốc `5`, `parent_id = 0`), bỏ 24 bản ghi hệ thống đầu | Cho phép S03 ánh xạ sự kiện USN sang `dir_id` không cần tra cứu |
| Hardlink: cặp `(parent_record, name)` nhỏ nhất theo byte là «chính»; còn lại gắn cờ `16` | Đếm mỗi tệp vật lý đúng 1 lần, kết quả xác định |

## 3. Rủi ro & Giới hạn ghi nhận
- Helper chưa ký số ở S02 nên hộp thoại UAC hiển thị «nhà phát hành không xác định»; đặt cùng thư mục với app (khuyến nghị cài vào `Program Files`, ký số ở S09).
- Tài khoản Standard User nhập mật khẩu Admin khác sẽ ghi vào hồ sơ tài khoản kia (`E-HLP-004`, không hỗ trợ ở S02).
- `size` vẫn là kích thước logic của luồng dữ liệu mặc định (không tính ADS, không phải allocated size).
