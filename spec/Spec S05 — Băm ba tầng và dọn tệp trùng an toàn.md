# Spec S05 — Băm ba tầng và dọn tệp trùng an toàn

Phiên bản 1 · Trạng thái: **Draft** · 12/11/2026 · Chế độ quy trình: **ĐẦY ĐỦ** (G1 đến G5, vì dẫn tới xóa dữ liệu người dùng)

**Điều kiện đóng băng (G2):** B0, S00, S01, S04 đã qua G5 (S02 có thì tốt, không bắt buộc); `B0-survey.md` cho biết màn «Tệp trùng lặp (Blake3)» hiện có. **Không có việc cần Bùi quyết định:** các lựa chọn mặc định ở mục 5 là giả định đã chọn, không đồng ý mục nào thì gạch bỏ.

```
---
id: S05
version: 1
status: draft
depends_on: [B0, S00, S01, S04]
mode: full
acceptance: [S05-AC-01, S05-AC-02, S05-AC-03, S05-AC-04, S05-AC-05, S05-AC-06, S05-AC-07, S05-AC-08, S05-AC-09, S05-AC-10, S05-AC-11, S05-AC-12, S05-AC-13, S05-AC-14, S05-AC-15]
files_allowed:
  - crates/storage-core/**
  - xtask/src/**
  - tools/fixtures/**
  - clippy.toml
  - Cargo.toml (gốc: chỉ thêm dependency đã duyệt ở G3)
  - docs/01-decisions/ADR-007-dedupe.md
  - docs/03-contracts/db-schema.md
  - docs/03-contracts/tauri-commands.md
  - docs/03-contracts/error-codes.md
  - docs/05-reports/S05-*
  - <tệp Tauri đăng ký lệnh, điền từ B0-survey>
  - <tệp màn Tệp trùng lặp hiện có, điền từ B0-survey>
files_forbidden:
  - crates/elevated-helper/**
  - mọi tệp khác của code hiện có
invariants: [1, 2, 3, 4, 6, 7, 8]
---
```

## 2. Mục tiêu

Tìm tệp trùng nhanh và **đúng tuyệt đối**, rồi dọn qua lớp hành động của S04 (chạy thử, hoàn tác, hàng rào). Ba nguyên tắc: (1) **không bao giờ xóa hết các bản** của một nhóm; (2) quyết định «trùng» chỉ dựa vào **BLAKE3 toàn tệp**, hash nhanh chỉ để lọc; (3) hash đã tính được lưu lại, lần sau không đọc lại tệp không đổi.

## 3. Phạm vi

**Làm:** chọn ứng viên từ index; hash ba tầng; bộ nhớ đệm hash sống qua các lần quét lại index; kết quả phân trang lưu trong SQLite; quy tắc chọn bản giữ lại; lập kế hoạch dọn qua `action::plan` với điều kiện tiên quyết; lệnh Tauri và sự kiện; nối vào màn «Tệp trùng lặp» hiện có.

**Không làm (ghi vào backlog):**

- **Hardlink và reflink thay cho xóa.** Lý do: trên NTFS sửa một bản làm đổi cả hai, không dùng được chéo ổ, dễ làm hỏng công cụ sao lưu; reflink cần ReFS hoặc Dev Drive. Giá trị thấp so với rủi ro nên không làm ở S05.
- Trùng nhiều ổ cùng lúc (S08), ảnh gần giống (pHash), trùng trên cloud, xóa trực tiếp ngoài S04.

## 4. Phụ thuộc

S01 (index, schema, `fixture-gen`), S04 (`plan`, `execute`, hàng rào, kho cách ly). Tùy chọn S02: có `file_id` thì nhận diện hardlink không cần hỏi hệ thống. Dependency mới: `xxhash-rust` (tính năng xxh3); `blake3` đã có trong allowlist; thêm tính năng của crate `windows` (thông tin tệp theo handle, phát hiện ổ HDD). Chốt phiên bản ở G3.

## 5. Thiết kế và quyết định (ghi vào ADR-007)

```
index (S01) ─► Tầng 0: nhóm theo size (SQL) ─► Tầng 1: xxh3 ba mẫu ─► Tầng 2: BLAKE3 toàn tệp
                                                                        │
  hash_cache (sống qua các lần quét lại) ◄───────────────────────────────┤
  dup_group / dup_member (kết quả, phân trang) ◄─────────────────────────┘
  chọn bản giữ → action::plan(kind = dedupe, preconditions) → ... S04
```

| Quyết định | Lý do |
| --- | --- |
| Tầng 0 bằng SQL `GROUP BY size HAVING count > 1` | Loại phần lớn tệp gần như miễn phí |
| Tầng 1: xxh3\_64 trên 3 mẫu (đầu, giữa, cuối) mỗi mẫu **16 KiB**; tệp nhỏ hơn 48 KiB thì băm cả tệp | Mẫu đầu thôi sẽ gộp nhầm video cùng codec vì header giống nhau; 3 mẫu 16 KiB giảm lượng đọc ngẫu nhiên (192 KiB mỗi tệp sẽ quá nặng với hàng trăm nghìn ứng viên) |
| Tầng 2: BLAKE3 32 byte toàn tệp, **chỉ cho tệp còn trùng sau Tầng 1**; đọc đệm 1 MiB, không mmap | mmap tính vào bộ nhớ tiến trình, làm số RAM xấu đi và vướng tệp khóa |
| Quyết định «trùng» **chỉ** dựa vào Tầng 2 | xxh3 không kháng va chạm; dùng nó để xóa thì có thể xóa nhầm |
| `hash_cache` nằm trong tệp riêng `vol_<id>.hash.db`, khóa theo **đường dẫn chuẩn hóa** | DB index bị thay mới mỗi lần quét lại; hash không được mất theo. Khóa theo đường dẫn vì index quét thường không có `file_id` |
| Hash hợp lệ khi `(size, mtime, hash_ver)` khớp | Tệp đổi là băm lại; đổi thuật toán chỉ cần tăng `hash_ver` |
| Số luồng đọc: ổ HDD 1, ổ SSD tối đa `min(nhân vật lý − 1, 4)`, không rõ 2; luồng đọc đặt chế độ nền (ưu tiên I/O thấp) | Nhiều luồng trên HDD làm đầu đọc nhảy liên tục, chậm hơn; app vẫn mượt khi đang băm |
| Sau Tầng 1 hiện ước tính (số nhóm, GB phải đọc, thời gian); **tự chạy tiếp nếu ≤ 2 GiB**, lớn hơn thì hỏi người dùng | Người dùng không bị bất ngờ vì phải đọc hàng trăm GB |
| Kết quả lưu SQLite theo `run_id`, giao diện đọc theo trang | RAM không tăng theo số nhóm |
| Ứng viên chép vào `dup_member` **khi bắt đầu**, các bước sau chỉ dùng bảng này | Quét lại hoặc hoán đổi index giữa chừng không làm hỏng lượt chạy |
| Chỉ xóa qua `action::plan` của S04, kèm **điều kiện tiên quyết** về bản giữ lại | Chặn trường hợp bản giữ lại bị xóa hoặc sửa giữa lúc lập kế hoạch và thực hiện |

**Ứng viên bị loại:** kích thước 0; nhỏ hơn ngưỡng (mặc định **1 MiB**, tùy chọn xuống 4 KiB); cờ 1 (reparse), 2 (đám mây), 16 (hardlink phụ); tệp trong `.git`, `node_modules`, `__pycache__`, `.venv`; thư mục `AppData` của hồ sơ người dùng (mặc định tắt, người dùng có thể bật); Kho cách ly. Tệp nằm trong vị trí **bị hàng rào S04 chặn** (ví dụ Windows, Program Files) vẫn được đưa vào nhóm nhưng **chỉ làm bản giữ lại**, không bao giờ làm bản bị xóa.

**Hardlink không phải trùng:** các tên cùng một tệp vật lý (cùng số serial ổ và chỉ số tệp, lấy từ `file_id` của index S02 hoặc hỏi hệ thống qua handle) được gộp thành một thành viên. Nhóm còn dưới 2 tệp phân biệt thì bị loại.

**Quy tắc chọn bản giữ lại (xác định, cùng đầu vào cho cùng kết quả):**

1. Tệp bị hàng rào chặn hoặc có cờ 1 hoặc 2: luôn giữ.
2. Nếu người dùng đặt «thư mục ưu tiên giữ»: giữ các bản nằm trong đó.
3. Còn lại: giữ bản có `created_at` sớm nhất; hòa thì đường dẫn ngắn nhất; hòa nữa thì so chuỗi đường dẫn (chữ thường) tăng dần.
4. Mọi bản còn lại được **đề xuất** xóa. Người dùng đổi được từng nhóm; luôn còn ít nhất một bản giữ.

**Hash khi tệp đang thay đổi:** nếu `size` hoặc `mtime` đổi giữa trước và sau khi băm thì bỏ kết quả.

## 6. Contract

### 6.1 `vol_<id>.hash.db` (`user_version = 1`, PRAGMA như S01, từ chối đường dẫn không cục bộ)

```
CREATE TABLE hash_cache (
  path_key  BLOB PRIMARY KEY,   -- blake3(đường dẫn chuẩn hóa chữ thường) lấy 16 byte đầu
  size      INTEGER NOT NULL,
  mtime     INTEGER NOT NULL,   -- giây UTC lúc băm
  partial   INTEGER,            -- xxh3_64 ba mẫu
  full      BLOB,               -- BLAKE3 32 byte, NULL nếu chưa băm toàn tệp
  hash_ver  INTEGER NOT NULL,
  seen_at   INTEGER NOT NULL
) WITHOUT ROWID;

CREATE TABLE dup_run (
  run_id INTEGER PRIMARY KEY, started_at INTEGER NOT NULL, finished_at INTEGER,
  state TEXT NOT NULL,          -- running|waiting_confirm|complete|cancelled|failed
  params TEXT NOT NULL,         -- JSON: min_size, exclude, keep_folders, include_appdata
  bytes_hashed INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE dup_group (
  run_id INTEGER NOT NULL, group_id INTEGER NOT NULL,
  size INTEGER NOT NULL, full BLOB NOT NULL,
  members INTEGER NOT NULL, reclaimable INTEGER NOT NULL,  -- size × (members − 1), chưa trừ hardlink
  PRIMARY KEY (run_id, group_id)
) WITHOUT ROWID;
CREATE INDEX idx_group_reclaim ON dup_group(run_id, reclaimable DESC);
CREATE TABLE dup_member (
  run_id INTEGER NOT NULL, group_id INTEGER NOT NULL, seq INTEGER NOT NULL,
  path TEXT NOT NULL, size INTEGER NOT NULL,
  created_at INTEGER NOT NULL, modified_at INTEGER NOT NULL, flags INTEGER NOT NULL,
  keep INTEGER NOT NULL DEFAULT 0,   -- 1 là bản giữ lại (theo quy tắc hoặc người dùng chọn)
  PRIMARY KEY (run_id, group_id, seq)
) WITHOUT ROWID;
```

`hash_ver = 1` nghĩa là: xxh3\_64 ba mẫu 16 KiB và BLAKE3. Đổi bất kỳ thông số nào thì tăng số này. Dọn dòng `hash_cache` của tệp không còn tồn tại theo `seen_at`, chạy khi rảnh, **chỉ xóa dòng trong DB của app** (không đụng tệp người dùng).

### 6.2 API Rust (`storage-core::dedupe`, đồng bộ)

```
pub fn dup_scan(volume_key: &str, opts: DupOptions, cancel: &CancelToken,
                on_progress: &dyn Fn(DupProgress)) -> Result<DupRunSummary, DupError>;
pub fn dup_continue(run_id: i64, cancel: &CancelToken, on_progress: &dyn Fn(DupProgress)) -> Result<DupRunSummary, DupError>;
pub fn dup_groups(run_id: i64, page: Page, sort: DupSort) -> Result<Vec<DupGroup>, DupError>;
pub fn dup_members(run_id: i64, group_id: i64) -> Result<Vec<DupMember>, DupError>;
pub fn dup_set_keep(run_id: i64, group_id: i64, keep_seqs: &[u32]) -> Result<(), DupError>;
pub fn dup_make_plan(run_id: i64, group_ids: Option<&[i64]>) -> Result<Plan, DupError>;   // gọi action::plan
```

`DupOptions`: `min_size`, `exclude` (thêm tên thư mục), `keep_folders`, `include_appdata`, `threads` (mặc định tự chọn). `dup_make_plan` tạo `PlanRequest` kiểu `dedupe` với `paths` là các bản **bị xóa**, và `preconditions` là `{path, size, modified_at}` của **mọi bản giữ lại** trong cùng nhóm. S04 bổ sung trường `preconditions` (xem mục 13).

### 6.3 Lệnh Tauri và sự kiện

| Lệnh | Tham số | Trả về |
| --- | --- | --- |
| `dup_scan_start` | `volume`, `min_size?`, `exclude?`, `keep_folders?`, `include_appdata?` | `{run_id}` hoặc E-DUP-003 |
| `dup_scan_cancel` | `run_id` | `ok` |
| `dup_scan_continue` | `run_id` | `ok` (sau khi người dùng xác nhận ước tính lớn) |
| `dup_groups` | `run_id`, `page`, `sort` | danh sách nhóm |
| `dup_members` | `run_id`, `group_id` | danh sách thành viên |
| `dup_set_keep` | `run_id`, `group_id`, `keep_seqs` | `ok` hoặc E-DUP-001 |
| `dup_make_plan` | `run_id`, `group_ids?` | `Plan` (của S04) |

Sự kiện `dup://progress`: `{run_id, phase, files_done, files_total, bytes_done, bytes_total, elapsed_ms}` với `phase` là `candidates`, `partial`, `full`; tối đa 10 lần mỗi giây. Sự kiện `dup://estimate`: `{run_id, groups, bytes_to_read, eta_secs}` khi dừng chờ xác nhận. Việc thực hiện và hoàn tác dùng lệnh `action_*` của S04.

### 6.4 Mã lỗi

| Mã | Ý nghĩa |
| --- | --- |
| E-DUP-001 | Lựa chọn sẽ xóa hết các bản của một nhóm |
| E-DUP-002 | Thành viên của nhóm đã đổi hoặc mất khi lập kế hoạch |
| E-DUP-003 | Đang có lượt chạy trên ổ này |
| E-DUP-004 | Ổ chưa có index hoàn chỉnh (kèm E-IDX-007) |

## 7. Hành vi

**Chạy (`dup_scan`):**

1. Lấy ứng viên từ index (Tầng 0), áp các luật loại; chép vào `dup_member` với `run_id` mới. Không có index hoàn chỉnh: E-DUP-004.
2. **Tầng 1:** với mỗi nhóm cùng size, lấy `partial` từ `hash_cache` nếu `(size, mtime, hash_ver)` khớp, không thì đọc ba mẫu và tính. Nhóm còn dưới 2 tệp có `partial` giống nhau thì loại.
3. Tính ước tính cho Tầng 2. Nếu vượt 2 GiB: `state = waiting_confirm`, phát `dup://estimate`, dừng chờ `dup_scan_continue`.
4. **Tầng 2:** với mỗi nhóm còn lại, loại thành viên cùng tệp vật lý (hardlink), rồi băm toàn tệp bằng BLAKE3 (bỏ qua nếu có sẵn trong cache). Nhóm có `full` giống nhau và còn ít nhất 2 tệp phân biệt mới thành nhóm trùng.
5. Ghi `dup_group` và `dup_member`, áp quy tắc chọn bản giữ lại, đặt `state = complete`.

**Lập kế hoạch dọn (`dup_make_plan`):**

1. Kiểm tra từng nhóm: mọi thành viên còn tồn tại với `size` và `mtime` khớp. Không khớp: E-DUP-002 cho nhóm đó, nhóm khác vẫn đi tiếp.
2. Từ chối nếu một nhóm không còn bản giữ lại nào (E-DUP-001).
3. Gọi `action::plan` (S04) với `kind = dedupe`. Người dùng xem kế hoạch (số tệp, byte, cảnh báo, mục bị chặn) rồi mới xác nhận ở S04.

**Sau khi thực hiện:** giao diện loại các thành viên đã chuyển khỏi kết quả đang hiển thị. Index tự cập nhật ở lần làm mới sau (S03) hoặc quét lại (S01).

## 8. Lỗi và trường hợp biên

- Tệp khóa, không quyền đọc: bỏ qua, đếm lỗi, không dừng.
- Tệp bị xóa hoặc đổi trong lúc băm: bỏ kết quả của tệp đó.
- Tệp rất lớn (hàng chục GB): đọc theo khối, báo tiến độ theo byte, hủy được trong 2 giây.
- Ổ đầy hoặc DB hash lỗi ghi: dừng lượt chạy, giữ phần đã có (cache vẫn dùng được lần sau).
- Đường dẫn trên 260 ký tự, tên có dấu tiếng Việt, emoji: đúng.
- Hai tệp cùng nội dung nhưng khác tên, khác thư mục: là trùng (nội dung quyết định, không xét tên).
- Tệp cùng tên cùng nội dung trên hai ổ: không xử lý ở S05 (S08).
- Máy sleep hoặc app đóng giữa chừng: lượt chạy ở trạng thái `running` bị đánh dấu `cancelled` khi mở lại, kết quả một phần giữ trong cache.
- Index bị quét lại hoặc hoán đổi giữa chừng: không ảnh hưởng, vì ứng viên đã chép vào `dup_member`.

## 9. An toàn

- **Bất biến 1 và 2:** mọi xóa đi qua S04 (chạy thử, ghi trước, hoàn tác). S05 không gọi hàm xóa nào.
- **Không bao giờ xóa hết các bản**: chặn ở `dup_set_keep` và `dup_make_plan`, kiểm tra lại ở S04 bằng điều kiện tiên quyết ngay trước khi chuyển.
- **Bất biến 4:** không đọc nội dung tệp đám mây chưa tải (cờ 2); vị trí bị hàng rào chặn chỉ làm bản giữ lại.
- Bất biến 3: DB hash cục bộ, từ chối đường dẫn mạng.
- **Không đưa nội dung tệp vào log**; đường dẫn đầy đủ không ghi ở mức `info`.
- Đọc ở chế độ chia sẻ đầy đủ, không khóa tệp của người dùng, không ghi tệp của người dùng.
- Test chỉ chạy trong thư mục sandbox.

## 10. Hiệu năng (đề xuất, **cần đo**, chốt sau S00)

| Chỉ số | Mục tiêu đề xuất |
| --- | --- |
| Tầng 0 trên index 1 triệu entry | Dưới 3 giây |
| Tầng 1 trên SSD | Ghi nhận số tệp mỗi giây, không có mốc cứng trước khi đo |
| Tầng 2 | Đạt từ 70% băng thông đọc tuần tự của ổ |
| Lần chạy thứ hai không đổi dữ liệu | Đọc gần 0 byte, xong trong vài giây |
| RAM | Không tăng theo số tệp hay số nhóm |
| Giao diện khi đang băm | Không giật; hủy trong 2 giây |

## 11. Tiêu chí nghiệm thu

| Mã | Tiêu chí | Cách kiểm |
| --- | --- | --- |
| S05-AC-01 | Loại ứng viên đúng: size 0, dưới ngưỡng, cờ 1/2/16, thư mục loại trừ, Kho cách ly; vị trí bị chặn chỉ làm bản giữ lại | Unit test |
| S05-AC-02 | Tệp cùng size, đầu giống nhau, khác ở giữa hoặc cuối: không bị gộp nhầm ở kết quả cuối | Test trên fixture |
| S05-AC-03 | Nhóm trùng khớp manifest của fixture (nguồn đối chiếu độc lập): không bỏ sót, không gộp nhầm | Test tích hợp |
| S05-AC-04 | Lần chạy 2 đọc gần 0 byte; đổi `mtime` hoặc `size` thì băm lại; đổi `hash_ver` thì băm lại; cache còn sau khi index bị quét lại | Test tích hợp, đếm byte đọc |
| S05-AC-05 | Các tên cùng tệp vật lý (hardlink) không bị coi là trùng; nhóm còn dưới 2 tệp phân biệt bị loại | Test trên Windows |
| S05-AC-06 | Tệp đổi trong lúc băm: bỏ kết quả; tệp khóa hoặc không quyền: đếm lỗi, không dừng | Test tích hợp |
| S05-AC-07 | Mọi tổ hợp chọn xóa hết các bản của nhóm bị từ chối (E-DUP-001) | Test thuộc tính |
| S05-AC-08 | Quy tắc chọn bản giữ lại đúng thứ tự R1 đến R4 và xác định | Unit test |
| S05-AC-09 | Bản giữ lại bị xóa hoặc sửa sau khi lập kế hoạch: `execute` không chuyển các bản của nhóm đó (E-QUA-011), nhóm khác vẫn chạy | Test tích hợp với S04 |
| S05-AC-10 | Không có đường xóa nào ngoài `action::execute`; kế hoạch gắn `kind = dedupe` | `cargo xtask check` + thử phá |
| S05-AC-11 | Hủy dừng trong 2 giây ở mọi pha; chạy lại tận dụng cache | Test tích hợp |
| S05-AC-12 | RAM không tăng theo số tệp và số nhóm (kết quả phân trang từ SQLite) | Đo trên dữ liệu lớn sinh sẵn |
| S05-AC-13 | Đạt hay không đạt mục 10 theo số đo trên máy Bùi | Báo cáo + JSON + `bench-compare` |
| S05-AC-14 | Ổ HDD: phát hiện chi phí tìm kiếm và dùng 1 luồng đọc (nếu máy có HDD); không rõ thì 2 luồng | Thủ công, ghi nhận |
| S05-AC-15 | Màn «Tệp trùng lặp» hiển thị nhóm phân trang, chọn hàng loạt, xem kế hoạch trước khi xác nhận; đường cũ chọn lại được bằng cấu hình; app cũ build và chạy | Thủ công + build |

Ngoài ra: `cargo xtask check` xanh; dependency đúng danh sách đã duyệt.

## 12. Kế hoạch test

- **Mở rộng `fixture-gen` (S01)**: tham số `--dup-groups N`; tạo các nhóm trùng cố ý, cặp «đầu giống, giữa khác», cặp «cuối khác», hardlink, tên trùng nhưng nội dung khác; manifest ghi đúng các nhóm trùng. Dùng bộ sinh số giả ngẫu nhiên tự viết, không thêm crate.
- **Test thuộc tính** cho chọn bản giữ lại và `dup_set_keep` (hạt giống cố định).
- **Test cache**: đếm byte đọc bằng bộ đếm trong lớp đọc tệp.
- **Test với S04**: kế hoạch dedupe, điều kiện tiên quyết, hoàn tác một lô dedupe khôi phục đủ.
- **Thủ công trên máy Bùi** (theo S00 mục 14): AC-05, 13, 14, 15.
- Test có xóa chỉ chạy trong sandbox, đi qua S04.

## 13. Chuyển đổi và thay đổi tài liệu khác

- `vol_<id>.hash.db` tạo mới, không đụng dữ liệu cũ. Đường dẫn Blake3 hiện có trong app giữ lại, bật bằng cờ `dedupe_engine_v2`; gỡ ở bước sau.
- **Sửa S04 (đã đánh dấu trong S04):** `Plan` có thêm `preconditions` (danh sách `{path, size, modified_at}` phải còn nguyên khi thực hiện) và mã `E-QUA-011`.

## 14. Câu hỏi mở (không câu nào chặn)

1. Cách phát hiện ổ HDD: dự kiến truy vấn thuộc tính chi phí tìm kiếm của thiết bị qua `DeviceIoControl`; **cần xác minh** ở S05-T02 trên máy thật.
2. Màn «Tệp trùng lặp (Blake3)» hiện có dùng cấu trúc dữ liệu nào, bộ chọn hàng loạt nằm ở đâu (B0-survey).
3. Ngưỡng mặc định 1 MiB và loại `AppData` có hợp lý với thói quen của Bùi không: ghi nhận sau lần chạy thử đầu tiên.
4. Số liệu về lượng đọc ngẫu nhiên của ba mẫu 16 KiB trên HDD: chỉ là ước lượng của tôi, **cần đo**.

## 15. Nhiệm vụ con

- **S05-T01** Contract, ADR-007, schema, mã lỗi; đánh dấu thay đổi S04.
- **S05-T02** Thăm dò: phát hiện HDD, đọc thông tin tệp theo handle, tốc độ đọc ba mẫu so với đọc tuần tự.
- **S05-T03** Mở rộng `fixture-gen` và manifest nhóm trùng.
- **S05-T04** Chọn ứng viên và Tầng 0; `hash_cache`, Tầng 1 (AC-01, 02, 04).
- **S05-T05** Tầng 2, nhận diện hardlink, xử lý tệp đổi hoặc khóa (AC-03, 05, 06).
- **S05-T06** Quy tắc giữ lại, `dup_set_keep`, `dup_make_plan` với điều kiện tiên quyết (AC-07, 08, 09, 10).
- **S05-T07** Hủy, ước tính, bộ nhớ (AC-11, 12).
- **S05-T08** Lệnh Tauri, sự kiện, nối vào màn hiện có, cờ `dedupe_engine_v2` (AC-15).
- **S05-T09** Dừng chờ Bùi chạy thử thật và đo (AC-05, 13, 14, 15).
- **S05-T10** Báo cáo, session log, cập nhật STATE.

## 16. Prompt giao Antigravity (dùng sau khi spec đóng băng)

```
VAI TRÒ: Người thực thi dự án MyOffice OmniCleaner, bước S05 (chế độ ĐẦY ĐỦ).
Làm đúng spec S05-v1 đã đóng băng, không tự sửa, không làm ngoài phạm vi.
Đây là chức năng dẫn tới xóa dữ liệu: không đi đường tắt, không bỏ qua S04.

NẠP NGỮ CẢNH (theo thứ tự): AGENTS.md, docs/00-charter.md, docs/STATE.md,
docs/07-conventions.md, docs/glossary.md, docs/05-reports/B0-survey.md,
docs/05-reports/S01-report.md, docs/05-reports/S04-report.md, spec S05,
ADR-003, ADR-005, ADR-007.

QUY TRÌNH:
1. Chạy cargo xtask check, báo kết quả. Viết 10 dòng hiểu biết, DỪNG chờ xác nhận.
2. Lập plan (nêu dependency và tính năng crate windows sẽ thêm). DỪNG chờ duyệt G3.
3. Làm T01 đến T08. Test cho từng S05-AC trước hoặc cùng lúc. Commit S05/Tnn: mô tả.
4. T02 và T09 cần tôi chạy trên máy thật: DỪNG và nói rõ cần tôi làm gì.
5. Mơ hồ, mâu thuẫn, không khả thi: DỪNG, ghi Spec Question kèm bằng chứng.

CẤM: gọi hàm xóa của std::fs; xóa hoặc chuyển tệp ngoài action::execute; quyết định «trùng»
bằng hash nhanh thay vì BLAKE3 toàn tệp; cho phép xóa hết các bản của một nhóm; đọc tệp có
cờ đám mây; dùng mmap để băm; ghi nội dung tệp vào log; thêm dependency ngoài danh sách đã
duyệt; báo xong khi còn tiêu chí chưa đạt.
```
