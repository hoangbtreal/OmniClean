# Quy ước code (chốt ở ADR-001)

## Rust
- Định dạng: cargo fmt mặc định. Lint: clippy với -D warnings.
- Lỗi: thư viện dùng thiserror (enum lỗi theo module); bin dùng anyhow.
- Cấm unwrap, expect, panic, todo, dbg trong code không phải test.
- Mã lỗi: chuỗi dạng E-<KHU>-<NNN>, ví dụ E-IDX-001, E-QUA-004. Đăng ký trong
  docs/03-contracts/error-codes.md khi tạo mã mới.
- Log: tracing, trường có cấu trúc (volume_id, step, entry_id), không log đường dẫn
  đầy đủ ở mức info.
- Thời gian: i64 giây Unix UTC. Đường dẫn: PathBuf/OsString, không String.
- Song song: rayon; số luồng mặc định = số nhân vật lý trừ 1, có thể cấu hình.
- Không async trong storage-core. Lệnh Tauri gọi core bằng spawn_blocking.

## Xóa tệp
- Chỉ module storage_core::quarantine được gọi hàm xóa của std::fs.
  Module này có #![allow(clippy::disallowed_methods)] ở đầu tệp.

## Test
- Tên test chứa mã tiêu chí: sXX_ac_NN (ví dụ s01_ac_03_tong_dung_luong).
- Test phá hủy chỉ chạy trong thư mục sandbox tạm; không bao giờ trên ổ thật.
- Dữ liệu mẫu sinh bằng script với hạt giống cố định.

## Commit và nhánh
- Nhánh: step/Sxx-<tên>. Commit: Sxx/Tnn: mô tả ngắn.

## Ngôn ngữ
- Tài liệu tiếng Việt; thuật ngữ kỹ thuật giữ tiếng Anh, giải thích lần đầu.
- Tên mã, biến, commit bằng tiếng Anh.

