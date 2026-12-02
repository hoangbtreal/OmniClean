# Spec S02 — Helper quyền cao và đọc MFT

Phiên bản 1 · Trạng thái: **Draft** · 11/11/2026 · Chế độ quy trình: **ĐẦY ĐỦ** (G1 đến G5, vì có quyền cao)

**Điều kiện đóng băng (G2):** B0, S00, S01 đã qua G5; `B0-survey.md` cho biết nơi đăng ký lệnh Tauri và giao diện. **Cần Bùi quyết định hai việc ở mục 14 trước G3.**

```
---
id: S02
version: 1
status: draft
depends_on: [B0, S00, S01]
mode: full
acceptance: [S02-AC-01, S02-AC-02, S02-AC-03, S02-AC-04, S02-AC-05, S02-AC-06, S02-AC-07, S02-AC-08, S02-AC-09, S02-AC-10, S02-AC-11, S02-AC-12, S02-AC-13, S02-AC-14]
files_allowed:
  - crates/elevated-helper/**
  - crates/storage-core/**
  - xtask/src/**
  - tools/fixtures/**
  - clippy.toml
  - Cargo.toml (gốc: thêm crate và dependency đã duyệt ở G3)
  - docs/01-decisions/ADR-004-mft-helper.md
  - docs/03-contracts/db-schema.md
  - docs/03-contracts/helper-protocol.md
  - docs/03-contracts/tauri-commands.md
  - docs/03-contracts/error-codes.md
  - docs/05-reports/S02-*
  - <tệp Tauri gọi helper và đăng ký lệnh, điền từ B0-survey>
  - <tệp giao diện nút Quét nhanh, điền từ B0-survey>
files_forbidden:
  - mọi tệp khác của code hiện có
invariants: [3, 4, 5, 6, 7, 8]
---
```

## 2. Mục tiêu

Quét lần đầu ổ NTFS bằng cách **đọc thẳng MFT** (bảng quản lý tệp của NTFS) thay vì duyệt từng thư mục, để lần đầu cũng nhanh. Đồng thời lấy `file_id` và `nlink` để **hết đếm trùng hardlink** (điểm yếu đã ghi ở S01). Việc cần quyền Administrator chỉ nằm trong một **helper riêng**; app chính không bao giờ chạy Admin.

## 3. Phạm vi

**Làm:** crate `elevated-helper`; nguồn quét `MftSource` trong `storage-core`; migration schema v2; phía app: kiểm tra điều kiện, nâng quyền bằng UAC, theo dõi tiến độ, hủy, kiểm tra kết quả, hoán đổi, tự chuyển về quét thường khi lỗi; nút «Quét nhanh» trên giao diện.

**Không làm:** USN Journal và cập nhật theo thay đổi (S03); xóa hay ghi lên ổ người dùng; đọc nội dung tệp; luồng dữ liệu phụ (ADS); dung lượng chiếm đĩa thật; helper chạy thường trú hoặc Windows service; ReFS, exFAT, ổ mạng; hỗ trợ tài khoản chuẩn nhập mật khẩu Admin khác.

## 4. Phụ thuộc

S01 qua G5 (trait `ScanSource`, `IndexSink`, writer, cộng dồn, hoán đổi, schema v1); S00 (đo); dependency mới cần Bùi duyệt ở G3 (mục 14).

## 5. Thiết kế và quyết định (ghi vào ADR-004)

```
App (quyền thường) ──UAC──► elevated-helper ── MftSource ──► vol_<id>.db.new
   ▲  đọc tiến độ, gửi cờ hủy qua tệp                              │
   └──── helper thoát → app kiểm tra → hoán đổi (như S01) ◄────────┘
```

| Quyết định | Lý do |
| --- | --- |
| Dùng crate `ntfs-reader` 0.6.0 (MIT hoặc Apache-2.0), không tự viết bộ phân tích MFT | Tự viết dễ sai (fixup, danh sách thuộc tính, runlist). Crate có `MftScan` (RAM khoảng vài MiB thay vì 1 KiB mỗi tệp), `FileId`, tên hardlink, và đọc được ảnh NTFS phẳng nên test không cần Admin |
| Chỉ dùng `MftScan`, không dùng `Mft::new` | `Mft::new` giữ cả MFT trong RAM, khoảng 1 GB cho 1 triệu tệp |
| Bọc crate sau `MftSource` mỏng | Thay được crate nếu người bảo trì ngừng. Rủi ro: crate do một người bảo trì |
| Helper cũng ghi DB, dùng lại writer của S01 | Không phải đẩy hàng triệu bản ghi qua IPC |
| Nâng quyền bằng `ShellExecuteExW` với `runas` (crate `windows`) | `std` không nâng quyền được. Mỗi lần quét có **một hộp thoại UAC**; helper thoát khi xong |
| Trao đổi bằng **tệp** trong thư mục dữ liệu, không dùng named pipe | Bớt dependency và bớt bề mặt tấn công |
| Helper **không nhận đường dẫn** từ tham số, tự suy từ `storage_core::data_dir()` | Chặn việc dùng helper để ghi tệp tùy ý bằng quyền Admin |
| `dir.id` = số bản ghi MFT (48 bit thấp) | S03 ánh xạ sự kiện USN sang thư mục không cần tra cứu |
| Hardlink: tên «chính» là cặp (bản ghi cha, tên) nhỏ nhất theo so sánh byte; các tên còn lại gắn cờ 16, loại khỏi cộng dồn | Tổng dung lượng đếm mỗi tệp vật lý một lần, kết quả xác định |
| Bỏ 24 bản ghi hệ thống đầu và tệp đã xóa | Không phải dữ liệu người dùng |

**Giới hạn đã biết:** `size` vẫn là kích thước logic của luồng dữ liệu mặc định, không phải dung lượng chiếm đĩa; luồng phụ (ADS) không tính; `System Volume Information` được tính như bình thường (chiếm dung lượng thật, có thể lớn).

## 6. Contract

### 6.1 Schema v2 (`user_version` 1 lên 2)

```
-- vol_<id>.db
ALTER TABLE dir   ADD COLUMN file_id INTEGER;    -- tham chiếu 64 bit (số bản ghi + số thứ tự)
ALTER TABLE entry ADD COLUMN file_id INTEGER;
ALTER TABLE entry ADD COLUMN nlink   INTEGER NOT NULL DEFAULT 1;
CREATE INDEX idx_entry_fileid ON entry(file_id) WHERE file_id IS NOT NULL;
-- global.db
ALTER TABLE volume ADD COLUMN serial TEXT;       -- số serial ổ
```

Bit `flags` mới: **16** = hardlink phụ. Các bit 1, 2, 4, 8 lấy từ thuộc tính tệp trong MFT như S01. Với nguồn MFT: `dir.id` = số bản ghi MFT, thư mục gốc là bản ghi 5 với `parent_id = 0`; `entry.id` vẫn tự tăng. `volume.backend` ghi `mft`, `fs_kind` ghi `ntfs`.

### 6.2 Giao thức helper (`docs/03-contracts/helper-protocol.md`)

```
elevated-helper scan --volume C: --volume-id 1 [--threads N]
```

Các tệp trong `<data_dir>/helper/` (đuôi `.tmp` để module `appdata` dọn được theo CR-001):

| Tệp | Ai ghi | Nội dung |
| --- | --- | --- |
| `progress-<id>.tmp` | helper | mỗi dòng một JSON: `phase` (`reading_mft`, `writing`, `rollup`), `files`, `dirs`, `bytes`, `elapsed_ms` |
| `cancel-<id>.tmp` | app | chỉ cần tồn tại; helper kiểm tra sau mỗi khối |
| `result-<id>.tmp` | helper | JSON: `schema`, `volume_key`, `files`, `dirs`, `bytes`, `errors`, `orphans`, `hardlink_secondary`, `started_at`, `finished_at`, `source` = `mft`, `crate_version` |

Đầu ra DB: `<data_dir>/vol_<id>.db.new`. **Mã thoát:** 0 xong; 2 tham số không hợp lệ; 3 ổ không đủ điều kiện; 4 không có quyền; 5 lỗi đọc MFT; 6 bị hủy; 7 lỗi ghi.

### 6.3 Tauri

`index_scan_start` thêm tham số `backend` (`auto`, `mft`, `traversal`; mặc định `auto`). Thêm lệnh `index_fast_scan_available(volume)` trả `{available, reason?}`. Sự kiện tiến độ giữ như S01, thêm trường `backend`.

### 6.4 Mã lỗi (`error-codes.md`)

| Mã | Ý nghĩa | Tự chuyển về quét thường |
| --- | --- | --- |
| E-HLP-001 | Người dùng từ chối UAC | Có |
| E-HLP-002 | Không tìm thấy helper cạnh app | Có |
| E-HLP-003 | Helper thoát với mã lỗi (kèm mã) | Có |
| E-HLP-004 | 30 giây không có tiến độ | Có |
| E-HLP-005 | Kiểm tra DB do helper tạo không đạt | Có |
| E-MFT-001 | Ổ không phải NTFS cố định | Có (không gọi helper) |
| E-MFT-002 | Không đọc được MFT (BitLocker khóa, từ chối truy cập, boot sector sai) | Có |
| E-MFT-003 | Dữ liệu không nhất quán: bản ghi mồ côi quá 1% số tệp, sau một lần thử lại | Có |

Người dùng bấm hủy: **không** tự chuyển về quét thường.

## 7. Hành vi

**Phía app:**

1. Kiểm tra điều kiện: hệ tệp NTFS và loại ổ cố định (cần API Windows qua crate `windows`). Không đạt: E-MFT-001, quét thường.
2. Hiện giải thích ngắn bằng tiếng Việt lần đầu: «Quét nhanh cần quyền quản trị để đọc bảng tệp của ổ. Windows sẽ hỏi xác nhận. MyOffice chỉ đọc, không thay đổi dữ liệu.»
3. Dọn tệp cờ và tiến độ cũ qua `appdata`; chạy helper bằng `runas`; chờ tiến trình; đọc tiến độ và đẩy lên giao diện (tối đa 10 lần mỗi giây).
4. Helper thoát 0: kiểm tra (`user_version = 2`, có thư mục gốc, tổng khớp `result`), rồi hoán đổi như S01, cập nhật `volume`.
5. Lỗi hoặc hủy: dọn `.new` qua `appdata`; chuyển về quét thường theo bảng 6.4; báo trên giao diện bằng tiếng Việt, không dùng mã lỗi trần.

**Phía helper:**

1. Kiểm tra tham số; tự suy `data_dir`; kiểm tra ổ NTFS cố định.
2. Mở ổ bằng đường dẫn thiết bị Win32 của ổ (đúng định dạng crate yêu cầu: không có dấu gạch ngược cuối, tra tài liệu crate để đặt đúng), duyệt bằng `MftScan` với `DefaultPathCache` có giới hạn bộ nhớ.
3. Với mỗi bản ghi: đọc tên (bỏ tên chỉ thuộc không gian DOS), cha, kích thước luồng mặc định, thời gian, thuộc tính; áp quy tắc hardlink; gửi qua kênh có giới hạn tới luồng ghi (lô 5000) như S01.
4. Bản ghi có cha không tìm thấy sau hai lần đọc: bỏ qua, đếm vào `orphans`.
5. Sau khi ghi: tính `depth` bằng truy vấn đệ quy, chạy cộng dồn của S01, `wal_checkpoint(TRUNCATE)`, ghi `result`, thoát 0.
6. Kiểm tra cờ hủy sau mỗi khối; thấy cờ thì dọn `.new` và thoát 6 trong tối đa 2 giây.

## 8. Lỗi và trường hợp biên

- BitLocker đang khóa hoặc từ chối truy cập: E-MFT-002.
- Ổ thay đổi trong lúc quét (ổ đang dùng): `MftScan` đọc MFT hai lần nên có thể lệch; vượt ngưỡng 1% bản ghi mồ côi thì thử lại một lần.
- Tên tiếng Việt có dấu, tên có ký tự ngoài mặt phẳng cơ bản (emoji), đường dẫn trên 260 ký tự: phải đúng.
- Tệp thưa hoặc nén: dùng kích thước logic.
- Junction hoặc symlink: gắn cờ 1; thư mục đích không bị duyệt qua liên kết.
- Hai ổ: quét tuần tự, mỗi lần một helper.
- App đóng giữa chừng: helper chạy nốt rồi thoát; `.new` mồ côi được dọn ở lần mở sau.
- Helper bị phần mềm diệt virus chặn: mã thoát lạ, E-HLP-003, quét thường.
- Người dùng chuẩn nhập mật khẩu Admin khác: helper ghi vào hồ sơ tài khoản kia, app không thấy kết quả, E-HLP-004. **Không hỗ trợ ở S02**, ghi vào báo cáo.

## 9. An toàn

- **Chỉ đọc** trên ổ người dùng. Helper không ghi, xóa, đổi tên tệp nào ngoài thư mục dữ liệu của chính app. Chỉ `appdata` được xóa, theo CR-001.
- **Bất biến 5:** app chính không bao giờ có token nâng quyền; nâng quyền chỉ ở tiến trình helper.
- **Chống lạm dụng helper bằng quyền Admin:** (a) không nhận tham số đường dẫn; (b) chỉ có một lệnh `scan`; (c) **không dùng `open_stream`** của crate (đọc nội dung tệp từ ổ thô, kể cả tệp bị khóa). Thêm `ntfs_reader::NtfsFile::open_stream` vào `disallowed-methods` trong `clippy.toml` để CI chặn.
- **Vị trí helper:** cùng thư mục với app. Nếu thư mục cài đặt người dùng ghi được thì kẻ khác có thể thay helper và hưởng quyền Admin. Ký số ở S09 sẽ xử lý; trước đó ghi vào danh sách rủi ro và khuyến nghị cài vào Program Files.
- Chưa ký số thì hộp thoại UAC ghi «nhà phát hành không xác định». Giao diện nói rõ điều này.
- Không yêu cầu hay lưu mật khẩu. Không ghi đường dẫn đầy đủ ở mức log `info`.

## 10. Hiệu năng (đề xuất, **cần đo**, chốt sau S00)

| Chỉ số | Mục tiêu đề xuất |
| --- | --- |
| Thời gian helper quét ổ C: lần đầu (không tính UAC) | Giảm ít nhất 5 lần so với kịch bản A của baseline |
| Tổng thời gian từ bấm đến Treemap, gồm UAC | Ghi nhận, báo cáo riêng |
| RAM đỉnh của helper với khoảng 1 triệu tệp | Dưới 300 MB |
| RAM app chính khi quét nhanh | Không cao hơn S01 |
| Hủy quét | Trong 2 giây |

## 11. Tiêu chí nghiệm thu

| Mã | Tiêu chí | Cách kiểm |
| --- | --- | --- |
| S02-AC-01 | App chính không bao giờ ở trạng thái nâng quyền; chỉ helper được nâng | Probe ghi trạng thái nâng quyền của cả hai tiến trình |
| S02-AC-02 | Từ chối UAC: E-HLP-001, tự chuyển quét thường, quét xong, index cũ không đổi | Thủ công trên máy thật + test mô phỏng bộ khởi chạy |
| S02-AC-03 | Ổ không NTFS hoặc không cố định: không gọi helper (E-MFT-001) | Unit test hàm kiểm tra |
| S02-AC-04 | Helper từ chối tham số lạ bằng mã 2; không có tham số đường dẫn | Unit test phân tích tham số |
| S02-AC-05 | `open_stream` bị `clippy` chặn | `cargo xtask check` + thử phá |
| S02-AC-06 | Từ ảnh NTFS phẳng cố định: index khớp manifest tuyệt đối (số tệp, thư mục, byte, cờ) | Test tích hợp, không cần Admin |
| S02-AC-07 | Hardlink: tổng gốc = tổng vật lý; tên phụ có cờ 16; `nlink` đúng | Test trên ảnh cố định |
| S02-AC-08 | Cờ reparse (1), hidden (4), system (8) đúng; cờ đám mây (2) kiểm trên máy có OneDrive | Ảnh cố định + thủ công, ghi kết quả |
| S02-AC-09 | Cộng dồn, `depth` và `path` đúng như S01-AC-04 (0 vi phạm) | Truy vấn đối chiếu |
| S02-AC-10 | Trên ổ C: thật so với `TraversalSource` ở một thư mục con ổn định: chênh tệp và byte tối đa 0,5%; mọi chênh lệch được phân loại | Chạy tay + báo cáo |
| S02-AC-11 | Hủy dừng helper trong 2 giây, dọn `.new`, index cũ nguyên | Thủ công trên máy thật |
| S02-AC-12 | Migration v1 lên v2 giữ nguyên dữ liệu; mở DB v1 không lỗi | Unit test |
| S02-AC-13 | Đạt hay không đạt mục 10 theo số đo bằng bộ S00 trên máy Bùi | Báo cáo + JSON + `bench-compare` |
| S02-AC-14 | Mọi lỗi nhóm «có chuyển» đều chuyển về quét thường; hủy thì không | Test mô phỏng lỗi |

Ngoài ra: `cargo xtask check` xanh; dependency đúng danh sách đã duyệt; app cũ vẫn build và chạy.

## 12. Kế hoạch test

- **Ảnh NTFS phẳng cố định** (vài MB) kèm manifest: có thư mục lồng nhau, tên có dấu, hardlink, junction, tệp ẩn và hệ thống, tên dài, tệp rỗng. Dựng bằng script trong `tools/fixtures/` (công cụ do Antigravity chọn, ví dụ `mkntfs` hoặc VHD rồi trích ảnh). Không dựng được thì ghi Spec Question và chạy phần này trên máy Bùi.
- **Test tích hợp** đọc ảnh bằng `MftSource` (không cần Admin, chạy được trên CI).
- **Test mô phỏng** trình khởi chạy helper và các lỗi trong bảng 6.4.
- **Thủ công trên máy thật** (Bùi chạy theo S00 mục 14): AC-01, 02, 08, 10, 11, 13.
- Test phá hủy chỉ trong sandbox; S02 vốn chỉ đọc.

## 13. Chuyển đổi và tương thích

- Index v1 mở được, thêm cột bằng `ALTER`, dòng cũ có `file_id` rỗng. S03 chỉ dùng index khi `volume.backend = mft`.
- Quét thường (S01) vẫn là đường dự phòng và vẫn dùng được độc lập.

## 14. Câu hỏi mở và việc cần Bùi quyết định

**Bùi quyết định (trước G3):**

1. **Duyệt hai dependency mới:** `ntfs-reader` 0.6.0 (bản ngày 01/10/2026, MIT hoặc Apache-2.0, một người bảo trì) và `windows` 0.62 (chỉ các tính năng tối thiểu: hệ tệp, shell). Nếu không duyệt, S02 phải tự viết bộ phân tích MFT, tốn công và dễ sai hơn nhiều.
2. **Chấp nhận mỗi lần «Quét nhanh» hiện một hộp thoại UAC** cho đến khi S03 quyết định có helper thường trú. Không chấp nhận thì để quét thường, S02 mất phần lớn giá trị.

**Câu hỏi mở (không chặn):**

1. `FileInfo.size` của crate tính thế nào (luồng mặc định hay tổng mọi luồng)? Antigravity kiểm ở S02-T02; mặc định dùng luồng không tên.
2. Crate có cung cấp dung lượng chiếm đĩa không? Chỉ ghi nhận cho bước sau.
3. `windows` 0.62 có nhân đôi với bản `windows` mà Tauri đang dùng không (kích thước tệp thực thi)? Kiểm bằng `cargo tree`, báo cáo.
4. Công cụ dựng ảnh NTFS cố định.

**Nguồn đã tra (11/11/2026):** [ntfs-reader 0.6.0 trên docs.rs](https://docs.rs/ntfs-reader/latest/ntfs_reader/), [README của crate](https://docs.rs/crate/ntfs-reader/latest/source/README.md): `MftScan`, `FileId`, hardlink, đọc ảnh phẳng, yêu cầu quyền Admin để mở ổ.

## 15. Nhiệm vụ con

- **S02-T01** Contract, ADR-004, giao thức helper, mã lỗi.
- **S02-T02** Thăm dò trên máy thật: `size`, tên hardlink, cờ thuộc tính, `cargo tree` của `windows`.
- **S02-T03** Dựng ảnh NTFS cố định và manifest.
- **S02-T04** Migration v2 và `MftSource` (chỉ Windows); test AC-06, 07, 08, 09, 12.
- **S02-T05** `elevated-helper`: tham số, tự suy thư mục, tệp tiến độ, cờ hủy, kết quả, mã thoát; test AC-04, 05.
- **S02-T06** Phía app: kiểm tra điều kiện, `runas`, theo dõi, kiểm tra kết quả, hoán đổi, chuyển dự phòng; test AC-03, 14.
- **S02-T07** Giao diện: nút Quét nhanh, lời giải thích, trạng thái.
- **S02-T08** Dừng chờ Bùi chạy kiểm thử thật (AC-01, 02, 10, 11) và đo (AC-13).
- **S02-T09** Báo cáo, session log, cập nhật STATE.

## 16. Prompt giao Antigravity (dùng sau khi spec đóng băng)

```
VAI TRÒ: Người thực thi dự án MyOffice OmniCleaner, bước S02 (chế độ ĐẦY ĐỦ).
Làm đúng spec S02-v1 đã đóng băng, không tự sửa, không làm ngoài phạm vi.

NẠP NGỮ CẢNH (theo thứ tự): AGENTS.md, docs/00-charter.md, docs/STATE.md,
docs/07-conventions.md, docs/glossary.md, docs/05-reports/B0-survey.md,
docs/05-reports/S01-report.md, docs/05-reports/S00-baseline-*.md,
spec S02, ADR-002, ADR-003, ADR-004.

QUY TRÌNH:
1. Chạy cargo xtask check, báo kết quả. Viết 10 dòng hiểu biết, DỪNG chờ xác nhận.
2. Lập plan (nêu rõ dependency sẽ thêm và tính năng bật của crate windows).
   DỪNG chờ duyệt G3.
3. Làm T01 đến T07. Test cho từng S02-AC trước hoặc cùng lúc. Commit S02/Tnn: mô tả.
4. Dừng ở T08 chờ tôi chạy kiểm thử thật trên PC, rồi làm T09.
5. Mơ hồ, mâu thuẫn, không khả thi: DỪNG, ghi Spec Question kèm bằng chứng.

CẤM: chạy app chính bằng quyền Admin; để helper nhận đường dẫn từ tham số;
dùng open_stream; ghi/xóa/đổi tên tệp ngoài thư mục dữ liệu; thêm dependency
ngoài danh sách đã duyệt; dùng named pipe; báo xong khi còn tiêu chí chưa đạt.
```
