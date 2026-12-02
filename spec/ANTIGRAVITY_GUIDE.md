# Hướng dẫn cho Antigravity: nâng cấp công cụ BLAKE3 hiện tại

> Cách dùng: mở dự án Rust hiện có trong Antigravity, rồi dán **Phần 0 (Prompt khởi động)** vào khung chat của agent. Các phần còn lại là đặc tả chi tiết, hãy để agent đọc file này trong repo (đặt tên `docs/UPGRADE_SPEC.md`). Làm theo từng giai đoạn ở Phần 9, mỗi giai đoạn chạy test xong mới sang giai đoạn tiếp.

---

## 0. Prompt khởi động (dán vào Antigravity)

```
Bạn là kỹ sư Rust cao cấp. Dự án này là công cụ quét và băm file bằng BLAKE3 để dọn file trùng.
Nhiệm vụ: nâng cấp nó theo đặc tả trong docs/UPGRADE_SPEC.md.

Quy tắc làm việc:
1. TRƯỚC KHI SỬA: đọc toàn bộ mã hiện có, tóm tắt kiến trúc hiện tại (module, luồng dữ liệu,
   chỗ gọi BLAKE3, chỗ lưu kết quả nếu có). Viết tóm tắt vào docs/CURRENT_STATE.md.
2. Đưa ra kế hoạch theo từng giai đoạn (Phần 9) và chờ tôi duyệt trước khi viết mã.
3. Mỗi giai đoạn: viết mã, viết test, chạy `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test`.
   Chỉ báo "xong" khi cả ba đều qua.
4. Không xóa hay di chuyển file của người dùng trong bất kỳ trường hợp nào, trừ chế độ
   dọn trùng có xác nhận (Phần 8). Mặc định mọi thao tác phá hủy là dry-run.
5. Không thêm dependency ngoài danh sách ở Phần 7 mà chưa nói lý do. Kiểm tra phiên bản
   mới nhất trên crates.io trước khi ghim vào Cargo.toml.
6. Giữ tương thích ngược: nếu đã có dữ liệu cache cũ, viết migration, không bắt người dùng quét lại.
7. Phần quét MFT/USN (Windows/NTFS) chỉ ĐỌC volume, không bao giờ mở handle ghi. Nếu không đủ quyền
   hoặc ổ không phải NTFS thì tự quay về duyệt thư mục và ghi log lý do. Thử crate `ntfs` và đo hiệu
   năng trước, chỉ viết bộ phân tích MFT riêng khi số đo cho thấy cần.
```

---

## 1. Mục tiêu

1. **Chạy đa nhân, tự chuyển đơn nhân khi làm việc với HDD.** Tự phát hiện loại ổ, có tùy chọn ghi đè thủ công.
2. **Lưu bền vững kết quả băm và index.** Tắt máy bật lại không phải quét hay băm lại. Chỉ xử lý file mới hoặc đã thay đổi.
3. **Thêm tìm kiếm nhanh:** theo tên file/đường dẫn và theo nội dung tài liệu (docx, xlsx, pptx, pdf, md, txt), hỗ trợ tiếng Việt có dấu và không dấu.
4. **Liệt kê file gần tức thì trên Windows/NTFS:** đọc trực tiếp MFT (Master File Table) cho lần quét đầu, cập nhật tăng dần bằng USN Journal cho các lần sau. Tự quay về duyệt thư mục khi không đủ điều kiện (không có quyền admin, ổ không phải NTFS, ổ mạng).

Nguyên tắc xuyên suốt: **chi phí lớn nhất là đọc ổ đĩa, không phải CPU.** Mọi quyết định thiết kế đều nhằm đọc ít byte hơn và đọc theo cách ổ đĩa ưa thích.

---

## 2. Kiến trúc tổng thể

```
        ┌──────────┐   ┌───────────────┐   ┌──────────────────┐
 Ổ đĩa →│ Scanner  │→→ │  SQLite (WAL) │ ←←│ Hash pipeline    │
        │(metadata)│   │ files, hashes │   │ (scheduler theo  │
        └──────────┘   │ FTS5 tên/nội  │   │  loại ổ HDD/SSD) │
                       │ dung, state   │   └──────────────────┘
                       └──────┬────────┘   ┌──────────────────┐
                              ↑            │ Extract pipeline │
                              └────────────│ (tiến trình con, │
                                           │  timeout, giới   │
                                           │  hạn kích thước) │
                                           └──────────────────┘
```

- **Một file SQLite duy nhất** chứa mọi thứ (danh sách file, hash, FTS5). Không dùng thêm kho dữ liệu thứ hai để tránh lệch đồng bộ.
- Chỉ **một luồng ghi DB** (nhận kết quả qua channel, ghi theo lô trong một transaction). Các luồng khác chỉ đọc.
- Các giai đoạn độc lập, mỗi file có trạng thái riêng nên tiến trình có thể dừng và tiếp tục bất kỳ lúc nào.
- **Bộ quét là một giao diện chung (`trait Scanner`) với hai backend:** `MftScanner` (Windows/NTFS, cần quyền admin) và `WalkScanner` (mọi hệ điều hành). Cả hai trả về cùng một kiểu `FileMeta`, nên các tầng phía sau (băm, trích xuất, tìm kiếm) không cần biết dữ liệu đến từ đâu.

---

## 3. Bộ lập lịch theo loại ổ (HDD đơn nhân, SSD đa nhân)

### 3.1 Phát hiện loại ổ

Phát hiện theo **ổ vật lý**, không phải theo ký tự ổ đĩa (hai phân vùng trên cùng một HDD dùng chung đầu đọc).

| Hệ điều hành | Cách phát hiện |
|---|---|
| Linux | Đọc `/sys/block/<dev>/queue/rotational` (`1` = HDD, `0` = SSD/NVMe). Từ `st_dev` suy ra thiết bị, nhớ xử lý LVM/dm và phân vùng (lấy thiết bị cha). |
| Windows | `DeviceIoControl` với `IOCTL_STORAGE_QUERY_PROPERTY`, `StorageDeviceSeekPenaltyProperty` (`IncursSeekPenalty = true` nghĩa là HDD). Số ổ vật lý lấy bằng `IOCTL_STORAGE_GET_DEVICE_NUMBER`. Dùng crate `windows`. |
| macOS | Tạm coi là SSD, cho phép ghi đè thủ công. |
| Ổ mạng / USB không xác định được | **Coi như HDD** (an toàn, chọn hướng đọc tuần tự). |

Có thể dùng crate `sysinfo` (`Disks`, `DiskKind`) cho bản đầu, nhưng phải kiểm tra độ tin cậy trên máy thật. Luôn có đường lui:

```
--io-mode auto|hdd|ssd      (mặc định auto)
--threads N                 (ghi đè số luồng cho SSD)
```

Kết quả phát hiện lưu vào bảng `volumes` để không dò lại mỗi lần chạy, và log rõ ràng: `Ổ D: (disk 1) -> HDD, dùng 1 luồng đọc`.

### 3.2 Chính sách theo loại ổ

| | HDD / không xác định | SSD / NVMe |
|---|---|---|
| Số luồng đọc | **1 luồng cho mỗi ổ vật lý** | `min(số nhân, 8)` luồng cấp file |
| Thứ tự đọc | Sắp theo `phys_hint` (cụm đĩa đầu tiên của file, lấy từ MFT) nếu có, nếu không thì theo đường dẫn, để giảm nhảy đầu đọc | Tùy ý |
| Cách đọc | `read` tuần tự, buffer 1–4 MB, không mmap | `read` bình thường, buffer 1 MB |
| File lớn (≥ 128 MB) | Vẫn 1 luồng. Băm đơn nhân đủ nhanh hơn tốc độ ổ | Dùng `blake3::Hasher::update_rayon` (hoặc `update_mmap_rayon`) để dùng nhiều nhân cho file lớn |
| Hash/extract song song | Để CPU xử lý ở luồng khác khi đang chờ ổ (producer đọc, consumer băm) | Song song hoàn toàn |

Chi tiết quan trọng:

- **Các ổ vật lý khác nhau chạy song song với nhau**, mỗi ổ một hàng đợi riêng. Chỉ trong một ổ HDD mới tuần tự.
- **Kết quả BLAKE3 không phụ thuộc số luồng**, nên cache tạo bởi chế độ nào cũng dùng lại được ở chế độ khác.
- **Không bật mmap mặc định.** mmap có rủi ro với file đang bị khóa, bị cắt ngắn giữa chừng, hoặc nằm trên ổ mạng. Chỉ dùng mmap cho file lớn trên SSD cục bộ và phải bắt lỗi.
- Đa luồng ở cấp "nhiều file nhỏ" chỉ có lợi trên SSD. Trên HDD, nhiều file nhỏ đọc song song làm đầu đọc nhảy liên tục và chậm đi.

### 3.3 Giao diện gợi ý trong mã

```rust
enum DiskKind { Hdd, Ssd, Unknown }

struct IoPolicy {
    readers: usize,          // số luồng đọc cho ổ này
    buf_size: usize,         // kích thước buffer đọc
    sort_by_path: bool,      // HDD: true
    allow_rayon_hash: bool,  // SSD: true cho file >= ngưỡng
    allow_mmap: bool,        // SSD cục bộ: true
}

fn policy_for(kind: DiskKind, cores: usize, overrides: &Overrides) -> IoPolicy { /* ... */ }
```

Mỗi ổ vật lý có một `Scheduler` riêng nhận danh sách việc, áp dụng `IoPolicy`, và đẩy kết quả sang luồng ghi DB.

---

## 4. Lưu bền vững và hạn chế quét lại

### 4.1 Nguyên tắc tái sử dụng (quan trọng nhất)

Một bản ghi hash được **dùng lại** khi bộ ba sau trùng khớp với lần trước:

```
(volume_id, file_id)  +  size  +  mtime_ns
```

- `file_id`: inode (Linux) hoặc File ID/`nFileIndex` (Windows). Nhờ đó **đổi tên hoặc di chuyển file không làm mất hash**. Nếu path đổi mà file_id, size, mtime không đổi thì chỉ cập nhật đường dẫn.
- Nếu `file_id` không có (một số hệ thống file), dùng `(path, size, mtime_ns)` làm khóa dự phòng.
- Dùng `mtime` theo nano giây. Nếu mtime nằm trong vài giây gần đây so với lúc quét, đánh dấu "chưa chắc chắn" và kiểm tra lại lần sau (tránh file đang được ghi).
- Lưu thêm `algo_version` của hàm băm và định nghĩa băm một phần (kích thước đầu/cuối). Đổi tham số thì tự vô hiệu hóa hash cũ.

### 4.2 Lược đồ SQLite (đề xuất)

```sql
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA foreign_keys = ON;

CREATE TABLE volumes (
    volume_id   INTEGER PRIMARY KEY,
    serial      TEXT NOT NULL UNIQUE,   -- serial/UUID của ổ, ổn định giữa các lần cắm
    mount_hint  TEXT,
    disk_kind   TEXT NOT NULL,          -- 'hdd' | 'ssd' | 'unknown'
    kind_source TEXT NOT NULL,          -- 'detected' | 'override'
    fs_type     TEXT                    -- 'NTFS' | 'ReFS' | 'exFAT' | 'ext4' ...
);

-- Trạng thái USN Journal để cập nhật tăng dần (chỉ NTFS)
CREATE TABLE usn_state (
    volume_id         INTEGER PRIMARY KEY REFERENCES volumes(volume_id),
    journal_id        INTEGER NOT NULL,   -- nếu đổi: nhật ký đã bị tạo lại, phải quét lại
    next_usn          INTEGER NOT NULL,   -- mốc đã xử lý xong
    last_full_scan_at INTEGER NOT NULL,
    last_verify_at    INTEGER
);

CREATE TABLE files (
    id            INTEGER PRIMARY KEY,
    volume_id     INTEGER NOT NULL REFERENCES volumes(volume_id),
    file_id       BLOB,                 -- inode (Linux) hoặc File Reference Number (NTFS: 8 byte = chỉ số MFT 48 bit + số thứ tự 16 bit)
    path          TEXT NOT NULL,
    name          TEXT NOT NULL,
    ext           TEXT,
    size          INTEGER NOT NULL,
    mtime_ns      INTEGER NOT NULL,
    nlink         INTEGER NOT NULL DEFAULT 1,
    is_cloud_stub INTEGER NOT NULL DEFAULT 0,
    phys_hint     INTEGER,              -- cụm đĩa (LCN) đầu tiên của dữ liệu file, nếu biết (từ MFT)
    -- băm
    partial_hash  BLOB,                 -- 32 byte
    full_hash     BLOB,                 -- 32 byte
    hash_algo_ver INTEGER,
    -- index nội dung
    extract_state TEXT NOT NULL DEFAULT 'pending', -- pending|done|skipped|error
    extract_err   TEXT,
    last_seen_scan INTEGER NOT NULL,    -- id lần quét, để phát hiện file đã bị xóa
    UNIQUE (volume_id, path)
);
CREATE INDEX idx_files_size      ON files(size);
CREATE INDEX idx_files_fullhash  ON files(full_hash) WHERE full_hash IS NOT NULL;
CREATE INDEX idx_files_fileid    ON files(volume_id, file_id);
CREATE INDEX idx_files_extract   ON files(extract_state) WHERE extract_state = 'pending';

-- Tìm theo tên/đường dẫn (tìm được chuỗi con giữa tên file)
CREATE VIRTUAL TABLE name_fts USING fts5(
    name_norm, path_norm,
    content = '', tokenize = 'trigram'
);

-- Nội dung tài liệu: lưu theo NỘI DUNG (hash), không theo đường dẫn
CREATE TABLE docs (
    content_key BLOB PRIMARY KEY,       -- full_hash của file
    text_len    INTEGER NOT NULL
);
CREATE VIRTUAL TABLE content_fts USING fts5(
    text_vi,      -- NFC, chữ thường, GIỮ dấu
    text_ascii,   -- không dấu, đ -> d
    tokenize = 'unicode61 remove_diacritics 0'
);
-- rowid của content_fts = docs.rowid, map về nhiều file qua full_hash trong bảng files
```

Ghi chú:
- Khi kích thước DB lớn, nên dùng `content = ''` (contentless) cho FTS tên file và chỉ giữ đoạn trích (snippet) nếu cần hiển thị. Agent cần cân nhắc: contentless không hỗ trợ `snippet()`/`highlight()`. Nếu muốn hiển thị đoạn trích thì lưu text trong bảng thường và dùng FTS5 external content.
- `trigram` cần SQLite ≥ 3.34. `rusqlite` với feature `bundled` đáp ứng.
- Xóa file khỏi disk thì dọn bản ghi bằng `last_seen_scan`, và dọn mục FTS không còn file nào tham chiếu.

### 4.3 Bộ quét (Scanner): MFT, USN Journal và duyệt thư mục

#### 4.3.1 Chọn backend

```rust
trait Scanner {
    fn scan(&self, vol: &Volume, sink: Sender<FileMeta>) -> Result<ScanStats>;
}
```

| Điều kiện | Backend |
|---|---|
| Windows, ổ cục bộ NTFS, có quyền admin (hoặc có helper quyền cao) | `MftScanner` + USN Journal |
| Windows, NTFS nhưng không có quyền | `WalkScanner`, in một dòng gợi ý chạy admin để quét nhanh hơn |
| ReFS, exFAT, FAT32, ổ mạng, ổ ảo | `WalkScanner` |
| Linux, macOS | `WalkScanner` (kèm `notify` ở giai đoạn tùy chọn) |

- Cờ CLI: `--scan-mode auto|mft|walk` (mặc định `auto`).
- Với `mft` mà không đủ điều kiện thì **báo lỗi rõ lý do**, không âm thầm đổi backend. Chỉ `auto` mới tự quay về `walk`, và phải ghi log lý do.
- MFT chỉ làm nhanh bước **liệt kê metadata**. Nội dung file vẫn đọc bằng API thường, nên băm và trích xuất không nhanh hơn nhờ MFT.

#### 4.3.2 Quét toàn bộ bằng MFT (lần đầu, hoặc khi buộc phải quét lại)

Ý tưởng: thay vì gọi API cho từng thư mục và từng file (hàng triệu lần gọi), đọc bảng MFT của NTFS một lượt tuần tự. Mỗi file có một bản ghi (thường 1024 byte) chứa tên, thư mục cha, kích thước, thời gian, thuộc tính. Thời gian thực tế phụ thuộc ổ và số file, **phải đo** (kỳ vọng vài giây tới vài chục giây cho vài triệu file trên SSD, không được ghi con số này vào báo cáo nếu chưa đo).

Các bước:

1. Mở volume **chỉ đọc**: `\\.\D:` bằng `CreateFileW`, `GENERIC_READ`, `FILE_SHARE_READ | FILE_SHARE_WRITE`. Không bao giờ mở quyền ghi.
2. Đọc boot sector: `bytes_per_sector`, `sectors_per_cluster`, `mft_start_lcn`, kích thước một bản ghi MFT (`clusters_per_mft_record`).
3. **Ghi lại `NextUsn` và `JournalID` (`FSCTL_QUERY_USN_JOURNAL`) TRƯỚC khi đọc MFT.** Đây là mốc để bù các thay đổi xảy ra trong lúc quét (xem 4.3.3).
4. Lấy các đoạn dữ liệu (data runs) của chính `$MFT` (bản ghi số 0, thuộc tính `$DATA`), vì MFT có thể bị phân mảnh. Đọc tuần tự từng đoạn theo khối lớn (4–16 MB). Trên volume, offset và độ dài mỗi lần đọc phải căn theo kích thước sector.
5. Với mỗi bản ghi:
   - Kiểm tra chữ ký `FILE` và áp dụng **fixup** (update sequence array) trước khi đọc nội dung. Fixup lỗi thì bỏ qua bản ghi và đếm vào thống kê lỗi.
   - Bỏ bản ghi không dùng (cờ `in-use` tắt) và các bản ghi siêu dữ liệu hệ thống (chỉ số < 24, mục dưới `$Extend`). **Riêng bản ghi số 5 (thư mục gốc) phải giữ lại** làm gốc để dựng đường dẫn.
   - Bản ghi mở rộng (trường base record khác 0) thì gộp vào bản ghi gốc. Nếu có `$ATTRIBUTE_LIST` thì đi theo để lấy đủ thuộc tính.
   - Chỉ đọc các thuộc tính cần dùng: `$STANDARD_INFORMATION` (thời gian sửa đổi, thuộc tính file), `$FILE_NAME` (tên, thư mục cha), `$DATA` không tên (kích thước thật, resident hay non-resident), `$REPARSE_POINT` (loại reparse), và đoạn dữ liệu đầu tiên của `$DATA` để lấy `phys_hint` (LCN đầu tiên).
   - Bỏ các tên thuộc không gian DOS (8.3) để không đếm trùng. Mỗi `$FILE_NAME` còn lại (khác thư mục cha hoặc khác tên) là **một liên kết cứng**, sinh một dòng `FileMeta` riêng, cùng `file_id`.
   - `size` lấy từ `$DATA` (kích thước logic, không phải dung lượng chiếm đĩa). **Không tin kích thước trong `$FILE_NAME`** vì có thể cũ. Luồng dữ liệu phụ (ADS) bỏ qua.
   - `mtime` lấy từ `$STANDARD_INFORMATION` (cùng giá trị API Windows trả về), không dùng thời gian trong `$FILE_NAME`.
6. **Dựng đường dẫn:** giữ trong bộ nhớ bảng (chỉ số MFT → cha, tên) cho thư mục theo cấu trúc gọn (mảng theo chỉ số), rồi đi ngược lên cha để dựng đường dẫn đầy đủ, có ghi nhớ kết quả (memoization). Phải xử lý: bản ghi cha không tìm thấy (mồ côi: bỏ qua và đếm), vòng lặp (giới hạn độ sâu), đường dẫn dài hơn 260 ký tự (dùng tiền tố `\\?\`). Giải phóng bảng này sau khi dựng xong.
7. **Song song đúng chỗ:** MỘT luồng đọc tuần tự (kể cả trên SSD), nhiều luồng phân tích bản ghi bằng `rayon` vì phần này tốn CPU. Đọc MFT là đọc tuần tự nên không gây nhảy đầu đọc ngay cả trên HDD.
8. Đẩy `FileMeta` qua channel vào luồng ghi DB, ghi theo lô (vài chục nghìn dòng mỗi transaction).
9. Cuối cùng lưu `JournalID` và `NextUsn` (đã ghi ở bước 3) vào `usn_state`, rồi **áp dụng bù các thay đổi** từ mốc đó (4.3.3) trước khi coi lần quét là hoàn tất.

Cách triển khai khuyến nghị:
- **Bản đầu dùng crate `ntfs`** (trình phân tích NTFS thuần Rust, ưu tiên độ đúng) để có kết quả chính xác, rồi đo hiệu năng.
- Chỉ khi quá chậm mới viết bộ phân tích tối thiểu riêng (chỉ các thuộc tính ở trên), và giữ bản dùng crate làm chuẩn đối chiếu trong test. Crate `mft` (phục vụ pháp y) cũng có thể dùng để đối chiếu.
- Phương án dự phòng, **không dùng làm chính:** `FSCTL_ENUM_USN_DATA` liệt kê tên và quan hệ cha con rất nhanh nhưng **không có kích thước và mtime**, nên chỉ đủ cho tìm theo tên.

#### 4.3.3 Cập nhật tăng dần bằng USN Journal

Sau lần quét MFT đầu, các lần sau không đọc lại MFT mà đọc nhật ký thay đổi của NTFS.

1. Khi khởi động: `FSCTL_QUERY_USN_JOURNAL` lấy `JournalID`, `FirstUsn`, `NextUsn`, `LowestValidUsn`.
2. **Phải quay về quét MFT đầy đủ (4.3.2)** nếu có một trong các điều kiện:
   - chưa có dòng `usn_state` cho ổ này
   - `JournalID` khác lần trước (nhật ký bị xóa rồi tạo lại)
   - `saved_next_usn < FirstUsn` hoặc `< LowestValidUsn` (nhật ký đầy và đã cắt bỏ các thay đổi cũ, các thay đổi đó đã mất)
   - serial của volume đổi
   - nhật ký chưa bật: hỏi người dùng trước khi tạo (`FSCTL_CREATE_USN_JOURNAL`). Mặc định chỉ báo lỗi và dùng `walk`.
3. Ngược lại: `FSCTL_READ_USN_JOURNAL` từ `saved_next_usn`, đọc từng lô bản ghi `USN_RECORD_V2` (V3 cho ReFS/ID 128 bit) tới hết. Mỗi bản ghi có `FileReferenceNumber`, `ParentFileReferenceNumber`, `Reason`, tên.
4. Gộp các bản ghi theo `FileReferenceNumber` thành một tập "file cần kiểm tra lại" (nhiều sự kiện của cùng file chỉ xử lý một lần). Với mỗi file:
   - bị xóa và không còn tồn tại → xóa dòng trong `files` và mục FTS tương ứng
   - tạo mới, đổi tên, ghi đè/mở rộng/cắt ngắn dữ liệu → mở theo ID (`OpenFileById`) lấy `size`, `mtime`, đường dẫn mới, rồi cập nhật dòng. Nếu `(size, mtime)` đổi thì xóa hash và đặt `extract_state='pending'`. Nếu chỉ đổi tên/di chuyển thì **giữ nguyên hash**.
   - ưu tiên chốt khi thấy `USN_REASON_CLOSE` (file đã đóng, tránh xử lý file đang ghi dở). Nếu xử lý sớm hơn thì đánh dấu "chưa chắc chắn" để kiểm tra lại lần sau.
5. **Đổi tên/di chuyển thư mục:** nhật ký chỉ có một sự kiện cho thư mục nhưng đường dẫn của mọi file con đều đổi. Xử lý bằng cập nhật tiền tố trong cùng một transaction:
   `UPDATE files SET path = :new || substr(path, :old_len + 1) WHERE volume_id = :v AND path LIKE :old || '\%' ESCAPE '^'` (nhớ escape ký tự đặc biệt của LIKE), rồi đưa các dòng bị ảnh hưởng vào hàng đợi làm lại `name_fts` (rẻ, không cần trích xuất lại nội dung).
6. Chỉ cập nhật `usn_state.next_usn` **trong cùng transaction** với việc ghi kết quả của lô đó. Nếu tắt máy giữa chừng, lần sau đọc lại từ mốc cũ, nên mọi thao tác phải **idempotent** (làm lại không gây sai hay trùng dòng).
7. `file_id` đầy đủ 64 bit gồm cả số thứ tự của bản ghi MFT. Nếu số thứ tự khác lần trước thì bản ghi MFT đã được tái sử dụng cho file khác: coi là file mới, không dùng lại hash cũ.
8. Chạy khi khởi động (thường mất vài giây) và có thể chạy định kỳ (ví dụ 30–60 giây) khi ứng dụng đang mở. Không cần theo dõi liên tục.

Vẫn giữ **quét xác minh định kỳ** (mặc định mỗi tuần hoặc theo lệnh `--verify-scan`): quét MFT rồi đối chiếu với DB để bắt các sai lệch do lỗi hoặc nhật ký bị bỏ sót, in số dòng sai lệch ra báo cáo.

#### 4.3.4 Quyền admin và an toàn

- Mở volume để đọc MFT và USN Journal **cần quyền Administrator**.
- **Kiến trúc khuyến nghị:** tách một tiến trình phụ (`helper`) chạy quyền cao, chỉ làm hai việc là quét MFT và đọc USN, rồi trả metadata về tiến trình chính qua named pipe (hoặc file tạm chỉ tài khoản hiện tại đọc được). Tiến trình chính (băm, đọc nội dung, giao diện) chạy bằng quyền người dùng thường. Lý do: tiến trình quyền cao đọc được file của mọi người dùng, bỏ qua ACL.
- Bản đầu được phép chạy toàn bộ app bằng quyền admin cho máy cá nhân, với điều kiện: in cảnh báo, và **vẫn đọc nội dung file bằng API thường**, không đọc nội dung qua volume thô.
- Quét MFT bỏ qua quyền truy cập từng file, nên **tên file của người dùng khác cũng hiện ra**. Với máy dùng chung, lọc kết quả theo quyền của người dùng hiện tại (kiểm tra quyền truy cập khi hiển thị kết quả) hoặc giới hạn trong thư mục của người dùng.
- Mã **không được có đường nào ghi vào volume handle** (không `WriteFile`, không `FSCTL` thay đổi dữ liệu). Ngoại lệ duy nhất là `FSCTL_CREATE_USN_JOURNAL` và chỉ khi người dùng đồng ý.
- Volume lỗi hoặc dirty: nếu tỷ lệ bản ghi lỗi fixup vượt ngưỡng (đề xuất 1%) thì dừng, báo cáo, quay về `walk`. Ghi vào bảng staging rồi mới đổi tên/hoán đổi khi thành công, **không để DB ở trạng thái nửa vời**.
- Ổ BitLocker đã mở khóa đọc bình thường. Ổ đang khóa thì bỏ qua và báo.

#### 4.3.5 Hai backend phải cho kết quả giống nhau

Nếu không, chuyển qua lại giữa MFT và walk sẽ làm cache mất hiệu lực hoặc nhận diện sai.
- `mtime_ns`: một hàm dùng chung đổi FILETIME (đơn vị 100 ns từ năm 1601) sang ns Unix: `(ft - 116_444_736_000_000_000) * 100`. Walk lấy từ cùng nguồn thời gian (độ phân giải 100 ns). Có test khẳng định hai backend ra cùng giá trị.
- `file_id`: walk lấy File ID qua `GetFileInformationByHandle` (crate `windows`), cùng định dạng 64 bit với FRN trong MFT.
- `path`: cùng quy tắc lưu (có/không tiền tố `\\?\`, kiểu dấu gạch, so sánh không phân biệt hoa thường trên Windows).
- `size`, `nlink`, cờ cloud/reparse: cùng định nghĩa ở cả hai backend.
- Có test đối chiếu: quét một cây thư mục thử bằng cả hai backend rồi so sánh toàn bộ tập `FileMeta`.

#### 4.3.6 Duyệt thư mục và quét tăng dần (mọi hệ điều hành, và là phương án dự phòng)

1. Duyệt thư mục, **chỉ lấy metadata** (size, mtime, file_id, nlink, thuộc tính). Chưa đọc nội dung file nào.
2. So với bảng `files`:
   - khớp `(file_id, size, mtime_ns)` → giữ nguyên hash và trạng thái extract, chỉ cập nhật `last_seen_scan`
   - khác → xóa `partial_hash`, `full_hash`, đặt `extract_state='pending'`
   - mới → thêm
   - không còn thấy → xóa sau khi quét xong
3. Việc quét metadata lần sau cần nhanh (hàng trăm nghìn file trong vài giây trên SSD). Có thể cắt ngắn thêm bằng so sánh mtime của thư mục, nhưng **không tin hoàn toàn** vì mtime thư mục không phản ánh thay đổi ở cấp con.
4. Trên Windows/NTFS, bước 1 được thay bằng quét MFT và cập nhật bằng USN Journal (4.3.2–4.3.3). Trên Linux/macOS dùng `notify` (inotify/fanotify/FSEvents) chỉ để cập nhật nhanh thêm. **Luôn giữ quét mtime khi khởi động** vì watcher có thể bỏ sót sự kiện khi app tắt hoặc tràn buffer.

### 4.4 Chỉ băm khi thật sự cần

Pipeline dọn trùng, đọc cache trước ở mọi bước:

1. Nhóm theo `size`. Size nào chỉ có 1 file thì bỏ qua. Bỏ file nhỏ hơn ngưỡng cấu hình (mặc định 4 KB).
2. Loại file cùng `(volume_id, file_id)` (hardlink). Đây không phải bản trùng thật.
3. Với nhóm còn lại: băm **đầu + cuối** file (mặc định 16 KB mỗi đoạn, có thể cấu hình), BLAKE3. Dùng cache nếu đã có.
4. Với nhóm còn trùng sau bước 3: băm toàn phần. Dùng cache nếu đã có.
5. Nhóm theo `full_hash`. Mỗi nhóm có ≥ 2 file khác `file_id` là một nhóm trùng.

Không giả định lấy mẫu loại được "99.9%". Với file cùng header hoặc cùng kích thước cố định (ảnh VM, DB preallocate, log), lấy mẫu loại được rất ít, nên bước 4 vẫn phải chạy đúng. Hãy đo tỷ lệ thật và in ra trong báo cáo.

### 4.5 Gộp đọc: băm và trích xuất trong cùng một lần đọc

Với tài liệu nhỏ (mặc định ≤ 50 MB, cấu hình được): đọc file **một lần** vào bộ nhớ, tính `full_hash` và đưa chính buffer đó cho bộ trích xuất text. Như vậy nội dung tài liệu không bị đọc hai lần. File trùng nội dung chỉ trích xuất một lần (khóa `content_key = full_hash`), file thứ hai chỉ cần liên kết.

---

## 5. Index và tìm kiếm tài liệu

### 5.1 Hai loại tìm kiếm

1. **Tên file / đường dẫn** (làm trước, dùng nhiều nhất): bảng `name_fts` với tokenizer `trigram`. Truy vấn gõ vài ký tự bất kỳ đều ra kết quả.
2. **Nội dung tài liệu:** bảng `content_fts`, xếp hạng bằng `bm25()` của FTS5. Tên file khớp nên được cộng điểm cao hơn nội dung khớp.

Chỉ cân nhắc chuyển sang `tantivy` khi dữ liệu vượt vài trăm nghìn tài liệu hoặc FTS5 không đáp ứng độ trễ. Khi đó vẫn giữ SQLite làm nguồn sự thật và dùng `docs.id` làm khóa, không dùng `full_hash` (file duy nhất có thể chưa có full_hash).

### 5.2 Chuẩn hóa tiếng Việt (bắt buộc, có test)

Viết một hàm dùng chung cho **cả lúc lập chỉ mục lẫn lúc truy vấn**:

```rust
fn normalize_vi(s: &str) -> (String /*có dấu*/, String /*không dấu*/) {
    // 1. Chuẩn hóa Unicode về NFC (unicode-normalization)
    // 2. Chuyển chữ thường (lưu ý Đ -> đ)
    // 3. Bản có dấu: giữ nguyên sau bước 2
    // 4. Bản không dấu: NFD -> bỏ ký tự kết hợp (U+0300..U+036F) -> NFC,
    //    rồi thay thủ công 'đ' -> 'd' (đ KHÔNG phải ký tự ghép nên bước NFD không xử lý được)
}
```

Các bẫy cần test:
- Hai cách gõ "ệ" (dựng sẵn và tổ hợp) phải cho cùng kết quả sau chuẩn hóa NFC.
- `Đường` → `duong`, `ĐẠI HỌC` → `dai hoc`.
- Truy vấn `hop dong` phải ra `Hợp đồng`.
- Truy vấn có dấu `hợp đồng` ưu tiên kết quả khớp có dấu (cộng điểm), nhưng vẫn ra kết quả không dấu.
- Tiếng Việt tách âm tiết bằng khoảng trắng nên tách theo khoảng trắng là đủ ở bản đầu. Hỗ trợ tìm cụm từ trong ngoặc kép để khớp từ ghép.

Không dùng tính năng `remove_diacritics` có sẵn của FTS5 để thay cho bước trên, vì nó xử lý không nhất quán với `đ`. Tự chuẩn hóa rồi lưu hai cột.

### 5.3 Bộ trích xuất văn bản

| Định dạng | Cách làm |
|---|---|
| `.docx` | Giải nén bằng `zip`, đọc `word/document.xml`, lọc nội dung thẻ `<w:t>` bằng `quick-xml`. Thêm header/footer nếu cần. |
| `.xlsx` | `calamine`, gom giá trị ô theo trang tính. Giới hạn số dòng/ô. |
| `.pptx` | Giải nén, đọc `ppt/slides/slide*.xml`, lọc thẻ `<a:t>`. |
| `.pdf` | `pdf-extract` hoặc `lopdf` cho PDF có text layer. PDF scan hoặc lỗi font thì đánh dấu `skipped` với lý do `needs_ocr` (OCR là giai đoạn mở rộng, dùng Tesseract `vie`). |
| `.md`, `.txt`, `.csv`, mã nguồn | Dò encoding bằng `chardetng` + `encoding_rs` (UTF-8, UTF-16, Windows-1258...). Không giả định UTF-8. |
| `.doc`, `.xls`, `.ppt`, `.rtf`, `.odt` | Giai đoạn mở rộng. Ghi `skipped` với lý do `unsupported`, không bỏ qua im lặng. |

Yêu cầu an toàn cho trích xuất:
- Chạy trong **tiến trình con hoặc luồng có giám sát**, có **timeout** (mặc định 30 giây/file) và **giới hạn bộ nhớ/kích thước text** (mặc định 5 MB text/file).
- Chặn zip bomb: giới hạn kích thước giải nén và tỷ lệ nén.
- Một file lỗi không được làm dừng cả tiến trình. Ghi `extract_state='error'` kèm `extract_err` và đi tiếp. Lần sau chỉ thử lại nếu file đổi hoặc người dùng yêu cầu.
- Chuẩn hóa text bằng `normalize_vi` rồi mới ghi vào FTS.

### 5.4 Truy vấn

```
timkiem <từ khóa>                  # tìm tên + nội dung, gộp kết quả, xếp hạng
timkiem --name  <từ khóa>          # chỉ tên/đường dẫn
timkiem --content "<cụm từ>"       # chỉ nội dung
timkiem --ext docx,pdf --min-size 1MB --since 2026-01-01
```

Kết quả hiển thị: đường dẫn, kích thước, ngày sửa, đoạn trích có tô sáng. Nếu nội dung trùng ở nhiều đường dẫn thì gom lại thành một dòng kèm "và N bản trùng".

---

## 6. Tính toàn vẹn và các trường hợp biên (agent phải xử lý)

- **Hardlink:** cùng `(volume_id, file_id)` thì không tính là trùng.
- **Symlink / junction:** mặc định không đi theo, tránh vòng lặp và đếm hai lần.
- **File cloud "chỉ trực tuyến"** (OneDrive, Google Drive, Dropbox): nhận biết qua thuộc tính reparse/offline (Windows) rồi **bỏ qua**, tuyệt đối không đọc vì sẽ kích hoạt tải về. Ghi `is_cloud_stub=1`.
- **File bị khóa hoặc đang ghi:** bỏ qua, thử lại lần sau, không báo lỗi nghiêm trọng.
- **File thay đổi trong lúc đọc:** lấy `(size, mtime_ns)` trước và sau khi băm. Nếu khác thì hủy kết quả và đánh dấu để làm lại.
- **Thư mục loại trừ mặc định:** thư mục hệ thống, `.git`, `node_modules`, `$RECYCLE.BIN`, `System Volume Information`. Cấu hình được.
- **Đường dẫn không phải UTF-8** (Linux) hoặc quá dài (Windows): lưu dạng byte/`OsString`, không làm sập tiến trình.
- **Đổi ổ đĩa:** nhận diện ổ theo serial/UUID chứ không theo ký tự ổ, để cắm ổ ngoài vào cổng khác vẫn dùng lại cache.
- **Reparse point (đọc loại `IO_REPARSE_TAG_*` từ MFT):** symlink và junction bỏ qua. Tag của cloud (OneDrive...) hoặc cờ `RECALL_ON_DATA_ACCESS`/`RECALL_ON_OPEN`/`OFFLINE` thì đặt `is_cloud_stub=1` và không bao giờ đọc nội dung. Tag lạ (ví dụ dữ liệu khử trùng của Windows) thì bỏ qua và ghi cảnh báo.
- **File hệ thống rất lớn và bị khóa** (`pagefile.sys`, `hiberfil.sys`, `swapfile.sys`...) xuất hiện trong MFT: loại theo danh sách ngay lúc quét để không cố băm.
- **Dữ liệu NTFS đặc biệt:** file nhỏ lưu thẳng trong bản ghi MFT (resident) vẫn phải có `size` đúng. File sparse hoặc nén dùng kích thước logic. Tên DOS 8.3 và luồng dữ liệu phụ (ADS) không tạo thêm dòng.
- **Thư mục bị đổi tên:** cập nhật tiền tố đường dẫn của cả cây con trong một transaction (4.3.3, bước 5), không quét lại.

---

## 7. Thư viện (crate) gợi ý

Agent phải kiểm tra phiên bản mới nhất và cấu hình feature đúng trước khi ghim.

| Nhiệm vụ | Crate |
|---|---|
| Băm | `blake3` (feature `rayon`, `mmap` chỉ bật có điều kiện) |
| Duyệt thư mục | `ignore` hoặc `jwalk` |
| Song song | `rayon` hoặc `crossbeam` (channel, thread pool tự quản cho từng ổ) |
| CSDL | `rusqlite` (feature `bundled`) |
| Chuẩn hóa Unicode | `unicode-normalization` |
| Encoding | `encoding_rs`, `chardetng` |
| Giải nén / XML | `zip`, `quick-xml` |
| Excel / PDF | `calamine`, `pdf-extract` hoặc `lopdf` |
| Dò loại ổ | `sysinfo` (đối chiếu), `windows` (Windows), đọc `/sys` (Linux) |
| Quét MFT / USN (Windows) | `windows` (bật các feature cần như `Win32_Storage_FileSystem`, `Win32_System_Ioctl`, `Win32_System_IO`). Bản đầu dùng `ntfs` để phân tích MFT. `mft` chỉ để đối chiếu kiểm thử. |
| Thùng rác | `trash` |
| CLI / log | `clap`, `tracing` |
| Theo dõi thay đổi (giai đoạn 6) | `notify` |

---

## 8. Dọn trùng an toàn

- Mặc định chỉ **báo cáo**. Mọi thao tác xóa phải có `--apply` và xác nhận.
- Có `--dry-run` hiển thị chính xác file nào sẽ giữ, file nào sẽ xử lý, và dung lượng giải phóng.
- Xử lý bằng **chuyển vào thùng rác** (`trash`) hoặc thay bằng hardlink/reflink, không xóa vĩnh viễn.
- **Xác minh lần cuối** ngay trước khi thao tác: băm lại hoặc so sánh byte hai file (một lần đọc nữa), vì file có thể đã đổi từ lúc quét.
- Luôn giữ ít nhất một bản trong mỗi nhóm trùng. Có quy tắc chọn bản giữ (đường dẫn ngắn nhất, thư mục ưu tiên, bản cũ nhất).
- Ghi nhật ký hành động để hoàn tác.

---

## 9. Lộ trình theo giai đoạn (mỗi giai đoạn có tiêu chí hoàn thành)

### Giai đoạn 0: Khảo sát
- Đọc mã hiện có, viết `docs/CURRENT_STATE.md`, thêm benchmark cơ sở (thời gian quét + băm trên bộ dữ liệu mẫu).
- **Xong khi:** có tóm tắt và số đo ban đầu để so sánh.

### Giai đoạn 1: Lưu bền vững (SQLite)
- Tạo lược đồ, migration, luồng ghi DB đơn, `trait Scanner` với backend `WalkScanner`, quét tăng dần theo 4.3.6.
- **Xong khi:** chạy lần 2 trên cùng dữ liệu không đọc lại nội dung file nào (kiểm tra bằng bộ đếm byte đã đọc), đổi tên file không mất hash.

### Giai đoạn 2: Quét MFT (Windows/NTFS)
- Cài `MftScanner` theo 4.3.2, cờ `--scan-mode`, hàm đổi FILETIME dùng chung, dựng đường dẫn, lấy `phys_hint`.
- Bản đầu dùng crate `ntfs`, đo hiệu năng, chỉ viết bộ phân tích riêng nếu số đo cho thấy cần.
- **Xong khi:** test 12, 16, 17, 19, 20 qua. Số đo thời gian quét MFT so với walk trên cùng ổ được ghi vào báo cáo.

### Giai đoạn 3: USN Journal (cập nhật tăng dần)
- Cài 4.3.3: bảng `usn_state`, đọc nhật ký, các điều kiện quay về quét đầy đủ, xử lý đổi tên thư mục, bước bù thay đổi sau khi quét MFT, tính idempotent, quét xác minh định kỳ.
- Tách helper quyền cao theo 4.3.4. Nếu bản đầu chưa tách thì phải in cảnh báo khi chạy admin toàn bộ.
- **Xong khi:** test 13, 14, 15, 18 qua. Khởi động lần sau cập nhật xong trong vài giây.

### Giai đoạn 4: Bộ lập lịch theo loại ổ
- Phát hiện HDD/SSD, `IoPolicy`, hàng đợi riêng cho mỗi ổ vật lý, cờ `--io-mode`.
- **Xong khi:** trên HDD số luồng đọc = 1 và log ghi rõ; trên SSD dùng nhiều nhân; kết quả hash giống hệt giữa hai chế độ.

### Giai đoạn 5: Pipeline dọn trùng dùng cache
- Cài đặt 4.4 (size → đầu/cuối → toàn phần), loại hardlink, bỏ file cloud, báo cáo, dry-run, thùng rác.
- **Xong khi:** các test biên ở Phần 10 qua hết, và in được thống kê "số file loại ở mỗi tầng".

### Giai đoạn 6: Tìm kiếm tên file
- `name_fts` trigram, lệnh `timkiem --name`.
- **Xong khi:** truy vấn trên khoảng 1 triệu bản ghi trả lời dưới 50 ms (đo thật, báo số liệu).

### Giai đoạn 7: Trích xuất và tìm kiếm nội dung
- Bộ trích xuất theo 5.3, gộp đọc theo 4.5, `normalize_vi`, `content_fts`, lệnh `timkiem --content`, xếp hạng và đoạn trích.
- **Xong khi:** tìm `hop dong` ra `Hợp đồng`, file trùng nội dung chỉ trích xuất một lần, file hỏng không làm dừng tiến trình.

### Giai đoạn 8 (tùy chọn): Theo dõi thay đổi trên Linux/macOS
- `notify` (inotify/fanotify/FSEvents), luôn giữ quét mtime khi khởi động. Windows/NTFS đã dùng USN Journal ở Giai đoạn 3 nên không cần.

### Giai đoạn 9 (tùy chọn): Mở rộng
- OCR tiếng Việt cho PDF scan, hash cảm nhận cho ảnh gần giống, tìm kiếm ngữ nghĩa.
- Dịch vụ Windows chạy nền cho helper quyền cao, để không phải bật UAC mỗi lần chạy.
- ReFS: dùng USN V3 cho thay đổi, nhưng ReFS không có bảng MFT nên vẫn phải duyệt thư mục để lấy kích thước.
- Linux: cân nhắc `FIEMAP` để sắp thứ tự đọc theo vị trí vật lý cho HDD (tương tự `phys_hint` từ MFT trên Windows).

---

## 10. Bộ test bắt buộc

1. **Tái sử dụng cache:** quét hai lần, lần hai đọc 0 byte nội dung. Sửa 1 file thì chỉ file đó được băm lại.
2. **Đổi tên/di chuyển:** hash giữ nguyên, chỉ đường dẫn thay đổi.
3. **Hardlink:** hai hardlink không bị báo trùng.
4. **Cùng size, khác nội dung, cùng đầu và cuối:** phải bị loại ở bước băm toàn phần.
5. **File đổi giữa chừng:** kết quả bị hủy, không ghi hash sai vào DB.
6. **Hash nhất quán:** đơn nhân, đa nhân, `update_rayon` cho cùng kết quả.
7. **Lập lịch:** giả lập `DiskKind::Hdd` thì `readers == 1`, `DiskKind::Ssd` thì `readers > 1`, ổ không xác định thì xử lý như HDD.
8. **Tiếng Việt:** các ca ở mục 5.2, gồm NFC/NFD và `đ`.
9. **Trích xuất lỗi:** PDF hỏng, docx rỗng, zip bomb, file mã hóa: không crash, có `extract_err`.
10. **Cloud placeholder:** file có thuộc tính offline không bị đọc (kiểm tra bằng bộ đếm byte).
11. **Khôi phục sau khi tắt giữa chừng:** dừng tiến trình đột ngột rồi chạy lại, tiếp tục đúng chỗ, DB không hỏng.

Test cho quét MFT và USN (chạy trên Windows/NTFS, dùng ổ ảo VHD để thử an toàn):

12. **MFT so với walk:** quét một cây thư mục thử bằng cả hai backend, tập `(file_id, path, size, mtime_ns, nlink)` phải giống hệt.
13. **USN cập nhật đúng:** tạo, sửa, xóa, đổi tên file và đổi tên một thư mục có nhiều file con rồi chạy cập nhật. DB phải khớp thực tế, và file chỉ đổi tên vẫn giữ hash cũ.
14. **Điều kiện quay về quét đầy đủ:** xóa và tạo lại nhật ký, hoặc đặt `saved_next_usn` nhỏ hơn `FirstUsn`, thì hệ thống phải tự quét MFT đầy đủ.
15. **Thay đổi trong lúc đang quét MFT:** tạo/xóa file trong khi quét, sau bước bù USN DB phải khớp thực tế.
16. **Không đủ điều kiện:** không có quyền admin, ổ không phải NTFS, ổ mạng. Chế độ `auto` rơi về walk và ghi log lý do, chế độ `--scan-mode mft` báo lỗi rõ ràng.
17. **Trường hợp biên NTFS:** hardlink (nhiều `$FILE_NAME`), bản ghi MFT bị tái sử dụng (số thứ tự khác), đường dẫn dài hơn 260 ký tự, tên Unicode, ADS, file sparse/nén, file nhỏ resident, tên DOS 8.3 không bị đếm hai lần.
18. **Idempotent:** dừng đột ngột giữa lúc áp dụng USN rồi chạy lại, không lỗi và không sinh dòng trùng.
19. **Bản ghi MFT hỏng:** bản ghi fixup sai bị bỏ qua và đếm. Vượt ngưỡng thì dừng và quay về walk, DB không bị ghi dở.
20. **Chỉ đọc:** kiểm tra mã và handle: volume chỉ mở với `GENERIC_READ`, không có lời gọi ghi nào.

---

## 11. Tiêu chí chấp nhận cuối cùng

- Lần quét thứ hai trên dữ liệu không đổi hoàn thành chủ yếu bằng đọc metadata, thời gian vài giây tới vài chục giây tùy số file, không đọc nội dung.
- Trên HDD, tốc độ băm bằng hoặc cao hơn bản đa luồng cũ (không còn hiện tượng đầu đọc nhảy).
- Trên SSD, tận dụng nhiều nhân và nhanh hơn bản đơn nhân rõ rệt với tập file lớn.
- Tìm theo tên trả kết quả tức thì. Tìm theo nội dung trả kết quả dưới vài trăm mili giây với tập vài trăm nghìn tài liệu.
- Không có thao tác xóa nào xảy ra nếu người dùng chưa xác nhận.
- Trên Windows/NTFS có quyền admin: quét lần đầu bằng MFT nhanh hơn rõ rệt so với duyệt thư mục (báo số đo thật của cả hai trên cùng một ổ), và các lần sau cập nhật bằng USN chỉ tốn vài giây.
- MFT và walk cho cùng tập metadata (qua test đối chiếu), và không có đường nào ghi vào volume.
- Báo cáo kèm số liệu đo thật (không dùng số ước lượng), và ghi rõ giới hạn đã biết.
