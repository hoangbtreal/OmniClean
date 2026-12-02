# Spec S05b — Tệp trùng nhiều ổ (mở rộng S05)

Phiên bản 1 · Trạng thái: **Draft** · 19/11/2026 · Chế độ quy trình: **ĐẦY ĐỦ** (G1 đến G5, vì dẫn tới xóa dữ liệu người dùng)

**Điều kiện đóng băng (G2):** S05 đã qua G5 (cùng B0, S00, S01, S04); S05 phải cho phép dùng lại hàm băm và bộ nhớ đệm hash (xem mục 4). **Không có việc cần Bùi quyết định:** các lựa chọn ở mục 5 là giả định đã chọn, không đồng ý mục nào thì gạch bỏ.

```
---
id: S05b
version: 1
status: draft
depends_on: [B0, S00, S01, S04, S05]
mode: full
acceptance: [S05b-AC-01, S05b-AC-02, S05b-AC-03, S05b-AC-04, S05b-AC-05, S05b-AC-06, S05b-AC-07, S05b-AC-08, S05b-AC-09, S05b-AC-10, S05b-AC-11, S05b-AC-12]
files_allowed:
  - crates/storage-core/**
  - xtask/src/**
  - tools/fixtures/**
  - Cargo.toml (gốc: chỉ thêm tính năng crate windows đã duyệt)
  - docs/01-decisions/ADR-011-dedupe-multi-volume.md
  - docs/03-contracts/db-schema.md
  - docs/03-contracts/tauri-commands.md
  - docs/03-contracts/error-codes.md
  - docs/05-reports/S05b-*
  - <tệp Tauri đăng ký lệnh, điền từ B0-survey>
  - <tệp màn Tệp trùng lặp, điền từ B0-survey>
files_forbidden:
  - crates/elevated-helper/**
  - mọi tệp khác của code hiện có
invariants: [1, 2, 3, 4, 6, 7, 8]
---
```

## 2. Mục tiêu

Tìm tệp trùng **giữa nhiều ổ cục bộ** (ví dụ C: và D:) và dọn qua S04, dùng lại toàn bộ băm ba tầng và bộ nhớ đệm của S05. Ví dụ điển hình: cùng một thư mục ảnh vừa có trên ổ hệ thống vừa có trên ổ dữ liệu, người dùng muốn giữ bản ở ổ D: và trả dung lượng ổ C:.

## 3. Phạm vi

**Làm:** chọn nhiều ổ; lọc ứng viên theo kích thước **xuyên ổ**; dùng lại Tầng 1 và Tầng 2 của S05; lưu kết quả xuyên ổ; quy tắc chọn bản giữ lại có «ổ ưu tiên»; lập một kế hoạch S04 cho **mỗi ổ**; nhận biết ổ đã đổi; nối vào màn «Tệp trùng lặp».

**Không làm:** ổ mạng (luôn bị từ chối); sao chép hay chuyển tệp giữa các ổ (S04 cấm thao tác chéo ổ); hardlink hay reflink; ảnh gần giống; trùng trên cloud; bất kỳ việc xóa nào ngoài `action::execute`.

## 4. Phụ thuộc

S01 (index mỗi ổ), S04 (kế hoạch, kho cách ly mỗi ổ, `preconditions`), S05 (Tầng 1, Tầng 2, `hash_cache` theo ổ, quy tắc loại ứng viên, quy tắc giữ bản trong cùng ổ). S05b **không đổi hành vi** của S05; bước T01 chỉ tách hàm băm và truy cập cache của S05 thành hàm dùng chung. Crate `windows` đã duyệt (loại ổ, số serial ổ).

## 5. Thiết kế và quyết định (ghi vào ADR-011)

```
index ổ C:, D:, ... ─► Tầng 0 xuyên ổ (size, SQL) ─► Tầng 1/2 theo Từng ổ (cache S05) ─► nhóm xuyên ổ
   ─► giữ bản (ổ ưu tiên) ─► MỘT kế hoạch S04 cho MỖI ổ (preconditions xuyên ổ) ─► execute từng ổ
```

| Quyết định | Lý do |
| --- | --- |
| Kết quả lưu ở `dup_cross.db` riêng trong thư mục dữ liệu | Nhóm xuyên ổ không thuộc ổ nào; không sửa `vol_<id>.hash.db` của S05 |
| Tầng 0 gom ứng viên **từ mọi ổ chọn** rồi nhóm theo size; chỉ giữ nhóm có ít nhất 2 tệp (có thể mỗi ổ chỉ một tệp) | Nhóm xuyên ổ thường mỗi ổ chỉ có một bản, S05 đơn ổ sẽ bỏ sót |
| Tầng 1 và Tầng 2 chạy **tuần tự từng ổ**, dùng cache của ổ đó | Không biết hai ổ có cùng một đĩa vật lý hay không (hai phân vùng cùng đĩa), chạy song song dễ làm đầu đọc nhảy liên tục |
| Hành động **chỉ theo từng ổ**: một kế hoạch S04 cho mỗi ổ, không chuyển tệp qua ổ khác | S04 cấm thao tác chéo ổ; mỗi ổ có kho cách ly riêng |
| **Quyết định giữa các ổ phải do người dùng**: không đặt «ổ ưu tiên» thì mặc định **giữ một bản mỗi ổ** | Xóa bản ở ổ này dựa vào bản ở ổ khác là đánh đổi thật sự (ổ kia có thể bị tháo, hỏng) |
| Ổ được đánh dấu rời (`DRIVE_REMOVABLE`) **không bao giờ tự thành nơi giữ duy nhất** | Xóa bản trên máy và chỉ còn bản trên USB là đánh đổi người dùng không ngờ tới. Ổ cứng ngoài qua USB thường hiện là ổ cố định nên **không phát hiện được**; giao diện luôn ghi rõ «giữ ở ổ X:» |
| Nhận biết ổ bằng **số serial** lúc quét, kiểm tra lại lúc lập kế hoạch và thực hiện | Chữ ổ có thể bị gán cho đĩa khác sau khi tháo rồi cắm lại |
| Ổ mạng (`DRIVE_REMOTE`) luôn bị từ chối | Không xóa trên ổ mạng; không đảm bảo sự nhất quán |
| Chỉ dùng ổ đã có **index hoàn chỉnh** | Không tự quét trong lúc chạy; mời quét ổ thiếu trước |

**Ứng viên:** cùng quy tắc loại như S05 mục 5 (kích thước 0, dưới ngưỡng, cờ 1, 2, 16, thư mục loại trừ, `AppData`, Kho cách ly). Vị trí bị hàng rào S04 chặn vẫn vào nhóm nhưng **chỉ làm bản giữ lại**. Hardlink chỉ tồn tại trong cùng một ổ nên chỉ gộp phân biệt ở mức từng ổ như S05.

**Quy tắc chọn bản giữ lại (xác định):**

1. Bản bị hàng rào chặn hoặc có cờ 1 hoặc 2: luôn giữ.
2. Bản nằm trong « thư mục ưu tiên giữ » của người dùng: giữ.
3. Nếu người dùng đặt **«ổ ưu tiên»** (danh sách có thứ tự): trong nhóm, giữ các bản nằm trên ổ ưu tiên đầu tiên có bản; các ổ khác được đề xuất xóa.
4. Trong cùng một ổ, áp quy tắc của S05 (`created_at` sớm nhất, rồi đường dẫn ngắn nhất, rồi so chuỗi).
5. **Không đặt ổ ưu tiên:** mỗi ổ giữ đúng một bản (theo quy tắc 4), không đề xuất xóa bản cuối cùng của bất kỳ ổ nào.
6. Bản giữ lại duy nhất nằm trên ổ rời: không tự chọn, nhóm đánh dấu `needs_choice`, người dùng phải chọn tường minh (E-DUPX-004).
7. Luôn còn ít nhất một bản giữ.

## 6. Contract

### 6.1 `dup_cross.db` (`user_version = 1`, PRAGMA như S01, từ chối đường dẫn không cục bộ)

```
CREATE TABLE dupx_run (
  run_id INTEGER PRIMARY KEY, started_at INTEGER NOT NULL, finished_at INTEGER,
  state TEXT NOT NULL,          -- running|waiting_confirm|complete|cancelled|failed
  params TEXT NOT NULL,         -- JSON: volumes, min_size, exclude, keep_folders, prefer_volumes
  bytes_hashed INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE dupx_volume (
  run_id INTEGER NOT NULL, volume_key TEXT NOT NULL,
  serial TEXT NOT NULL,         -- số serial lúc quét
  drive_kind TEXT NOT NULL,     -- fixed|removable
  PRIMARY KEY (run_id, volume_key)
) WITHOUT ROWID;
CREATE TABLE dupx_cand (        -- bảng tạm Tầng 0, dọn khi xong lượt chạy
  run_id INTEGER NOT NULL, volume_key TEXT NOT NULL, path TEXT NOT NULL,
  size INTEGER NOT NULL, created_at INTEGER NOT NULL, modified_at INTEGER NOT NULL, flags INTEGER NOT NULL,
  PRIMARY KEY (run_id, volume_key, path)
) WITHOUT ROWID;
CREATE INDEX idx_cand_size ON dupx_cand(run_id, size);
CREATE TABLE dupx_group (
  run_id INTEGER NOT NULL, group_id INTEGER NOT NULL,
  size INTEGER NOT NULL, full BLOB NOT NULL,
  members INTEGER NOT NULL, volumes INTEGER NOT NULL,
  reclaimable INTEGER NOT NULL,          -- size × (thành viên không giữ), đề xuất
  needs_choice INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (run_id, group_id)
) WITHOUT ROWID;
CREATE INDEX idx_dupxg_reclaim ON dupx_group(run_id, reclaimable DESC);
CREATE TABLE dupx_member (
  run_id INTEGER NOT NULL, group_id INTEGER NOT NULL, seq INTEGER NOT NULL,
  volume_key TEXT NOT NULL, path TEXT NOT NULL, size INTEGER NOT NULL,
  created_at INTEGER NOT NULL, modified_at INTEGER NOT NULL, flags INTEGER NOT NULL,
  keep INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (run_id, group_id, seq)
) WITHOUT ROWID;
```

### 6.2 API Rust (`storage-core::dedupe_cross`, đồng bộ)

```
pub fn dupx_scan(volumes: &[String], opts: DupxOptions, cancel: &CancelToken,
                 on_progress: &dyn Fn(DupxProgress)) -> Result<DupxRunSummary, DupxError>;
pub fn dupx_continue(run_id: i64, cancel: &CancelToken, on_progress: &dyn Fn(DupxProgress)) -> Result<DupxRunSummary, DupxError>;
pub fn dupx_groups(run_id: i64, page: Page, sort: DupxSort) -> Result<Vec<DupxGroup>, DupxError>;
pub fn dupx_members(run_id: i64, group_id: i64) -> Result<Vec<DupxMember>, DupxError>;
pub fn dupx_set_keep(run_id: i64, group_id: i64, keep_seqs: &[u32]) -> Result<(), DupxError>;
pub fn dupx_set_prefer_volumes(run_id: i64, prefer: &[String]) -> Result<(), DupxError>;   // tính lại keep
pub fn dupx_make_plans(run_id: i64, group_ids: Option<&[i64]>) -> Result<Vec<Plan>, DupxError>;  // một Plan mỗi ổ
```

`DupxOptions`: `min_size`, `exclude`, `keep_folders`, `prefer_volumes`, `include_removable` (mặc định false), `threads` (như S05). **Trừu tượng hóa ổ**: `VolumeProvider` (liệt kê ổ cục bộ: khóa, số serial, loại, đường dẫn gốc) có bản thật (Windows) và bản giả lập (ánh xạ thư mục tạm thành «ổ») để test chạy trên CI.

`dupx_make_plans` tạo, với mỗi ổ có bản bị xóa, một `PlanRequest` `kind = dedupe` chỉ gồm đường dẫn trên ổ đó; `preconditions` là `{path, size, modified_at}` của **mọi bản giữ lại của nhóm, kể cả ở ổ khác**. Thứ tự thực hiện do giao diện điều phối, từng ổ một.

### 6.3 Lệnh Tauri và sự kiện

| Lệnh | Tham số | Trả về |
| --- | --- | --- |
| `dupx_volumes` | không | danh sách ổ: khóa, loại, có index hoàn chỉnh hay chưa |
| `dupx_scan_start` | `volumes[]`, `min_size?`, `exclude?`, `keep_folders?`, `include_removable?` | `{run_id}` hoặc lỗi |
| `dupx_scan_cancel` | `run_id` | `ok` |
| `dupx_scan_continue` | `run_id` | `ok` |
| `dupx_groups` | `run_id`, `page`, `sort` | danh sách nhóm |
| `dupx_members` | `run_id`, `group_id` | thành viên kèm ổ |
| `dupx_set_keep` | `run_id`, `group_id`, `keep_seqs` | `ok` hoặc E-DUP-001 |
| `dupx_set_prefer_volumes` | `run_id`, `prefer[]` | `ok` |
| `dupx_make_plans` | `run_id`, `group_ids?` | danh sách `Plan` (S04), mỗi ổ một kế hoạch |

Sự kiện `dupx://progress`: `{run_id, volume, phase, files_done, files_total, bytes_done, bytes_total, elapsed_ms}`, tối đa 10 lần mỗi giây; `dupx://estimate`: như S05. Thực hiện và hoàn tác dùng `action_*` của S04.

### 6.4 Mã lỗi

| Mã | Ý nghĩa |
| --- | --- |
| E-DUPX-001 | Ổ bị từ chối (ổ mạng, không phải ổ cục bộ, ổ rời chưa chọn tường minh) |
| E-DUPX-002 | Ổ đã đổi (số serial khác) hoặc không còn gắn; không thay đổi gì trên ổ đó |
| E-DUPX-003 | Ổ chưa có index hoàn chỉnh (kèm E-IDX-007) |
| E-DUPX-004 | Nhóm chỉ còn bản giữ trên ổ rời, cần người dùng chọn tường minh |
| E-DUPX-005 | Đang có lượt chạy xuyên ổ khác |

Mã E-DUP-001 (xóa hết các bản) và E-QUA-011 (điều kiện tiên quyết) dùng chung với S05 và S04.

## 7. Hành vi

**Chạy (`dupx_scan`):**

1. Kiểm tra từng ổ: loại ổ mạng (E-DUPX-001), ổ rời chỉ nhận khi `include_removable`, ổ thiếu index (E-DUPX-003); ghi `serial` và `drive_kind` vào `dupx_volume`.
2. **Tầng 0:** với mỗi ổ, chép ứng viên từ index vào `dupx_cand`; giữ các kích thước xuất hiện ít nhất 2 lần (xuyên ổ).
3. **Tầng 1:** từng ổ, từng tệp thuộc nhóm size còn lại: lấy `partial` từ cache của ổ hoặc tính. Nhóm (size, partial) còn dưới 2 tệp bị loại.
4. Ước tính Tầng 2; vượt 2 GiB thì dừng chờ xác nhận như S05.
5. **Tầng 2:** từng ổ, băm toàn tệp bằng BLAKE3 (cache của ổ), gộp thành viên cùng tệp vật lý trong cùng ổ. Nhóm (size, full) có ít nhất 2 tệp phân biệt thì thành nhóm xuyên ổ.
6. Ghi `dupx_group` và `dupx_member`, áp quy tắc giữ bản (mục 5), dọn `dupx_cand`, `state = complete`.

**Lập kế hoạch (`dupx_make_plans`):**

1. Với mỗi ổ liên quan, kiểm tra lại **số serial**; lệch hoặc mất ổ: E-DUPX-002, bỏ ổ đó (nhóm có bản giữ ở ổ đó cũng bị loại khỏi kế hoạch).
2. Kiểm tra mọi thành viên còn tồn tại với `size` và `mtime` khớp; không khớp: E-DUP-002 cho nhóm đó.
3. Từ chối nhóm không còn bản giữ (E-DUP-001); nhóm `needs_choice` chưa chọn thì bỏ (E-DUPX-004).
4. Tạo một `Plan` mỗi ổ (S04) với `preconditions` xuyên ổ.

**Thực hiện:** giao diện hiển thị tổng hợp các kế hoạch (mỗi ổ bao nhiêu tệp và byte, bản giữ ở ổ nào), người dùng xác nhận từng ổ; `action_execute` chạy từng kế hoạch. Điều kiện tiên quyết kiểm bản giữ ngay trước khi xóa bản trùng, kể cả khi bản giữ ở ổ khác.

## 8. Lỗi và trường hợp biên

- Ổ bị tháo hoặc đổi chữ giữa lúc chạy: E-DUPX-002; không đụng ổ đó; các ổ khác vẫn chạy.
- Bản giữ ở ổ B bị xóa hay sửa giữa lúc thực hiện kế hoạch ổ A: điều kiện tiên quyết chặn (E-QUA-011), không xóa bản ở ổ A.
- Thực hiện ổ A xong rồi ổ B lỗi: vẫn an toàn vì mỗi nhóm luôn còn bản giữ; báo kết quả từng ổ.
- Cùng đường dẫn tương đối trên hai ổ (`D:/Anh` và `E:/Anh`): khác nhau theo ổ, không nhầm.
- Tệp nằm trên ổ dùng chung một đĩa vật lý: tốc độ ghi nhận trong báo cáo, không giả định.
- Hết dung lượng hoặc lỗi ghi `dup_cross.db`: dừng lượt chạy, giữ cache; không ảnh hưởng dữ liệu người dùng.
- Ổ có index cũ nhiều ngày: giao diện nhắc làm mới index trước; trước khi lập kế hoạch vẫn đọc lại trực tiếp.
- Người dùng đổi «ổ ưu tiên» sau khi đã chọn tay một số nhóm: lựa chọn tay luôn thắng, chỉ tính lại nhóm chưa chọn tay.

## 9. An toàn

- **Bất biến 1 và 2:** mọi xóa đi qua S04 (chạy thử, ghi trước, hoàn tác); S05b không gọi hàm xóa nào.
- **Không bao giờ xóa hết các bản**: chặn ở `dupx_set_keep`, `dupx_make_plans` và điều kiện tiên quyết.
- **Không bao giờ tự dọn để chỉ còn bản trên ổ rời**; ổ mạng bị từ chối; nhận biết ổ bằng số serial.
- Bất biến 3: `dup_cross.db` cục bộ, từ chối đường dẫn mạng. Bất biến 4: không đọc tệp đám mây chưa tải.
- Không đưa nội dung tệp vào log; đường dẫn đầy đủ không ghi ở mức `info`.
- Giao diện luôn nói rõ «giữ ở ổ X:» trước khi xác nhận; không có nút xóa bỏ qua kế hoạch.
- Test chỉ trong thư mục sandbox với `VolumeProvider` giả lập; chạy thật trên máy Bùi chỉ đi qua S04.

## 10. Hiệu năng (đề xuất, **cần đo**)

| Chỉ số | Mục tiêu đề xuất |
| --- | --- |
| Tầng 0 xuyên ổ trên hai index 1 triệu entry mỗi ổ | Dưới 6 giây |
| Tầng 1 và 2 | Như S05 (theo từng ổ, tuần tự) |
| Lần chạy thứ hai không đổi dữ liệu | Đọc gần 0 byte nhờ cache S05 |
| RAM | Không tăng theo số tệp hay số nhóm |

## 11. Tiêu chí nghiệm thu

| Mã | Tiêu chí | Cách kiểm |
| --- | --- | --- |
| S05b-AC-01 | Chỉ nhận ổ cố định có index hoàn chỉnh; ổ mạng bị từ chối; ổ rời cần chọn tường minh kèm cảnh báo | Unit test với `VolumeProvider` giả lập |
| S05b-AC-02 | Nhóm xuyên ổ khớp manifest fixture hai «ổ» giả lập 100%: không sót, không gộp nhầm; nhóm mỗi ổ chỉ một bản vẫn được nhận ra | Test tích hợp |
| S05b-AC-03 | Dùng lại cache S05: lần chạy 2 đọc gần 0 byte; đổi `mtime` hay `size` thì băm lại | Test, đếm byte đọc |
| S05b-AC-04 | Quy tắc giữ bản đúng thứ tự 1 đến 7; không đặt ổ ưu tiên thì mỗi ổ giữ đúng một bản; xác định | Unit test |
| S05b-AC-05 | Mọi tổ hợp chọn xóa hết các bản của nhóm đều bị từ chối (E-DUP-001) | Test thuộc tính |
| S05b-AC-06 | Nhóm chỉ còn bản giữ trên ổ rời không tự chọn, đánh dấu `needs_choice` và đòi xác nhận tường minh (E-DUPX-004) | Unit test |
| S05b-AC-07 | Số serial đổi hoặc ổ mất giữa chừng: E-DUPX-002, không thay đổi gì ở ổ đó, các ổ khác vẫn chạy | Test mô phỏng |
| S05b-AC-08 | `dupx_make_plans` tạo một `Plan` mỗi ổ, `preconditions` xuyên ổ; bản giữ ở ổ B bị đổi thì kế hoạch ổ A không xóa bản của nhóm đó (E-QUA-011); ổ B lỗi không làm mất bản giữ | Test tích hợp với S04 |
| S05b-AC-09 | Hủy dừng trong 2 giây ở mọi pha; chạy lại tận dụng cache | Test tích hợp |
| S05b-AC-10 | RAM không tăng theo số tệp và số nhóm | Đo trên dữ liệu lớn sinh sẵn |
| S05b-AC-11 | Đạt hay không đạt mục 10 theo số đo trên máy Bùi (có hai ổ thật); đúng số serial trên ổ thật | Báo cáo + JSON + `bench-compare` + thủ công |
| S05b-AC-12 | Màn «Tệp trùng lặp» có «Quét nhiều ổ», chọn ổ, hiển thị ổ của từng bản, nút «Giữ ở ổ D:», xem từng kế hoạch theo ổ; cờ `dedupe_cross_v2`; chức năng cũ không đổi; app cũ build và chạy | Thủ công + build |

Ngoài ra: `cargo xtask check` xanh; dependency đúng danh sách đã duyệt; S05 vẫn đạt toàn bộ AC của nó sau khi tách hàm dùng chung.

## 12. Kế hoạch test

- **`VolumeProvider` giả lập:** hai hoặc ba thư mục tạm đóng vai «ổ», có số serial và loại tùy ý; mọi test logic chạy trên CI.
- **Mở rộng `fixture-gen` (S01, S05):** `--volumes N` tạo N «ổ» giả lập với các nhóm trùng xuyên ổ cố ý, nhóm chỉ trùng trong một ổ, nhóm chỉ còn bản ở ổ rời; manifest ghi đúng.
- **Test thuộc tính** cho quy tắc giữ bản và chặn xóa hết.
- **Test với S04:** hai kế hoạch ở hai ổ, điều kiện tiên quyết xuyên ổ, hoàn tác từng lô.
- **Thủ công trên máy Bùi** (theo S00 mục 14): AC-11, 12; nếu có USB thì thử cảnh báo ổ rời.

## 13. Chuyển đổi và tương thích

- `dup_cross.db` tạo mới, không đụng DB cũ. S05 và giao diện S05 giữ nguyên; S05b thêm đường «Quét nhiều ổ» bật bằng cờ `dedupe_cross_v2`.
- Khi S09 cập nhật `hash_ver`, cả hai phần tự băm lại theo cùng quy tắc.

## 14. Câu hỏi mở (không câu nào chặn)

1. Lấy số serial ổ và loại ổ bằng API nào là gọn nhất trong crate `windows` đã duyệt (dự kiến `GetVolumeInformationW` và `GetDriveTypeW`): xác minh ở T02.
2. Máy Bùi có bao nhiêu ổ cục bộ, đã quét index ổ nào: ghi ở T02 để chốt kịch bản đo.
3. Ổ cứng ngoài qua USB báo `DRIVE_FIXED`: không phát hiện được; đã ghi trong mục 5, không chặn.
4. Nên cho gắn nhãn «ổ số» (ổ chứa Windows) để giao diện cảnh báo rõ: đề xuất có, nhưng không chặn việc dọn.

## 15. Nhiệm vụ con

- **S05b-T01** Contract, ADR-011, mã lỗi; tách hàm băm và truy cập cache của S05 thành hàm dùng chung, S05 vẫn đạt mọi AC.
- **S05b-T02** Thăm dò: liệt kê ổ cục bộ, số serial, loại ổ, tình trạng index trên máy Bùi.
- **S05b-T03** `VolumeProvider` (thật, giả lập); mở rộng `fixture-gen --volumes`.
- **S05b-T04** Tầng 0 xuyên ổ, Tầng 1 và 2 theo từng ổ, kết quả `dup_cross.db` (AC-01, 02, 03).
- **S05b-T05** Quy tắc giữ bản, ổ ưu tiên, ổ rời (AC-04, 05, 06).
- **S05b-T06** `dupx_make_plans`, nhận biết ổ đổi, tích hợp S04 (AC-07, 08).
- **S05b-T07** Hủy, ước tính, bộ nhớ (AC-09, 10).
- **S05b-T08** Lệnh Tauri, sự kiện, màn «Tệp trùng lặp» mở rộng, cờ `dedupe_cross_v2` (AC-12).
- **S05b-T09** Dừng chờ Bùi chạy thử thật và đo (AC-11, 12).
- **S05b-T10** Báo cáo, session log, cập nhật STATE.

## 16. Prompt giao Antigravity (dùng sau khi spec đóng băng)

```
VAI TRÒ: Người thực thi dự án MyOffice OmniCleaner, bước S05b (chế độ ĐẦY ĐỦ).
Làm đúng spec S05b-v1 đã đóng băng, không tự sửa, không làm ngoài phạm vi.
Đây là chức năng dẫn tới xóa dữ liệu trên nhiều ổ: không đi đường tắt, không bỏ qua S04.

NẠP NGỮ CẢNH (theo thứ tự): AGENTS.md, docs/00-charter.md, docs/STATE.md,
docs/07-conventions.md, docs/glossary.md, docs/05-reports/B0-survey.md,
docs/05-reports/S04-report.md, docs/05-reports/S05-report.md, spec S05b,
ADR-005, ADR-007, ADR-011.

QUY TRÌNH:
1. Chạy cargo xtask check, báo kết quả. Viết 10 dòng hiểu biết, DỪNG chờ xác nhận.
2. Lập plan (nêu tính năng crate windows sẽ thêm và phần S05 sẽ tách hàm). DỪNG chờ duyệt G3.
3. Làm T01 đến T08. Test cho từng S05b-AC trước hoặc cùng lúc. Commit S05b/Tnn: mô tả.
4. T02 và T09 cần tôi chạy trên máy thật: DỪNG và nói rõ cần tôi làm gì.
5. Mơ hồ, mâu thuẫn, không khả thi: DỪNG, ghi Spec Question kèm bằng chứng.

CẤM: gọi hàm xóa của std::fs; xóa hoặc chuyển tệp ngoài action::execute; chuyển hoặc sao chép tệp
chéo ổ; cho phép xóa hết các bản của một nhóm; tự chọn ổ rời làm nơi giữ duy nhất; quét ổ mạng;
bỏ qua kiểm tra số serial ổ; đổi hành vi của S05 khi tách hàm dùng chung; thêm dependency ngoài
danh sách đã duyệt; báo xong khi còn tiêu chí chưa đạt.
```
