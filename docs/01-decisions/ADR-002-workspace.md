# ADR-002 — Cấu trúc workspace và dependency
Trạng thái: Chấp nhận (2026-11-11)

## Cấu trúc
- crates/storage-core : lõi (index, scan, hash, dedupe, module quarantine)
- crates/elevated-helper : helper quyền cao (tạo ở S02)
- xtask : lệnh kiểm tra
- Ứng dụng Tauri hiện có giữ nguyên vị trí; chỉ thêm lệnh gọi vào storage-core từ S01.

## Allowlist dependency ban đầu
rusqlite (bundled), serde, serde_json, thiserror, anyhow, tracing,
tracing-subscriber, rayon, blake3, xxhash-rust (xxh3).
Thêm dependency khác: phải ghi trong plan và được Bùi duyệt ở G3.

## Toolchain
Ghim bản Rust stable mới nhất tại thời điểm dựng; ghi số cụ thể: 1.98.1 (`stable-x86_64-pc-windows-msvc`).
Cargo.lock được commit.

Giả định đã chọn: phạm vi lint chỉ crate mới; crate cũ đưa vào khi migrate.

