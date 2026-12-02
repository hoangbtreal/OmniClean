# Tóm Tắt Kiến Trúc Hiện Tại (CURRENT_STATE.md)
**Dự án**: OmniCleaner (`D:\SEMAS\omnicleaner\Omniclean.exe`)  
**Ngày lập**: 24/11/2026  
**Mục tiêu**: Đánh giá hiện trạng kiến trúc, luồng dữ liệu, vị trí gọi BLAKE3, cơ chế lưu trữ kết quả và phân tích nguyên nhân gốc rễ gây nghẽn tốc độ băm (baseline: 562,712 file / 6710.2s trên 1 thread).

---

## 1. Cấu Trúc Module Hiện Tại

Dự án là một ứng dụng Rust Workspace tích hợp giao diện Tauri v2:

```
omnicleaner (workspace)
├── Cargo.toml                     # Workspace root: src-tauri, storage-core, elevated-helper, xtask
├── crates/
│   ├── storage-core/              # Thư viện lõi xử lý lưu trữ, quét, băm, dọn trùng
│   │   ├── src/
│   │   │   ├── scan.rs            # MftSource (ntfs-reader) & WalkSource, IndexWriter
│   │   │   ├── delta.rs           # Trình đọc USN Journal qua Win32 DeviceIoControl
│   │   │   ├── db.rs              # Kết nối SQLite cho Treemap (vol_<id>.db, global.db)
│   │   │   ├── helper.rs          # Client giao tiếp với elevated-helper qua Named Pipe
│   │   │   ├── dedupe/            # Hệ thống dọn trùng đơn ổ (S05)
│   │   │   │   ├── sample.rs      # Băm 3 điểm (16 KiB đầu/giữa/cuối)
│   │   │   │   ├── xxh3.rs        # Băm xxh3 nhanh
│   │   │   │   ├── scan.rs        # Băm BLAKE3 toàn tệp
│   │   │   │   ├── cache.rs       # Quản lý hash_cache SQLite
│   │   │   │   └── engine.rs      # Điều phối pipeline 3 tầng
│   │   │   ├── dedupe_cross/      # Hệ thống dọn trùng xuyên ổ (S05b)
│   │   │   │   ├── volume.rs      # Nhận diện ổ đĩa, serial Win32 API
│   │   │   │   ├── scan.rs        # Pipeline băm cands (Phase 1 sample, Phase 2 full, Phase 3 BLAKE3)
│   │   │   │   ├── db.rs          # Quản lý dup_cross.db
│   │   │   │   └── engine.rs      # Điều phối quét đa ổ
│   │   │   ├── devclean/          # Dọn dẹp tàn dư lập trình (node_modules, target...)
│   │   │   ├── orphan/            # S16 Vibe Code Orphan Cleaner
│   │   │   ├── startup/           # Quản lý tiến trình khởi động & service
│   │   │   ├── wsl/               # Thu gọn đĩa ảo WSL2 vhdx
│   │   │   └── action/            # Action Engine S04 (Safety Guard, Recycle, Vault, Undo)
│   ├── elevated-helper/           # Tiến trình phụ chạy quyền Admin (Named Pipe IPC)
│   │   └── src/main.rs            # Mở raw volume \\.\X:, đọc MFT & USN Journal
├── src-tauri/                     # Tauri v2 Backend
│   ├── src/
│   │   ├── main.rs / lib.rs       # Entrypoint Tauri v2
│   │   └── commands.rs            # Dispatcher nhận lệnh IPC từ React frontend
└── src/                           # Frontend React 19 + TypeScript + TailwindCSS
    ├── App.tsx                    # Shell chính Omniclean
    └── components/views/          # DashboardView, DedupeCrossView, OrphanView...
```

---

## 2. Luồng Dữ Liệu Hiện Tại (Data Flow)

### 2.1 Quét Thư Mục & Metadata
1. **Quét Treemap (Dung lượng ổ đĩa)**:
   - Nếu có quyền Admin: gọi `elevated-helper` hoặc `ntfs-reader` mở `\\.\X:` để phân tích MFT thô (`MftSource`).
   - Nếu không có quyền: dùng `WalkDir` đệ quy (`WalkSource`).
   - Dữ liệu metadata ghi vào `vol_<id>.db` gồm 2 bảng: `dir` (thư mục) và `entry` (tệp tin).
   - **Hạn chế**: Dữ liệu MFT/Walk này chỉ phục vụ dựng cây Treemap, hoàn toàn tách biệt khỏi hệ thống băm và dọn trùng.

### 2.2 Luồng Dọn Trùng Đơn Ổ (S05) & Xuyên Ổ (S05b)
1. **Tầng 0 (Lọc kích thước)**: Lấy danh sách tệp từ `vol_<id>.db`, nhóm theo `size`. Các tệp có kích thước duy nhất bị loại bỏ ngay lập tức.
2. **Tầng 1 (Băm mẫu 3 điểm - Sample Hash)**:
   - Đọc 3 đoạn 16 KiB (đầu, giữa, cuối tệp) bằng `compute_3sample_hash`.
   - Băm xxh3 hoặc kết hợp BLAKE3 partial.
   - Nhóm các tệp có cùng hash mẫu.
3. **Tầng 2 (Băm mật mã toàn phần - Full BLAKE3)**:
   - Các tệp cùng hash mẫu được đưa vào danh sách ứng viên (`dupx_cand`).
   - Đọc tuần tự toàn bộ nội dung từng tệp để tính mã băm BLAKE3 256-bit.
   - Lấy `file_id` (FRN / File Reference Number) để phân biệt hardlink.
4. **Tầng 3 (Quy tắc giữ bản gốc & Kế hoạch dọn dẹp)**:
   - Nhóm các tệp có cùng `full_hash` và khác `file_id`.
   - Áp dụng các quy tắc ưu tiên (Rule 1: Đường dẫn ngắn nhất; Rule 5: Mỗi ổ giữ 1 bản).
   - Ghi kết quả vào `dup_cross.db` để hiển thị lên UI.

---

## 3. Vị Trí Gọi BLAKE3 & Cơ Chế Băm

1. **`crates/storage-core/src/dedupe/scan.rs`**:
   - `compute_blake3_full(path: &Path) -> Result<[u8; 32]>`:
     - Mở file bằng `File::open(path)`.
     - Dùng `BufReader::with_capacity(FULL_HASH_BUF_SIZE)` (1 MiB buffer).
     - Khởi tạo `blake3::Hasher::new()`, gọi `hasher.update(&buf[..n])` tuần tự cho đến EOF.
   - `compute_blake3_and_file_id(path: &Path) -> Result<([u8; 32], Option<u64>)>`:
     - Vừa lấy `file_id` từ handle Win32 (`GetFileInformationByHandle`), vừa băm BLAKE3 để tránh mở file 2 lần. Buffer giảm xuống 64 KiB.
2. **`crates/storage-core/src/dedupe_cross/scan.rs`**:
   - `scan_dupx_cands`: Thực hiện Phase 1 (sample hash), Phase 2 (xxh3 full) và Phase 3 (BLAKE3 full).
   - Trước khi sửa: vòng lặp `for cand in cands` chạy tuần tự trên 1 luồng. Sau khảo sát vừa qua, đã được bọc vào chunk và Rayon thread pool song song.

---

## 4. Vị Trí Lưu Kết Quả & Hiện Trạng Phân Mảnh Database

Hiện tại hệ thống lưu trữ phân mảnh qua **4 tệp SQLite khác nhau**:

1. **`global.db`**:
   - Chứa bảng `volume`: Lưu thông tin phân vùng (`id`, `key`, `fs_kind`, `backend`, `serial`, `db_file`, `last_sync`).
2. **`vol_<id>.db`**:
   - Chứa 2 bảng `dir` và `entry`: Dùng riêng cho Treemap, ghi nhận `parent_id`, `name`, `size`, `mtime`, `ext`. Không có hash.
3. **`vol_<id>.hash.db`**:
   - Chứa bảng `hash_cache`: Lưu cache băm đơn ổ (`path_key`, `size`, `mtime`, `partial`, `full`, `hash_ver`, `seen_at`).
4. **`dup_cross.db`**:
   - Chứa các bảng: `dupx_run`, `dupx_volume`, `dupx_cand`, `dupx_group`, `dupx_member`. Lưu trạng thái các phiên quét xuyên ổ.

> **Đánh giá rủi ro đối chiếu UPGRADE_SPEC Phần 2**:
> Việc duy trì 4 file SQLite gây ra hiện tượng phân mảnh dữ liệu, nguy cơ lệch đồng bộ giữa danh sách tệp và hash cache khi tệp bị xóa/di chuyển. Đặc tả yêu cầu hợp nhất thành **MỘT FILE SQLITE DUY NHẤT** (WAL mode) chứa `volumes`, `usn_state`, `files`, `name_fts`, `docs`, `content_fts` với 1 luồng ghi duy nhất.

---

## 5. Phân Tích Nguyên Nhân Gốc Rễ Nghẽn Tốc Độ Băm (Ảnh Chụp Người Dùng)

Trong ảnh chụp thực tế:
- **Tác vụ**: Tầng 2: Băm mật mã BLAKE3 toàn tệp (Ổ D:)
- **Tiến độ**: 562,712 / 1,116,317 tệp — 24,168.3 MB (6710.2 giây ~ 1.86 giờ)
- **Tốc độ đọc thực tế**: Chỉ đạt ~3.6 MB/s!

### Các nguyên nhân kỹ thuật chính:
1. **Thiếu đa luồng (Đơn nhân 1 thread)**:
   - Máy tính người dùng trang bị CPU 12 nhân/luồng (`NUMBER_OF_PROCESSORS = 12`).
   - Toàn bộ pipeline băm BLAKE3 xuyên ổ cũ chạy vòng lặp tuần tự `for cand in cands` trên duy nhất 1 thread. 11 nhân CPU còn lại hoàn toàn nhàn rỗi.
2. **Mở tệp nhiều lần & Cấp phát heap thừa thãi**:
   - Mỗi file bị mở ít nhất 2 lần: 1 lần để băm BLAKE3, 1 lần để gọi Win32 API lấy `file_id`.
   - Mỗi file cấp phát `BufReader` dung lượng 1 MiB trên heap. Khi duyệt qua 560k file nhỏ, chi phí cấp phát/giải phóng heap gây phân mảnh bộ nhớ và lock contention trong Windows memory allocator.
3. **Chưa có cơ chế phát hiện loại ổ (HDD vs SSD)**:
   - Không phát hiện được ổ D: là HDD (cần đọc tuần tự 1 luồng tránh nhảy đầu từ) hay SSD (cần đa luồng 8–12 nhân).
   - Với HDD, nếu để nhiều tác vụ I/O tranh chấp sẽ gây seek penalty nghiêm trọng; ngược lại với SSD, chạy 1 luồng làm nghẽn cổ chai I/O queue depth.
4. **Không tận dụng cache bền vững giữa các phiên**:
   - Khi quét lại, hệ thống không tra cứu lại hash theo bộ ba `(volume_id, file_id) + size + mtime_ns`.
   - Đổi tên tệp hoặc di chuyển thư mục làm mất toàn bộ cache cũ, buộc hệ thống phải đọc lại từng byte nội dung đĩa.
5. **Chưa có FTS và Trích xuất văn bản**:
   - Chưa tích hợp FTS5 trigram cho tìm kiếm tên tệp tức thì.
   - Chưa có module trích xuất văn bản (docx, xlsx, pptx, pdf, txt/md) với chuẩn hóa tiếng Việt `normalize_vi`.

---

## 6. Kết Luận Khảo Sát

Hệ thống hiện tại đã có nền tảng cơ bản về tương tác Win32 API, `ntfs-reader` và thuật toán BLAKE3, nhưng đang bị kìm hãm bởi kiến trúc DB phân mảnh, pipeline băm đơn luồng, thiếu khả năng phân biệt HDD/SSD và thiếu cơ chế cache bền vững theo `(volume_id, file_id) + size + mtime_ns`. 

Việc nâng cấp toàn diện theo lộ trình `docs/UPGRADE_SPEC.md` là hoàn toàn khả thi và cần thiết để đưa thời gian quét/băm từ hàng giờ xuống còn vài giây đến vài phút.
