# Spec S03 — Helper thường trú, USN Journal và cập nhật theo thay đổi

Phiên bản 1 · Trạng thái: **Draft** · 12/11/2026 · Chế độ quy trình: **ĐẦY ĐỦ** (CR-002 nâng S03 từ GỌN lên ĐẦY ĐỦ vì có tiến trình quyền cao thường trú)

**Điều kiện đóng băng (G2):** B0, S00, S01, S02 đã qua G5 và S02 đã gộp CR-003. **Không còn việc cần Bùi quyết định:** mô hình helper thường trú đã được duyệt ngày 12/11/2026.

```
---
id: S03
version: 1
status: draft
depends_on: [B0, S00, S01, S02]
mode: full
acceptance: [S03-AC-01, S03-AC-02, S03-AC-03, S03-AC-04, S03-AC-05, S03-AC-06, S03-AC-07, S03-AC-08, S03-AC-09, S03-AC-10, S03-AC-11, S03-AC-12, S03-AC-13, S03-AC-14, S03-AC-15, S03-AC-16]
files_allowed:
  - crates/elevated-helper/**
  - crates/storage-core/**
  - xtask/src/**
  - tools/fixtures/**
  - tools/bench/**
  - Cargo.toml (gốc: chỉ thêm tính năng của crate windows đã được duyệt)
  - docs/01-decisions/ADR-006-resident-helper.md
  - docs/03-contracts/helper-protocol.md
  - docs/03-contracts/db-schema.md
  - docs/03-contracts/tauri-commands.md
  - docs/03-contracts/error-codes.md
  - docs/06-changes/CR-002-s03-full-mode.md
  - docs/06-changes/CR-003-helper-pipe.md
  - docs/05-reports/S03-*
  - <tệp Tauri quản lý helper và đăng ký lệnh, điền từ B0-survey>
  - <tệp giao diện nút Làm mới nhanh, điền từ B0-survey>
files_forbidden:
  - mọi tệp khác của code hiện có
invariants: [3, 4, 5, 6, 7, 8]
---
```

## 2. Mục tiêu

Sau lần quét MFT đầu (S02), mỗi lần mở hoặc làm mới app chỉ **đọc phần thay đổi** từ USN Journal rồi áp vào index; Treemap cập nhật mà không quét lại. Helper chạy **thường trú trong phiên** (một hộp thoại UAC mỗi phiên) và nói chuyện với app qua named pipe có xác thực. Khi không dùng được nhật ký (bị ghi đè, đổi ID, chưa bật) thì tự quét lại bằng S02.

**Giá trị thật:** quét lại bằng MFT mất vài giây đến vài chục giây (cần đo), còn delta nhắm dưới 10 giây, thường dưới 2 giây. Vì vậy S03 là **tối ưu trải nghiệm, không phải điều kiện sống còn**. Nếu tiến độ chậm, có thể cắt S03 khỏi bản phát hành đầu mà không hỏng S04 đến S08.

## 3. Phạm vi

**Làm:** nâng helper lên chế độ thường trú; giao thức pipe có xác thực (thay trao đổi bằng tệp của S02); đọc USN Journal; con trỏ lưu cùng giao dịch với việc áp delta; module `delta` áp sự kiện vào index; tự quét lại khi cần; nút «Làm mới nhanh» và trạng thái helper trên giao diện.

**Không làm:** Windows service; theo dõi nền khi app đóng; theo dõi liên tục (chỉ làm mới theo thời điểm, mục 5); delta cho ổ không NTFS hoặc không có nhật ký (quét lại); delta chính xác cho hardlink (quét lại); luồng dữ liệu phụ (ADS); bất kỳ việc ghi tệp nào từ helper; tự tạo nhật ký USN.

## 4. Phụ thuộc

S02 qua G5 (helper, `MftSource`, schema v2). Helper phải gửi kèm **vị trí nhật ký đọc trước khi quét MFT** (CR-003). Không thêm crate mới; chỉ thêm tính năng của crate `windows` đã được duyệt ở S02 (pipe, bảo mật, tiến trình, mở tệp theo ID), liệt kê ở plan G3.

## 5. Thiết kế và quyết định (ghi vào ADR-006)

```
App (quyền thường, tạo pipe, GHI DB DUY NHẤT)  ◄── named pipe ──►  elevated-helper (thường trú, CHỈ ĐỌC)
  hello → scan | delta | status | cancel | shutdown                đọc MFT, USN Journal, hỏi thông tin tệp theo ID
  áp sự kiện vào vol_<id>.db trong MỘT giao dịch (kèm con trỏ USN)
```

| Quyết định | Lý do |
| --- | --- |
| Helper thường trú, chỉ khi người dùng chọn Quét nhanh; tự tắt khi app đóng hoặc nhàn rỗi 10 phút (đề xuất, cần đo) | Một UAC mỗi phiên; không để quyền cao tồn tại lâu hơn cần thiết |
| **App tạo pipe**, helper là phía kết nối | App kiểm soát được ai kết nối vào |
| Helper **không ghi tệp nào**; app là người ghi DB duy nhất | Chặn tấn công leo thang quyền qua symlink hoặc hardlink trong thư mục người dùng |
| Mọi truy vấn của helper theo **FileId**, không theo đường dẫn; không dùng `open_stream` | Không có lệnh nào để đọc nội dung hay đường dẫn tùy ý bằng quyền Admin |
| Gộp sự kiện **theo từng tệp**: mỗi FileId chỉ lấy trạng thái cuối (đã xóa hoặc thông tin hiện tại) | Áp lặp một lô cho cùng kết quả (idempotent), không phụ thuộc thứ tự sự kiện |
| Con trỏ USN nằm trong bảng `meta` của DB index, **cùng giao dịch** với delta | Chết tiến trình giữa chừng không mất, không lặp |
| Con trỏ đầu = vị trí nhật ký **trước** khi quét MFT | Thay đổi xảy ra trong lúc quét sẽ được phát lại ở delta đầu tiên |
| Sự kiện liên quan **hardlink** → đặt cờ `dirty_hardlinks` và quét lại toàn phần | Hardlink có nhiều tên mỗi tệp, áp từng sự kiện rất dễ sai; quét lại rẻ nhờ S02 |
| Lô lớn (hơn 200.000 bản ghi nhật ký hoặc hơn 5% số mục, cần đo) → quét lại | Quét MFT nhanh hơn áp hàng trăm nghìn sự kiện |
| Không tự tạo nhật ký khi ổ chưa bật | Đó là thay đổi cấu hình ổ, ngoài phạm vi chỉ-đọc |
| Làm mới khi mở app, khi người dùng bấm, và khi cửa sổ lấy lại tiêu điểm sau hơn 30 giây; không đọc liên tục | Đơn giản, không tốn pin, không giữ helper bận |

## 6. Contract

### 6.1 Schema v3 (`user_version` 2 lên 3)

```
-- vol_<id>.db
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
-- khóa dùng: usn_journal_id, usn_next, last_delta_at (i64 giây UTC),
--            dirty_hardlinks ('0' hoặc '1'), index_source ('mft' hoặc 'traversal')
```

`volume.cursor` ở `global.db` chỉ để hiển thị, không phải nguồn sự thật.

### 6.2 Giao thức pipe (`docs/03-contracts/helper-protocol.md`, mở rộng giao thức pipe của S02)

**Khung:** 4 byte độ dài (little-endian) rồi JSON UTF-8; tối đa 8 MiB; vượt mức hoặc JSON sai thì đóng kết nối. Trường `proto = 1`.

**Khởi chạy helper:** `elevated-helper serve --pipe <32 ký tự hex> --parent-pid <PID app>`. Helper kiểm tra tên pipe đúng 32 ký tự hex rồi tự ghép đường dẫn pipe; **không nhận đường dẫn tệp**.

| Lệnh app gửi | Helper trả |
| --- | --- |
| `hello {proto, app_pid}` | `ready {helper_version, proto}` |
| `scan {volume_key, volume_id}` | luồng `progress`, nhiều `records`, rồi `done {files, dirs, bytes, errors, orphans, journal_id, usn_start}` |
| `delta {volume_key, journal_id, usn_next}` | luồng `progress`, nhiều `events`, rồi `done {journal_id, usn_next, records_read, files_touched}` hoặc `error {code}` |
| `status` | `state {busy, idle_secs}` |
| `cancel` | dừng việc đang làm, `done {cancelled:true}` |
| `shutdown` | helper thoát |

**Bản ghi quét** (`records`): mảng các mảng theo vị trí `[kind, file_id, parent_id, name, size, created_at, modified_at, attrs, nlink, link_secondary]` (`kind` 0 thư mục, 1 tệp; thời gian i64 giây UTC; `link_secondary` theo luật hardlink của S02).

**Sự kiện delta** (`events`): `[op, file_id, parent_id, name, is_dir, size, created_at, modified_at, attrs, nlink]`; `op` 0 là xóa (chỉ cần `file_id`), 1 là tạo hoặc cập nhật theo trạng thái hiện tại.

### 6.3 Xác thực kết nối (bắt buộc)

1. App tạo pipe với cờ chỉ-một-thể-hiện-đầu (`FILE_FLAG_FIRST_PIPE_INSTANCE`, trùng tên thì thất bại), quyền truy cập **chỉ SID người dùng hiện tại**, từ chối truy cập từ xa, tên có hậu tố ngẫu nhiên 128 bit.
2. App kiểm tra PID phía kết nối **bằng PID helper vừa khởi chạy** và tệp thực thi của tiến trình đó **là helper cạnh app**.
3. Helper kiểm tra PID phía pipe server **bằng `--parent-pid`**.
4. Lệnh đầu tiên phải là `hello`; lệnh khác trước `hello` bị từ chối.

### 6.4 Tauri

`index_scan_start` (`backend = auto`) dùng helper thường trú. Thêm `index_refresh(volume)` trả `{mode: 'delta' | 'rescan', applied, duration_ms}` và sự kiện `index://refreshed`. `index_fast_scan_available` bổ sung `helper_state` (`off`, `starting`, `ready`, `idle_timeout`).

### 6.5 Mã lỗi

| Mã | Ý nghĩa | Xử lý |
| --- | --- | --- |
| E-USN-001 | Nhật ký chưa bật trên ổ | Quét lại bằng S02 mỗi lần làm mới |
| E-USN-002 | Con trỏ không còn hợp lệ (nhật ký bị ghi đè hoặc đổi ID) | Quét lại |
| E-USN-003 | Lô vượt ngưỡng | Quét lại |
| E-USN-004 | Có tệp mà cha không rõ (không nhất quán) | Rollback, quét lại |
| E-USN-005 | Sự kiện liên quan hardlink | Đặt `dirty_hardlinks`, quét lại |
| E-PIPE-001 | Xác thực kết nối thất bại | Đóng kết nối, báo lỗi, quét thường |
| E-PIPE-002 | Khung hoặc JSON không hợp lệ | Đóng kết nối |
| E-PIPE-003 | Helper không phản hồi trong 30 giây | Dừng helper, quét thường |
| E-HLP-006 | Helper tự tắt vì nhàn rỗi | Lần sau cần UAC mới |

## 7. Hành vi

### 7.1 Bắt đầu phiên helper

Lần đầu người dùng chọn Quét nhanh trong phiên: hiện lời giải thích (như S02), tạo pipe, chạy helper bằng `runas`, chờ kết nối, xác thực, `hello`. Từ chối UAC thì quét thường như S02.

### 7.2 Làm mới (`index_refresh`)

1. Đọc `meta`. Thiếu con trỏ (chưa có `usn_journal_id`) thì quét lại bằng S02.
2. Gửi `delta`. Helper mở nhật ký từ con trỏ đã lưu (kiểm tra bằng `JournalPosition`), đọc từng trang đến khi `caught_up`, gộp theo FileId các bản ghi có lý do đáng kể: tạo, xóa, đổi tên, di chuyển, thay đổi dữ liệu, đổi thuộc tính, đổi liên kết cứng, đổi reparse. Vượt ngưỡng thì báo E-USN-003 ngay.
3. Với mỗi FileId: nếu bản ghi cuối là xóa thì `op = 0`. Nếu không, hỏi trạng thái hiện tại bằng **mở theo ID** (`OpenFileById`) kèm thông tin tệp (kích thước, thuộc tính, số liên kết, thời gian). Mở thất bại vì không tồn tại thì coi là đã xóa. Tên và cha lấy từ bản ghi nhật ký mới nhất của tệp đó. **Không dùng `resolve_path` của crate** (mỗi mục một lần mở, quá tốn).
4. Helper gửi `events` theo lô, rồi `done` kèm `usn_next`.
5. App áp toàn bộ trong **một giao dịch** (7.3) cùng cập nhật `usn_next` và `last_delta_at`. Lỗi: rollback, giữ nguyên con trỏ; mã E-USN-002 đến 005 thì quét lại.
6. Giao diện báo bằng tiếng Việt: «Đã cập nhật n thay đổi» hoặc «Đã quét lại vì \<lý do>».

### 7.3 Áp sự kiện (module `delta`, nằm trong `storage-core`, **chạy được trên mọi nền tảng** để test không cần Windows)

- **Xóa:** tìm theo `file_id`. Tệp: trừ `own_*` của thư mục cha rồi `apply_size_delta`. Thư mục: trừ `total_*` khỏi chuỗi tổ tiên, xóa cả cây con.
- **Cập nhật tệp:** đã có thì đổi cha hoặc tên là di chuyển (trừ ở chỗ cũ, cộng ở chỗ mới), đổi kích thước là delta, cập nhật thời gian và cờ. Chưa có thì chèn và cộng.
- **Cập nhật thư mục:** đã có mà đổi cha hoặc tên là di chuyển cả cây con: cập nhật `parent_id`, `name`, `path` toàn cây con bằng thay tiền tố (**thoát các ký tự đặc biệt của LIKE**: `%`, `_`, `[`), `depth` theo chênh lệch, trừ tổng khỏi chuỗi tổ tiên cũ và cộng vào chuỗi mới. Chưa có thì chèn rỗng; các con đến bằng sự kiện riêng.
- **Thứ tự áp:** xóa trước, rồi thư mục theo thứ tự cha trước con, rồi tệp. Cha không có trong index lẫn trong lô: E-USN-004, rollback, quét lại.
- **Cờ:** tính lại từ `attrs`; tệp có bit 1 hoặc 2 không cộng dồn (như S01); bit 16 chỉ do quét đặt, delta không đặt.
- **Kiểm tra nhanh sau áp:** với mọi thư mục bị chạm và tổ tiên của chúng, `total = own + tổng con`. Sai thì rollback và quét lại.

### 7.4 Quét lại

Dùng `scan` qua pipe (S02) nếu helper còn sống, không thì quét thường (S01). Con trỏ mới lấy từ `done` của lần quét.

### 7.5 Nhàn rỗi và tắt

Helper đếm thời gian nhàn rỗi; 10 phút không có lệnh thì tự thoát (app đánh dấu `idle_timeout`). App đóng thì helper thoát trong 5 giây (theo dõi tiến trình cha). Nhận `shutdown` thì thoát ngay.

## 8. Lỗi và trường hợp biên

- Nhật ký tắt hoặc nhỏ khiến bị ghi đè nhanh: quét lại bằng S02, báo trong giao diện kèm gợi ý.
- Tệp bị xóa ngay sau khi nhật ký ghi: mở theo ID thất bại, coi là xóa.
- Thư mục di chuyển sâu hoặc cây con rất lớn (hàng trăm nghìn mục): chạy trong một giao dịch có thể lâu; vượt ngưỡng thì quét lại.
- Tên có `%`, `_`, `[`, dấu tiếng Việt, emoji: phải đúng.
- Hai lần làm mới đồng thời: tuần tự hóa bằng khóa theo ổ.
- App chết sau khi helper đọc nhưng trước khi áp: con trỏ chưa đổi nên lần sau đọc lại đúng đoạn đó.
- Ổ có thay đổi liên tục (đang tải tệp lớn): `caught_up` có thể không đạt ngay; đặt giới hạn thời gian mỗi lần (30 giây) và áp phần đã đọc.
- Người dùng đóng quyền: UAC bị từ chối giữa phiên (helper chết): lần làm mới sau báo `helper_state = off`, quét thường.

## 9. An toàn

Đây là tiến trình quyền cao tồn tại lâu nhất của sản phẩm, nên các điều sau là bắt buộc:

- **Chỉ đọc, không ghi tệp.** `cargo xtask check` dò crate `elevated-helper` và chặn mọi lời gọi tạo, ghi hay xóa tệp (ngoài việc đọc volume qua `ntfs-reader`) và chặn `open_stream`.
- **Tối thiểu hóa lệnh:** chỉ các lệnh ở 6.2; không lệnh nào nhận đường dẫn, không đọc nội dung tệp.
- **Xác thực kết nối** theo 6.3; kết nối không xác thực bị đóng ngay, ghi log (không ghi tên tệp).
- **Vòng đời ngắn:** nhàn rỗi 10 phút thì tắt; app đóng thì tắt.
- **Giới hạn kích thước** khung và tốc độ để một app lỗi không làm helper cạn bộ nhớ.
- **Kiểm tra `volume_key`:** chỉ nhận chữ ổ NTFS cố định, không nhận chuỗi tự do.
- **Chưa ký số:** ghi lại rủi ro thay thế helper cho đến S09 (giữ khuyến nghị cài vào Program Files).
- Bất biến 1: S03 không xóa gì; mọi xóa vẫn qua S04, sự kiện xóa do S04 gây ra sẽ được delta ghi nhận ở lần làm mới sau.

## 10. Hiệu năng (đề xuất, **cần đo**)

| Chỉ số | Mục tiêu đề xuất |
| --- | --- |
| Làm mới sau khoảng 24 giờ dùng bình thường | Dưới 10 giây |
| Làm mới khi không có thay đổi | Dưới 2 giây |
| Áp 10.000 sự kiện vào index | Dưới 5 giây |
| Bắt đầu phiên helper (không tính UAC) | Dưới 2 giây |
| RAM helper khi nhàn rỗi | Dưới 50 MB |
| CPU helper khi nhàn rỗi | Gần 0 |

S00 thêm kịch bản **F** (làm mới delta) để đo; thêm vào `run-bench.ps1`.

## 11. Tiêu chí nghiệm thu

| Mã | Tiêu chí | Cách kiểm |
| --- | --- | --- |
| S03-AC-01 | Pipe: tạo trùng tên thất bại; quyền chỉ SID người dùng hiện tại; tên ngẫu nhiên | Test + đọc lại descriptor |
| S03-AC-02 | Kết nối từ tiến trình không phải helper bị từ chối (E-PIPE-001); helper từ chối server không phải PID app | Test mô phỏng + thủ công |
| S03-AC-03 | Khung quá lớn, JSON sai, lệnh lạ, lệnh trước `hello`: đóng kết nối, không crash; fuzz ít nhất 100.000 đầu vào ngẫu nhiên không panic | Test (nền tảng chung) |
| S03-AC-04 | Helper thoát trong 5 giây sau khi app đóng, sau 10 phút nhàn rỗi, và khi nhận `shutdown`; không có tiến trình mồ côi sau 10 lần mở rồi đóng app liên tiếp | Thủ công trên máy thật |
| S03-AC-05 | Một hộp thoại UAC cho nhiều lần làm mới trong cùng phiên | Thủ công, đếm số lần |
| S03-AC-06 | Con trỏ và delta trong một giao dịch: giả lập chết tiến trình tại từng điểm; khởi động lại không mất, không lặp, kết quả bằng index dựng lại | Fault injection |
| S03-AC-07 | Áp sự kiện tổng hợp (tạo, xóa, đổi tên, di chuyển tệp; di chuyển thư mục có cây con; đổi kích thước) cho index **bằng hệt** index dựng lại từ trạng thái cuối | Test (nền tảng chung), so toàn bộ `dir`, `entry`, `total_*` |
| S03-AC-08 | Di chuyển thư mục: `path`, `depth` cây con và tổng hai chuỗi tổ tiên đúng; tên có `%`, `_`, `[`, tiếng Việt, emoji | Test |
| S03-AC-09 | Lô hỗn hợp (tạo thư mục rồi tạo tệp trong đó; xóa rồi tạo lại cùng tên); áp hai lần cùng một lô cho cùng kết quả; cha lạ thì E-USN-004 và rollback | Test |
| S03-AC-10 | Sự kiện liên quan hardlink đặt `dirty_hardlinks = 1` và quét lại, không áp sai | Test + thủ công |
| S03-AC-11 | Nhật ký chưa bật, bị ghi đè hoặc đổi ID: E-USN-001 hoặc 002, tự quét lại, thông báo tiếng Việt | Test mô phỏng + thủ công |
| S03-AC-12 | Lô vượt ngưỡng thì quét lại toàn phần; ngưỡng cấu hình được | Test |
| S03-AC-13 | Trên ổ VHD thử: chuỗi thao tác ngẫu nhiên (hạt giống cố định) rồi `index_refresh`: index **không khác** index quét MFT mới (so toàn bộ). VHD không có hoạt động nền | Script `delta-e2e`, thủ công trên máy Bùi |
| S03-AC-14 | Đạt hay không đạt mục 10 theo số đo bằng bộ S00 (kịch bản F) | Báo cáo + JSON + `bench-compare` |
| S03-AC-15 | Crate `elevated-helper` không chứa lời gọi ghi, tạo, xóa tệp hay `open_stream` | Kiểm tra trong `cargo xtask check` + thử phá |
| S03-AC-16 | Nút «Làm mới nhanh» và trạng thái helper hiển thị đúng; chức năng cũ không đổi; app cũ build và chạy | Thủ công + build |

Ngoài ra: `cargo xtask check` xanh; dependency và tính năng đúng danh sách đã duyệt.

## 12. Kế hoạch test

- **Nền tảng chung (chạy được trên CI, không cần Admin):** giao thức (khung, JSON, fuzz), module `delta` với sự kiện tổng hợp. **Chuẩn đối chiếu:** dựng index từ «trạng thái cuối» bằng đường quét S01 trên cùng cây, rồi so với index đã áp delta; khác biệt phải bằng 0.
- **Chỉ Windows và cần Admin:** đọc nhật ký thật. Ảnh NTFS phẳng của S02 **không** có nhật ký, nên phần này phải dùng ổ VHD thử, do script `delta-e2e` dựng và Bùi chạy bản có quyền cao. Nếu Antigravity không dựng được VHD tự động thì ghi Spec Question.
- **Fault injection** ở mọi điểm của luồng áp delta.
- Test phá hủy (nếu có) chỉ chạy trong thư mục hoặc ổ thử.

## 13. Chuyển đổi và tương thích

- DB v2 mở được; thêm bảng `meta` bằng migration, không mất dữ liệu.
- Index chưa có con trỏ thì mọi làm mới là quét lại. S02 ghi con trỏ ban đầu vào volume.cursor (JSON) và S03 chuyển sang bảng meta khi nâng schema lên v3.
- Index do quét thường (S01) có `index_source = traversal`: không dùng delta.

## 14. Câu hỏi mở (không câu nào chặn)

1. Tên trường chính xác của `UsnRecord` và `FileId` trong crate: Antigravity xác minh ở S03-T02.
2. Mở theo ID có đủ nhanh và đủ ổn định cho hàng chục nghìn mục không, hay đọc trực tiếp từng bản ghi MFT tốt hơn? Đo ở T02; mặc định dùng mở theo ID.
3. Nhật ký trên ổ C: của Bùi đang bật chưa, kích thước bao nhiêu, đủ phủ bao lâu? T02 chạy `fsutil usn queryjournal` bản có quyền cao và ghi lại.
4. Tính năng nào của crate `windows` cần để đặt quyền pipe qua chuỗi SDDL.

**Nguồn đã tra (12/11/2026):** [ntfs-reader 0.6.0 trên docs.rs](https://docs.rs/ntfs-reader/latest/ntfs_reader/): mục «Watching the journal» (`Journal`, `JournalOptions`, `JournalPosition`, `Reason`, `caught_up`), lưu ý nhật ký phải đang hoạt động, và nhật ký **cần ổ thật** (không đọc từ ảnh phẳng).

## 15. Nhiệm vụ con

- **S03-T01** CR-002, CR-003, ADR-006, giao thức, mã lỗi, schema v3.
- **S03-T02** Thăm dò trên máy thật: trường `UsnRecord` và `FileId`, tốc độ mở theo ID, thông tin nhật ký trên C:, quyền pipe.
- **S03-T03** Module giao thức (khung, JSON, kiểm tra) và test fuzz (AC-03).
- **S03-T04** Module `delta`, schema v3, test tổng hợp (AC-06 đến 09, 12).
- **S03-T05** Helper: chế độ `serve`, pipe client, `hello`, `scan` (CR-003), `delta`, nhàn rỗi và thoát (AC-04, 15).
- **S03-T06** App: pipe server, xác thực, vòng đời helper, `index_refresh`, quy tắc quét lại (AC-01, 02, 10, 11).
- **S03-T07** Giao diện: «Làm mới nhanh», trạng thái helper, «Cập nhật lần cuối» (AC-16).
- **S03-T08** `xtask delta-e2e` (VHD) và kịch bản F cho bộ S00.
- **S03-T09** Dừng chờ Bùi chạy thử thật (AC-04, 05, 13, 14).
- **S03-T10** Báo cáo, session log, cập nhật STATE.

## 16. Prompt giao Antigravity (dùng sau khi spec đóng băng)

```
VAI TRÒ: Người thực thi dự án MyOffice OmniCleaner, bước S03 (chế độ ĐẦY ĐỦ).
Làm đúng spec S03-v1 đã đóng băng, không tự sửa, không làm ngoài phạm vi.
Đây là tiến trình quyền cao thường trú: không đi đường tắt về xác thực và về việc không ghi tệp.

NẠP NGỮ CẢNH (theo thứ tự): AGENTS.md, docs/00-charter.md, docs/STATE.md,
docs/07-conventions.md, docs/glossary.md, docs/05-reports/B0-survey.md,
docs/05-reports/S02-report.md, spec S03, ADR-004, ADR-006, docs/06-changes/CR-002, CR-003.

QUY TRÌNH:
1. Chạy cargo xtask check, báo kết quả. Viết 10 dòng hiểu biết, DỪNG chờ xác nhận.
2. Lập plan (nêu rõ tính năng crate windows sẽ bật). DỪNG chờ duyệt G3.
3. Làm T01 đến T08. Viết test cho từng S03-AC trước hoặc cùng lúc. Commit S03/Tnn: mô tả.
4. T02 và T09 cần tôi chạy trên máy thật: DỪNG và nói rõ cần tôi làm gì.
5. Mơ hồ, mâu thuẫn, không khả thi: DỪNG, ghi Spec Question kèm bằng chứng.

CẤM: để helper ghi, tạo hoặc xóa tệp; dùng open_stream; nhận đường dẫn tệp trong lệnh pipe;
bỏ qua một bước xác thực ở mục 6.3; tự tạo nhật ký USN; thêm crate ngoài danh sách đã duyệt;
báo xong khi còn tiêu chí chưa đạt.
```
