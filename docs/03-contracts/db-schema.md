# Contract cơ sở dữ liệu Index SQLite (`db-schema`)

- **Trạng thái:** Hiệu lực (S03-T01 · 2026-11-12 — nâng từ v2 lên v3)
- **Phiên bản schema:** `PRAGMA user_version = 3` (hỗ trợ migration từ `user_version = 1`, `2` lên `3`)
- **Vị trí lưu trữ:** Bắt buộc nằm trong thư mục dữ liệu cục bộ của ứng dụng (dưới `%LOCALAPPDATA%`); mọi đường dẫn UNC (`\\...`, `\\?\UNC\...`) hoặc nằm ngoài `data_dir` đều bị từ chối với mã `E-IDX-001`.

---

## 1. Cấu hình PRAGMA

### 1.1 Áp dụng TRƯỚC khi tạo cấu trúc bảng ở DB mới
```sql
PRAGMA page_size = 8192;
PRAGMA auto_vacuum = INCREMENTAL;
```

### 1.2 Áp dụng mỗi lần mở kết nối (cả `global.db` và `vol_<id>.db`)
```sql
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA foreign_keys = ON;
PRAGMA busy_timeout = 5000;
PRAGMA cache_size = -32768;
PRAGMA mmap_size = 0;
```

### 1.3 Trước khi hoán đổi `vol_<id>.db.new` → `vol_<id>.db`
```sql
PRAGMA wal_checkpoint(TRUNCATE);
```
Sau đó đóng toàn bộ kết nối đọc/ghi tới cả `.new` và bản cũ trước khi thực hiện đổi tên nguyên tử.

---

## 2. Schema `global.db`

```sql
CREATE TABLE volume (
  id         INTEGER PRIMARY KEY,
  key        TEXT NOT NULL UNIQUE,            -- 'C:'
  fs_kind    TEXT NOT NULL DEFAULT 'unknown', -- ntfs|refs|exfat|fat32|unknown
  backend    TEXT NOT NULL DEFAULT 'traversal',
  cursor     TEXT,                            -- hiển thị UI, không phải nguồn sự thật
  db_file    TEXT NOT NULL,                   -- 'vol_1.db', tương đối so với thư mục dữ liệu
  last_sync  INTEGER NOT NULL DEFAULT 0,      -- giây Unix UTC
  scan_state TEXT NOT NULL DEFAULT 'none',    -- none|running|complete|failed
  serial     TEXT                             -- số serial ổ (v2)
);
```

- Khi khởi tạo `global.db` lần đầu, đặt `PRAGMA user_version = 3`. Nếu mở DB `user_version = 1` hoặc `2`, tự động chạy migration v1/v2 → v3 và cập nhật `user_version = 3`. Nếu `user_version` khác `1`, `2`, `3`, trả `E-IDX-002`.

---

## 3. Schema `vol_<id>.db`

```sql
CREATE TABLE dir (
  id           INTEGER PRIMARY KEY,
  parent_id    INTEGER NOT NULL,              -- 0 cho gốc
  name         TEXT NOT NULL,
  path         TEXT NOT NULL,                 -- đường dẫn đầy đủ, không tiền tố verbatim
  depth        INTEGER NOT NULL,
  modified_at  INTEGER NOT NULL,
  flags        INTEGER NOT NULL DEFAULT 0,
  own_size     INTEGER NOT NULL DEFAULT 0,    -- tổng size tệp trực tiếp (trừ tệp có flag 1, 2, 16)
  own_files    INTEGER NOT NULL DEFAULT 0,
  total_size   INTEGER NOT NULL DEFAULT 0,    -- own_size + tổng total_size các thư mục con
  total_files  INTEGER NOT NULL DEFAULT 0,
  total_dirs   INTEGER NOT NULL DEFAULT 0,    -- số thư mục con cháu chắt (không tính chính nó)
  file_id      INTEGER                        -- tham chiếu 64 bit MFT (v2)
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
  state        TEXT NOT NULL DEFAULT 'live',  -- live|archived|deleted|quarantined
  file_id      INTEGER,                       -- tham chiếu 64 bit MFT (v2)
  nlink        INTEGER NOT NULL DEFAULT 1     -- số hardlink (v2)
);
CREATE UNIQUE INDEX uq_entry_name      ON entry(dir_id, name);
CREATE INDEX        idx_entry_dir_size ON entry(dir_id, size DESC);
CREATE INDEX        idx_entry_big      ON entry(size DESC) WHERE size > 1048576;
CREATE INDEX        idx_entry_fileid   ON entry(file_id) WHERE file_id IS NOT NULL;

-- Bảng metadata lưu trữ con trỏ USN và trạng thái đồng bộ (v3)
CREATE TABLE meta (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
```

### 3.1 Các khóa trong bảng `meta` (v3)
- `usn_journal_id`: ID của USN Journal hiện tại (chuỗi u64).
- `usn_next`: Con trỏ USN tiếp theo cần đọc cho delta (chuỗi i64).
- `last_delta_at`: Thời điểm áp delta gần nhất tính bằng giây Unix UTC (chuỗi i64).
- `dirty_hardlinks`: Cờ đánh dấu có thay đổi hardlink cần quét lại (`'0'` hoặc `'1'`).
- `index_source`: Nguồn dựng index (`'mft'` hoặc `'traversal'`).

- Đặt `PRAGMA user_version = 3` cho mỗi `vol_<id>.db` mới. Khi mở DB v1 hoặc v2, tự động chạy migration lên v3 (tạo bảng `meta`, chèn `dirty_hardlinks = '0'`, `index_source = 'mft'` nếu có `file_id` hoặc `'traversal'`).

---

## 4. Quy tắc `flags`, cộng dồn & phân loại `kind`

### 4.1 Bit `flags` (từ Windows File Attributes, không đọc nội dung tệp)
- `1`: **Reparse point** (`FILE_ATTRIBUTE_REPARSE_POINT`, ví dụ symlink / junction). Thư mục có bit `1` **không được duyệt sâu** và mọi tổng `own_*`, `total_*` bằng `0`. Tệp có bit `1` vẫn lưu bản ghi nhưng **không tính** vào `own_size`, `own_files` hay `total_*`.
- `2`: **Tệp giữ chỗ đám mây** (OneDrive chỉ-có-trên-cloud: nhận biết qua các cờ `FILE_ATTRIBUTE_OFFLINE` / `FILE_ATTRIBUTE_RECALL_ON_OPEN` / `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS` trên `MetadataExt::file_attributes()`). Được lưu với bit `2`, nhưng **không tính** vào `own_size`, `own_files`, `total_*` và **không mở đọc nội dung**.
- `4`: `FILE_ATTRIBUTE_HIDDEN`.
- `8`: `FILE_ATTRIBUTE_SYSTEM`.
- `16`: **Hardlink phụ** (v2 — tên phụ của tệp có nhiều hardlink; bị loại khỏi cộng dồn để không đếm trùng dung lượng vật lý).

### 4.2 Công thức cộng dồn (Rollup)
- Với mọi thư mục `D`:
  - `own_size(D)` = tổng `entry.size` của các tệp trực tiếp có `dir_id = D.id`, `state = 'live'`, `(entry.flags & 19) == 0` (loại trừ reparse `1`, cloud `2`, hardlink phụ `16`).
  - `own_files(D)` = số tệp trực tiếp thỏa điều kiện trên.
  - `total_size(D) = own_size(D) + SUM(total_size(child))` (các con có `parent_id = D.id`).
  - `total_files(D) = own_files(D) + SUM(total_files(child))`.
  - `total_dirs(D) = COUNT(child) + SUM(total_dirs(child))`.
- Tính cộng dồn theo `depth` giảm dần trong một transaction dùng chỉ mục `idx_dir_parent`.

### 4.3 Phân loại `kind` từ đuôi tệp `ext` (chữ thường, không dấu chấm)
| `kind` | Đuôi tệp |
|---|---|
| `image` | `jpg`, `jpeg`, `png`, `gif`, `webp`, `bmp`, `heic`, `tiff`, `svg` |
| `video` | `mp4`, `mkv`, `avi`, `mov`, `wmv`, `webm` |
| `audio` | `mp3`, `wav`, `flac`, `aac`, `m4a`, `ogg` |
| `doc` | `doc`, `docx`, `xls`, `xlsx`, `ppt`, `pptx`, `pdf`, `txt`, `md`, `rtf`, `odt` |
| `archive` | `zip`, `rar`, `7z`, `tar`, `gz`, `iso`, `vhd`, `vhdx` |
| `code` | `rs`, `js`, `ts`, `py`, `java`, `cs`, `cpp`, `c`, `h`, `json`, `toml`, `html`, `css` |
| `other` | Mọi đuôi khác hoặc `ext IS NULL` |

---

## 5. Schema `vol_<id>.hash.db` (S05: Dedupe Cache & Results)

- **Trạng thái:** Bổ sung ở S05-T01 (`PRAGMA user_version = 1`)
- **Vị trí lưu trữ:** Nằm trong thư mục dữ liệu cục bộ của ứng dụng (dưới `%LOCALAPPDATA%`).
- **Nguyên tắc:** Tách biệt hoàn toàn với `vol_<id>.db`. Sống sót qua các lần hoán đổi hoặc quét lại chỉ mục index.

```sql
CREATE TABLE hash_cache (
  path_key  BLOB PRIMARY KEY,   -- blake3(đường dẫn chuẩn hóa chữ thường) lấy 16 byte đầu
  size      INTEGER NOT NULL,
  mtime     INTEGER NOT NULL,   -- giây UTC lúc băm
  partial   INTEGER,            -- xxh3_64 ba mẫu 16 KiB
  full      BLOB,               -- BLAKE3 32 byte, NULL nếu chưa băm toàn tệp
  hash_ver  INTEGER NOT NULL,   -- 1
  seen_at   INTEGER NOT NULL    -- giây UTC lúc nhìn thấy gần nhất
) WITHOUT ROWID;

CREATE TABLE dup_run (
  run_id        INTEGER PRIMARY KEY AUTOINCREMENT,
  started_at    INTEGER NOT NULL,
  finished_at   INTEGER,
  state         TEXT NOT NULL,  -- running|waiting_confirm|complete|cancelled|failed
  params        TEXT NOT NULL,  -- JSON: min_size, exclude, keep_folders, include_appdata
  bytes_hashed  INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE dup_group (
  run_id       INTEGER NOT NULL,
  group_id     INTEGER NOT NULL,
  size         INTEGER NOT NULL,
  full         BLOB NOT NULL,
  members      INTEGER NOT NULL,
  reclaimable  INTEGER NOT NULL,  -- size × (members − 1), chưa trừ hardlink
  PRIMARY KEY (run_id, group_id)
) WITHOUT ROWID;

CREATE INDEX idx_group_reclaim ON dup_group(run_id, reclaimable DESC);

CREATE TABLE dup_member (
  run_id       INTEGER NOT NULL,
  group_id     INTEGER NOT NULL,
  seq          INTEGER NOT NULL,
  path         TEXT NOT NULL,
  size         INTEGER NOT NULL,
  created_at   INTEGER NOT NULL,
  modified_at  INTEGER NOT NULL,
  flags        INTEGER NOT NULL,
  keep         INTEGER NOT NULL DEFAULT 0,  -- 1 là bản giữ lại (theo quy tắc hoặc người dùng chọn)
  PRIMARY KEY (run_id, group_id, seq)
) WITHOUT ROWID;
```

