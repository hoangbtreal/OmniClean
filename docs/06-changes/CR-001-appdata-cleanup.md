# CR-001 — Cho phép module `storage_core::appdata` dọn tệp tạm của chính app

- **Trạng thái:** **Đã duyệt** (Bùi phê duyệt ngày 2026-11-11 cùng Spec S01-v1)
- **Bước liên quan:** `S01` (`CR-001`)
- **Phạm vi tác động:** Quy tắc clippy xóa tệp trong `crates/storage-core` (khởi tạo từ B0)

---

## 1. Vấn đề
Từ Bước 0, `clippy.toml` và quy ước dự án chỉ cho phép `storage_core::quarantine` gọi các hàm xóa của `std::fs` (bằng `#![allow(clippy::disallowed_methods)]`) nhằm bảo vệ Bất biến 1 (không xóa cứng dữ liệu người dùng).

Trong S01, chiến lược quét an toàn ghi dữ liệu vào tệp tạm `vol_<id>.db.new` (cùng các tệp sidecar `-wal` / `-shm` hoặc `.tmp` tương ứng nếu có) bên trong thư mục dữ liệu index của chính ứng dụng, rồi mới hoán đổi đè bản cũ sau khi hoàn tất. Nếu người dùng hủy quét, app sập giữa chừng để lại `.new` mồ côi, hoặc hết chỗ ghi, app **cần dọn tệp tạm `.new`/`.tmp` của chính app** để giải phóng dung lượng và không làm rác thư mục dữ liệu.

## 2. Thay đổi được phê duyệt
Thêm module mới `crates/storage-core/src/appdata.rs` (`pub mod appdata;`), có `#![allow(clippy::disallowed_methods)]` ở đầu tệp, chỉ phục vụ dọn tệp tạm nội bộ với **3 hàng rào cứng bắt buộc**:
1. Đường dẫn mục tiêu (sau chuẩn hóa `canonicalize` thư mục cha / thành phần đường dẫn, chống `..` traversal và symlink thoát ra ngoài) phải nằm **chặt chẽ bên trong thư mục dữ liệu index (`data_dir`)** của app.
2. Chỉ cho phép xóa **tệp** (không bao giờ gọi xóa thư mục `remove_dir` / `remove_dir_all`), có tên tệp kết thúc bằng `.new`, `.tmp` (hoặc đuôi `-wal` / `-shm` đi kèm tệp `.new` nếu tồn tại, kiểm định chặt chẽ — cụ thể theo Spec S01 chỉ xóa tệp đuôi `.new` hoặc `.tmp` hoặc từ chối mọi đuôi khác bằng `E-APP-001`).
   - *Chuẩn hóa chặt theo Spec S01 §2.3 & §10 (`S01-AC-11`):* Hàm công khai chỉ chấp nhận xóa tệp có đuôi `.new` hoặc `.tmp` (hoặc tên kết thúc bằng `.db.new-wal` / `.db.new-shm`? Không — để nhất quán tuyệt đối với `S01-AC-11` *"chỉ xóa tệp có đuôi `.new` hoặc `.tmp`"*, mọi tệp tạm do `writer` hoặc test tạo đều đặt dưới dạng `*.new` / `*.tmp`, còn SQLite khi `PRAGMA wal_checkpoint(TRUNCATE)` và đóng kết nối trước đổi tên sẽ tự thu/xóa `-wal`/`-shm` hoặc nếu dùng `journal_mode = DELETE`/`TRUNCATE` trước swap). Mọi yêu cầu khác trả ngay `E-APP-001`.
3. Vi phạm bất kỳ điều kiện nào ở trên: trả lỗi `E-APP-001`, không thực hiện thao tác trên filesystem.

## 3. Bảo toàn Bất biến & Kiểm chứng
- **Bất biến 1 không đổi:** Không bất kỳ module nào khác (ngoài `quarantine` và `appdata`) được phép gọi `std::fs::remove_file` / `remove_dir` / `remove_dir_all`.
- **Kiểm chứng (`S01-AC-11`):**
  1. Unit test xác minh `appdata` từ chối đường dẫn ngoài `data_dir`, đường dẫn có `..` vượt biên, thư mục, và tệp sai đuôi (ví dụ `.db`, `.txt`, `.docx`) bằng mã `E-APP-001`.
  2. Kiểm chứng `cargo xtask check` vẫn chặn (lỗi đỏ clippy `disallowed-methods`) nếu thử đặt lời gọi xóa tệp ngoài `quarantine` và `appdata`.
