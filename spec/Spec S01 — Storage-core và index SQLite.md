# Spec S01 — Storage-core và index SQLite

Phiên bản 1 · Trạng thái: **Draft** · 11/11/2026 · Chế độ quy trình: **GỌN** (G2 và G4)

**Điều kiện đóng băng (G2):** B0 qua G5; S00 qua G5 (có baseline để chốt các mục tiêu đánh dấu «cần đo»); `B0-survey.md` cho biết vị trí code quét, lệnh Tauri và Treemap hiện tại. **CR-001 đã được Bùi duyệt ngày 11/11/2026** (mục 2.3).

```
---
id: S01
version: 1
status: draft
depends_on: [B0, S00]
mode: lean
acceptance: [S01-AC-01, S01-AC-02, S01-AC-03, S01-AC-04, S01-AC-05, S01-AC-06, S01-AC-07, S01-AC-08, S01-AC-09, S01-AC-10, S01-AC-11, S01-AC-12]
files_allowed:
  - crates/storage-core/**
  - xtask/src/fixture.rs
  - docs/01-decisions/ADR-003-index-schema.md
  - docs/03-contracts/db-schema.md
  - docs/03-contracts/tauri-commands.md
  - docs/03-contracts/error-codes.md
  - docs/06-changes/CR-001-appdata-cleanup.md
  - docs/05-reports/S01-*
  - Cargo.toml (gốc, chỉ thêm crate và dependency allowlist)
  - <tệp đăng ký lệnh Tauri, điền từ B0-survey>
  - <tệp frontend Treemap, điền từ B0-survey>
  - <tệp cấu hình app để thêm cờ index_enabled, điền từ B0-survey>
files_forbidden:
  - crates/elevated-helper/**
  - mọi tệp khác của code hiện có
invariants: [3, 6, 7, 8]
---
```

## 1. Mục tiêu

Thay cách quét «làm xong bỏ» bằng **index SQLite cục bộ** mỗi ổ, kèm **dung lượng cộng dồn theo thư mục**, để:

- Mở app lần hai là thấy ngay Treemap, không quét lại.
- Treemap đọc dữ liệu đã gộp sẵn, chỉ lấy vài trăm nút mỗi cấp (không dựng cả cây trong RAM).
- Tạo nền cho S02 (MFT) và S03 (USN delta).

Bước này **vẫn quét bằng duyệt thư mục** (*traversal*). Quét lần đầu chưa nhanh hơn nhiều; lợi ích lớn ở **từ lần hai trở đi** và ở RAM/Treemap.

## 2. Phạm vi

### 2.1 Làm

- Module `db`: mở DB, PRAGMA, migration, chặn đường dẫn không cục bộ.
- Module `scan` + `writer`: duyệt song song, ghi theo lô qua kênh có giới hạn, hủy được, quét vào tệp mới rồi hoán đổi.
- Module `rollup`: cộng dồn toàn cây sau quét + hàm `apply_size_delta` (S03 sẽ dùng).
- Module `query`: Treemap, top tệp lớn, tóm tắt thư mục.
- Module `appdata`: xóa tệp tạm của chính app (mục 2.3).
- Lệnh Tauri + sự kiện tiến độ; frontend Treemap đọc từ index; cờ `index_enabled` để quay về đường cũ.
- Trình sinh dữ liệu mẫu (`fixture-gen`) trong xtask.

### 2.2 Không làm

- Không đọc MFT/USN (S02, S03). Không băm nội dung tệp (S05). Không xóa hay di chuyển tệp người dùng.
- Không thêm cột chưa dùng (`file_id`, `nlink`, hash). Thêm khi cần bằng migration ở bước đó.
- Không dùng `async` trong `storage-core`. Không thêm dependency ngoài allowlist ADR-002.
- Không gỡ code quét cũ (giữ để quay lại; gỡ ở bước sau).

### 2.3 CR-001: cho phép xóa tệp tạm của chính app

**Vấn đề:** `clippy.toml` (B0) chỉ cho `quarantine` gọi hàm xóa. Nhưng quét vào tệp mới thì khi hủy hoặc lỗi phải dọn tệp `.new` do **chính app** tạo. Đó không phải dữ liệu người dùng.

**Đề xuất:** thêm module `storage_core::appdata`, có `#![allow(clippy::disallowed_methods)]`, với hàng rào:

1. Đường dẫn sau khi chuẩn hóa phải nằm **bên trong thư mục dữ liệu index** của app.
2. Chỉ xóa tệp có đuôi `.new` hoặc `.tmp`, không xóa thư mục.
3. Vi phạm bất kỳ điều nào: trả lỗi, không xóa.

Bất biến 1 (không xóa cứng dữ liệu người dùng) **không đổi**. **Bùi đã duyệt CR-001 (11/11/2026).** Nếu không duyệt, phương án dự phòng: để tệp `.new` lại và đánh dấu rác, dọn khi khởi động bằng cách ghi đè (tốn dung lượng hơn).

## 3. Quyết định thiết kế (ghi vào ADR-003)

| Quyết định | Lý do |
| --- | --- |
| Tách `dir` (thư mục) và `entry` (tệp); bỏ `is_dir` | Gọn hơn tài liệu v2.0; Treemap truy vấn hai bảng riêng, có chỉ mục riêng |
| `path` chỉ lưu ở `dir`, không lưu ở `entry` | Tiết kiệm hàng trăm MB trên \~1 triệu tệp |
| Dùng `PRAGMA user_version` làm số phiên bản schema | Đơn giản, không cần bảng meta |
| Khóa ổ = chữ ổ chuẩn hóa (`C:`) ở S01; số serial thêm ở S02 | Không cần thêm crate Windows API ở bước này |
| Quét vào `vol_<id>.db.new`, xong mới đổi tên thay bản cũ | Hủy hoặc lỗi giữa chừng không làm hỏng index cũ, Treemap vẫn dùng được trong lúc quét lại |
| Không theo dấu vết (reparse point: symlink, junction) | Tránh vòng lặp, tránh đếm trùng |
| Một luồng ghi duy nhất, nhiều luồng đọc thư mục, nối bằng kênh có giới hạn | RAM không tăng theo số tệp; SQLite chỉ có một người ghi |
| `mmap_size = 0` | Mmap tính vào bộ nhớ của tiến trình, làm số RAM xấu đi; đánh đổi tốc độ đọc nhỏ |

**Giới hạn đã biết (ghi rõ để không ngạc nhiên):**

- Chưa có `file_id`, **hardlink bị đếm nhiều lần**. Thư mục `WinSxS` dùng rất nhiều hardlink nên tổng dung lượng có thể lớn hơn số Explorer báo. Sửa ở S02 khi có `file_id` và `nlink`.
- `size` là kích thước logic, không phải dung lượng chiếm trên đĩa (tệp nén, tệp thưa, cỡ cụm). Ghi trong báo cáo khi so với số của Windows.

## 4. Contract cơ sở dữ liệu

Lưu tại `docs/03-contracts/db-schema.md`. Phiên bản schema: `user_version = 1`.

### 4.1 PRAGMA (áp khi tạo và khi mở)

```
-- chỉ đặt TRƯỚC khi tạo DB lần đầu
PRAGMA page_size = 8192;
PRAGMA auto_vacuum = INCREMENTAL;
-- mỗi lần mở
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA foreign_keys = ON;
PRAGMA busy_timeout = 5000;
PRAGMA cache_size = -32768;   -- khoảng 32 MB, cấu hình được
PRAGMA mmap_size = 0;
```

Sau khi quét xong: `PRAGMA wal_checkpoint(TRUNCATE)` rồi đóng kết nối trước khi đổi tên.

### 4.2 `global.db`

```
CREATE TABLE volume (
  id         INTEGER PRIMARY KEY,
  key        TEXT NOT NULL UNIQUE,            -- 'C:'
  fs_kind    TEXT NOT NULL DEFAULT 'unknown', -- ntfs|refs|exfat|fat32|unknown
  backend    TEXT NOT NULL DEFAULT 'traversal',
  cursor     TEXT,
  db_file    TEXT NOT NULL,                   -- 'vol_1.db', tương đối so với thư mục dữ liệu
  last_sync  INTEGER NOT NULL DEFAULT 0,      -- giây Unix UTC
  scan_state TEXT NOT NULL DEFAULT 'none'     -- none|running|complete|failed
);
```

### 4.3 `vol_<id>.db`

```
CREATE TABLE dir (
  id           INTEGER PRIMARY KEY,
  parent_id    INTEGER NOT NULL,              -- 0 cho gốc
  name         TEXT NOT NULL,
  path         TEXT NOT NULL,                 -- đường dẫn đầy đủ, không tiền tố verbatim
  depth        INTEGER NOT NULL,
  modified_at  INTEGER NOT NULL,
  flags        INTEGER NOT NULL DEFAULT 0,
  own_size     INTEGER NOT NULL DEFAULT 0,    -- tổng size tệp trực tiếp (trừ tệp có flag 1 hoặc 2)
  own_files    INTEGER NOT NULL DEFAULT 0,
  total_size   INTEGER NOT NULL DEFAULT 0,    -- own_size + tổng total_size các thư mục con
  total_files  INTEGER NOT NULL DEFAULT 0,
  total_dirs   INTEGER NOT NULL DEFAULT 0     -- số thư mục con cháu chắt (không tính chính nó)
);
CREATE INDEX  idx_dir_parent ON dir(parent_id, total_size DESC);
CREATE UNIQUE INDEX uq_dir_path ON dir(path);

CREATE TABLE entry (
  id           INTEGER PRIMARY KEY,
  dir_id       INTEGER NOT NULL REFERENCES dir(id),
  name         TEXT NOT NULL,
  size         INTEGER NOT NULL,
  created_at   INTEGER NOT NULL,
  modified_at  INTEGER NOT NULL,
  ext          TEXT,                          -- chữ thường, không dấu chấm; NULL nếu không có
  kind         TEXT,                          -- image|video|audio|doc|archive|code|other
  flags        INTEGER NOT NULL DEFAULT 0,
  state        TEXT NOT NULL DEFAULT 'live'   -- live|archived|deleted|quarantined
);
CREATE UNIQUE INDEX uq_entry_name     ON entry(dir_id, name);
CREATE INDEX        idx_entry_dir_size ON entry(dir_id, size DESC);
CREATE INDEX        idx_entry_big      ON entry(size DESC) WHERE size > 1048576;
```

**Bit `flags`:** 1 = reparse point (symlink/junction, không theo dấu); 2 = tệp giữ chỗ đám mây (OneDrive chỉ-có-trên-cloud); 4 = hidden; 8 = system. Nhận biết bằng thuộc tính tệp từ `std::os::windows::fs::MetadataExt`, không đọc nội dung tệp. Tệp có bit 1 hoặc 2 được lưu nhưng **không tính** vào `own_size`, `own_files` và cộng dồn (bất biến 4: không động tới tệp chỉ-có-trên-cloud).

**Quy tắc cộng dồn:** `total_size(D) = own_size(D) + tổng total_size(các con trực tiếp của D)`. Tương tự cho `total_files`; `total_dirs(D) = số con trực tiếp + tổng total_dirs các con`. Thư mục có bit 1 không được duyệt và có mọi tổng bằng 0.

**Phân loại `kind` từ đuôi tệp:**

| kind | Đuôi tệp |
| --- | --- |
| image | jpg, jpeg, png, gif, webp, bmp, heic, tiff, svg |
| video | mp4, mkv, avi, mov, wmv, webm |
| audio | mp3, wav, flac, aac, m4a, ogg |
| doc | doc, docx, xls, xlsx, ppt, pptx, pdf, txt, md, rtf, odt |
| archive | zip, rar, 7z, tar, gz, iso, vhd, vhdx |
| code | rs, js, ts, py, java, cs, cpp, c, h, json, toml, html, css |
| other | mọi đuôi khác hoặc không có đuôi |

## 5. Contract API

### 5.1 Rust (`storage-core`, đồng bộ)

```
pub fn open_global(data_dir: &Path) -> Result<GlobalDb, IndexError>;
pub fn scan_volume(db: &GlobalDb, volume_key: &str, opts: ScanOptions,
                   cancel: &CancelToken, on_progress: &dyn Fn(Progress)) -> Result<ScanSummary, IndexError>;
pub fn treemap_children(db: &GlobalDb, volume_key: &str, dir_id: Option<i64>, max_nodes: usize)
                   -> Result<Vec<TreemapNode>, IndexError>;
pub fn top_files(db: &GlobalDb, volume_key: &str, min_size: i64, limit: usize) -> Result<Vec<FileHit>, IndexError>;
pub fn dir_summary(db: &GlobalDb, volume_key: &str, dir_id: i64) -> Result<DirSummary, IndexError>;
pub fn apply_size_delta(db: &GlobalDb, volume_key: &str, dir_id: i64, d_size: i64, d_files: i64) -> Result<(), IndexError>;
```

- `TreemapNode`: `id`, `name`, `size`, `files`, `is_dir`, `kind` (tệp), nút gộp `id = -1`, tên `(các mục nhỏ khác)`.
- `treemap_children`: lấy cả thư mục con và tệp trực tiếp, sắp theo size giảm dần, trả tối đa `max_nodes` (mặc định 300), phần còn lại gộp vào một nút; **tổng size các nút = `total_size` của thư mục, sai số 0**. `dir_id = None` nghĩa là gốc ổ.
- `ScanOptions`: số luồng (mặc định = nhân vật lý trừ 1, tối thiểu 1), kích thước lô ghi (mặc định 5000), dung lượng kênh (mặc định 64 lô). Nguồn dữ liệu quét là một trait ScanSource (phương thức run nhận sink, cờ hủy và hàm báo tiến độ, đẩy bản ghi thư mục và tệp vào IndexSink). S01 chỉ có TraversalSource; S02 sẽ thêm nguồn MFT mà không đổi phần ghi DB và cộng dồn.

### 5.2 Lệnh Tauri và sự kiện

Lưu tại `docs/03-contracts/tauri-commands.md`. `async` chỉ ở lớp này, gọi core bằng `spawn_blocking`.

| Lệnh | Tham số | Trả về |
| --- | --- | --- |
| `index_scan_start` | `volume` | `ok` hoặc lỗi `E-IDX-003` nếu đang quét |
| `index_scan_cancel` | `volume` | `ok` |
| `index_status` | `volume` | `{scan_state, last_sync, files, dirs, bytes}` |
| `index_treemap` | `volume`, `dir_id?`, `max_nodes?` | danh sách nút |
| `index_top_files` | `volume`, `min_size?`, `limit?` | danh sách tệp |

**Sự kiện** `index://progress`: `{volume, files, dirs, bytes, elapsed_ms}`, **tối đa 10 lần/giây** (để giao diện không bị dồn). Sự kiện `index://done` và `index://error` mang tổng kết hoặc mã lỗi.

**Frontend:** Treemap gọi `index_treemap` theo từng cấp khi bấm vào ô, không giữ cây đầy đủ trong bộ nhớ. Nếu `index_enabled = false`, dùng đường cũ như trước.

### 5.3 Mã lỗi (`docs/03-contracts/error-codes.md`)

| Mã | Ý nghĩa |
| --- | --- |
| E-IDX-001 | Đường dẫn DB không cục bộ hoặc nằm ngoài thư mục dữ liệu |
| E-IDX-002 | Phiên bản schema không khớp |
| E-IDX-003 | Đang có phiên quét chạy trên ổ này |
| E-IDX-004 | Không tìm thấy ổ |
| E-IDX-005 | Quét bị hủy |
| E-IDX-006 | Lỗi ghi DB |
| E-IDX-007 | Chưa có index hoàn chỉnh cho ổ này |
| E-APP-001 | `appdata` từ chối xóa tệp (ngoài thư mục hoặc sai đuôi) |

## 6. Hành vi

**Vị trí DB:** thư mục dữ liệu cục bộ của app (dưới `%LOCALAPPDATA%`). `open_*` từ chối đường dẫn UNC (bắt đầu bằng hai dấu gạch chéo ngược, kể cả dạng verbatim UNC) và mọi đường dẫn nằm ngoài thư mục dữ liệu bằng `E-IDX-001` (bất biến 3). Ổ mạng ánh xạ thành chữ ổ sẽ được phát hiện ở S02 (cần API Windows); ở S01 DB luôn nằm trong thư mục dữ liệu nên không đặt được trên ổ mạng.

**Quét:**

1. Đặt `scan_state = running`; tạo `vol_<id>.db.new` mới (nếu còn tệp `.new` cũ thì dọn qua `appdata`).
2. Duyệt song song bằng `std::fs::read_dir` và `rayon`. **Không đi sâu vào reparse point.** Gặp tệp/thư mục lỗi: đếm lỗi, tiếp tục. Kiểm tra cờ hủy sau mỗi thư mục.
3. Các luồng duyệt gửi lô dòng qua kênh có giới hạn; **một luồng ghi** gom 5000 dòng/giao dịch, dùng lại câu lệnh đã chuẩn bị.
4. Xong duyệt: chạy cộng dồn (mục 4.3), `wal_checkpoint(TRUNCATE)`, đóng kết nối.
5. **Hoán đổi:** đóng kết nối đọc của bản cũ, đổi tên `.new` thành `vol_<id>.db` (đè bản cũ), mở lại kết nối đọc, đặt `scan_state = complete` và `last_sync`.
6. Hủy hoặc lỗi: dọn `.new`, đặt `scan_state = failed` (hoặc giữ `complete` nếu bản cũ còn nguyên), **bản cũ không đổi**.

**Cộng dồn sau quét:** tính từ thư mục sâu nhất lên gốc theo `depth` giảm dần, mỗi mức một câu `UPDATE` dùng chỉ mục `idx_dir_parent`. Bộ nhớ cho phép tăng theo số **thư mục**, **không** được tăng theo số **tệp**.

**`apply_size_delta`:** cộng `d_size`, `d_files` vào `own_*` của thư mục rồi đi lên theo `parent_id` cập nhật `total_*` của mọi tổ tiên, trong **một giao dịch**.

## 7. Biên và xử lý lỗi

- Tệp khóa, không đủ quyền đọc, thư mục hệ thống từ chối truy cập: đếm lỗi, không dừng, không treo (bất biến 6).
- Vòng lặp junction/symlink: không theo dấu nên không có vòng.
- Đường dẫn trên 260 ký tự: thư viện chuẩn Rust tự xử lý trên Windows; **vẫn phải có test**. Chuỗi `path` lưu không có tiền tố verbatim.
- Tên tệp không phải UTF-8 hợp lệ: lưu bản chuyển lossy, đếm vào lỗi ghi nhận, không dừng.
- Hết dung lượng đĩa khi ghi: `E-IDX-006`, dọn `.new`, bản cũ còn nguyên.
- Đóng app giữa lúc quét: lần mở sau dọn `.new` mồ côi.
- Ổ không phải NTFS: vẫn quét bình thường bằng traversal; `fs_kind` ghi `unknown` nếu chưa nhận biết được.
- Bản index có `user_version` khác 1: `E-IDX-002`, không tự sửa.

## 8. An toàn

- **Chỉ đọc** trên ổ đĩa của người dùng. Không xóa, không đổi tên, không sửa bất kỳ tệp nào ngoài thư mục dữ liệu index.
- Không đọc nội dung tệp, kể cả tệp đám mây (không kích hoạt tải về).
- DB chứa tên tệp/thư mục của người dùng: **chỉ nằm cục bộ**, không gửi đi đâu, không ghi đường dẫn đầy đủ ở mức log `info`.
- Test phá hủy (hủy quét, lỗi giữa chừng) chỉ chạy trong thư mục sandbox tạm.

## 9. Hiệu năng (mục tiêu đề xuất, **cần đo**, chốt sau S00)

| Chỉ số | Mục tiêu đề xuất |
| --- | --- |
| Ghi 1 triệu entry vào DB (cô lập, không duyệt đĩa) trên SSD | Dưới 60 giây |
| Truy vấn `treemap_children` trên DB 1 triệu entry | p95 dưới 100 ms |
| Mở app lần hai đến Treemap hiện (đo bằng bộ S00) | Dưới 1 giây |
| RAM đỉnh khi quét | Không vượt baseline kịch bản A; không tăng tuyến tính theo số tệp |
| Kích thước DB cho khoảng 1 triệu tệp | Ghi nhận (v2.0 ước dưới 120 MB; **cần đo**) |

## 10. Tiêu chí nghiệm thu

| Mã | Tiêu chí | Cách kiểm |
| --- | --- | --- |
| S01-AC-01 | Schema đúng DDL mục 4; `user_version = 1`; PRAGMA được áp (đọc lại bằng `PRAGMA`) | Unit test |
| S01-AC-02 | Từ chối đường dẫn UNC và đường dẫn ngoài thư mục dữ liệu bằng `E-IDX-001` | Unit test |
| S01-AC-03 | Quét thư mục mẫu (≈200.000 tệp, hạt giống cố định): số tệp, thư mục, tổng byte **khớp manifest** do trình sinh ghi ra (nguồn đối chiếu độc lập với code quét) | Test tích hợp |
| S01-AC-04 | Cộng dồn: mọi thư mục thỏa `total = own + tổng total con` (0 vi phạm); `total_size` gốc = tổng size mọi tệp không có flag 1 hoặc 2 | Truy vấn đối chiếu toàn cây |
| S01-AC-05 | Junction/symlink không bị theo dấu, có flag 1; fixture có junction tạo vòng mà quét vẫn xong. Test symlink tạo bằng quyền thường có thể không chạy được: ghi `ignored` kèm lý do | Test tích hợp trên Windows |
| S01-AC-06 | Tệp khóa hoặc không quyền đọc: đếm vào lỗi, quét vẫn hoàn tất; có test đường dẫn trên 260 ký tự và tên có dấu tiếng Việt | Test tích hợp |
| S01-AC-07 | Hủy quét phản hồi trong ≤ 2 giây; không còn tệp `.new`; bản index cũ nguyên vẹn (so băm trước/sau) | Test tích hợp |
| S01-AC-08 | Lỗi giữa chừng (mô phỏng hết chỗ ghi) không làm hỏng bản cũ; hoán đổi khi thành công là nguyên tử | Test tích hợp |
| S01-AC-09 | `apply_size_delta`: sau chuỗi thay đổi ngẫu nhiên (hạt giống cố định), kết quả bằng tính lại từ đầu | Test thuộc tính |
| S01-AC-10 | `treemap_children` trả ≤ `max_nodes`; tổng size các nút bằng `total_size` thư mục, sai số 0 | Unit test trên DB sinh sẵn |
| S01-AC-11 | `appdata` từ chối xóa tệp ngoài thư mục dữ liệu hoặc sai đuôi bằng `E-APP-001`; mọi chỗ khác gọi hàm xóa vẫn bị `cargo xtask check` chặn | Unit test + thử phá |
| S01-AC-12 | Trên máy thật, đo bằng bộ S00 và so với baseline bằng `bench-compare`: mở app lần hai, RAM đỉnh, thời gian quét; ghi số thật, đánh dấu đạt/không đạt theo mục 9 đã chốt | Báo cáo + JSON |

Ngoài ra: `cargo xtask check` xanh; không dependency ngoài allowlist; app cũ build và chạy; chuyển `index_enabled = false` quay lại đường cũ được.

## 11. Kế hoạch test

- **Trình sinh dữ liệu** `cargo xtask fixture-gen --files N --seed S --out <thư mục>`: tạo cây thư mục và tệp thật trong thư mục tạm, kích thước theo hạt giống, kèm `fixture-manifest.json` ghi số tệp, thư mục, tổng byte. Dùng bộ sinh số giả ngẫu nhiên tự viết đơn giản, **không thêm crate**. Có mục cố ý: junction tạo vòng, tên có dấu, đường dẫn dài, tệp rỗng.
- **DB tổng hợp 1 triệu entry** sinh thẳng vào DB (không qua đĩa) để đo ghi và truy vấn.
- **Test thuộc tính** cho cộng dồn và `apply_size_delta`, hạt giống cố định.
- **Test nhận biết mốc thời gian:** tên test chứa `s01_ac_NN`.
- Test phá hủy chỉ trong sandbox. Test cần quyền đặc biệt (symlink) được đánh dấu `ignored` kèm lý do.

## 12. Chuyển đổi và tương thích ngược

- Index mới là dữ liệu tái tạo được; người dùng hiện có không cần chuyển đổi gì, chỉ quét lần đầu để tạo index.
- Cache/DB quét cũ của app (nếu có, theo `B0-survey`): không đụng, không đọc.
- Migration tương lai: mỗi lần đổi schema tăng `user_version` và có bước nâng cấp rõ ràng; không tự động nâng cấp khi không có bước đó.

## 13. Câu hỏi mở (không câu nào chặn)

1. Nếu `B0-survey` cho thấy app đã dùng `jwalk` hoặc `walkdir`, Antigravity đề xuất tái sử dụng ở G3 thay vì tự viết duyệt bằng `read_dir`. Mặc định trong spec: không thêm dependency.
2. Thuộc tính tệp giữ chỗ đám mây: Antigravity xác minh các bit thuộc tính Windows thực tế trên máy có OneDrive, ghi vào báo cáo. Nếu không kiểm được, dùng các bit `OFFLINE`, `RECALL_ON_OPEN`, `RECALL_ON_DATA_ACCESS`.
3. `std::fs::rename` thay tệp đang tồn tại trên Windows: xác minh trong test AC-08.

## 14. Nhiệm vụ con

- **S01-T01** Contract: `db-schema.md`, `tauri-commands.md`, `error-codes.md`, ADR-003, CR-001.
- **S01-T02** `xtask fixture-gen` và DB tổng hợp 1 triệu entry.
- **S01-T03** Module `db`, `appdata` và test AC-01, 02, 11.
- **S01-T04** Module `scan` + `writer`: duyệt, kênh giới hạn, hủy, quét vào `.new`, hoán đổi; test AC-03, 05, 06, 07, 08.
- **S01-T05** Module `rollup` (+ `apply_size_delta`); test AC-04, 09.
- **S01-T06** Module `query`; test AC-10.
- **S01-T07** Lệnh Tauri, sự kiện, frontend Treemap, cờ `index_enabled`.
- **S01-T08** Báo cáo hiệu năng tách biệt (ghi 1 triệu, truy vấn) và chạy `bench-compare` trên máy Bùi (Bùi chạy, như S00 mục 14).
- **S01-T09** Báo cáo `S01-report.md` + JSON, session log, cập nhật STATE.

## 15. Việc cần Bùi quyết định

Việc đã chốt: **duyệt CR-001** (mục 2.3), cho phép app xóa tệp tạm **của chính nó** trong thư mục dữ liệu. Không đụng dữ liệu người dùng. Mọi quyết định kỹ thuật khác ở mục 3 là giả định đã chọn.

## 16. Prompt giao Antigravity (dùng sau khi spec đóng băng)

```
VAI TRÒ: Người thực thi dự án MyOffice OmniCleaner, bước S01. Làm đúng spec
S01-v1 đã đóng băng, không tự sửa, không làm ngoài phạm vi.

NẠP NGỮ CẢNH (theo thứ tự): AGENTS.md, docs/00-charter.md, docs/STATE.md,
docs/07-conventions.md, docs/glossary.md, docs/05-reports/B0-survey.md,
docs/05-reports/S00-baseline-*.md, spec S01, ADR-002, ADR-003.

QUY TRÌNH:
1. Chạy cargo xtask check, báo kết quả. Viết 10 dòng hiểu biết, DỪNG chờ xác nhận.
2. Lập plan (điền files_allowed từ B0-survey, nêu dependency cần thêm nếu có).
   DỪNG chờ duyệt.
3. Làm T01 đến T07 theo thứ tự, viết test cho từng S01-AC trước hoặc cùng lúc.
   Commit dạng S01/Tnn: mô tả. Chỉ dùng appdata để xóa tệp tạm của app.
4. Dừng ở T08 chờ tôi đo trên PC, rồi làm T09.
5. Mơ hồ, mâu thuẫn, hoặc không khả thi: DỪNG, ghi Spec Question kèm bằng chứng.

CẤM: xóa/đổi tên/sửa tệp người dùng; đọc nội dung tệp; đặt DB ngoài thư mục dữ liệu;
dùng async trong storage-core; thêm dependency ngoài allowlist không qua G3;
gỡ code quét cũ; báo xong khi còn tiêu chí chưa đạt.
```
