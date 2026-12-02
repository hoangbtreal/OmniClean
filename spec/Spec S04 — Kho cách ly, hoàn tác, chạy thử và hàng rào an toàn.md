# Spec S04 — Kho cách ly, hoàn tác, chạy thử và hàng rào an toàn

Phiên bản 1 · Trạng thái: **Draft** · 11/11/2026 · Chế độ quy trình: **ĐẦY ĐỦ** (G1 đến G5, vì đụng dữ liệu người dùng)

**Vì sao làm S04 trước S03:** S03 phụ thuộc quyết định chưa chốt ở S02 (helper thường trú hay không), còn S04 chỉ cần S01 và là điều kiện bắt buộc trước mọi tính năng xóa (S05 đến S08). **Điều kiện đóng băng (G2):** B0, S00, S01 đã qua G5; `B0-survey.md` cho biết app hiện dùng cơ chế Thùng rác nào và màn Lịch sử & Khôi phục hiện có. **Quyết định ở mục 14 đã được Bùi duyệt ngày 12/11/2026 (chọn phương án A, Tự động).**

```
---
id: S04
version: 1
status: draft
depends_on: [B0, S00, S01]
mode: full
acceptance: [S04-AC-01, S04-AC-02, S04-AC-03, S04-AC-04, S04-AC-05, S04-AC-06, S04-AC-07, S04-AC-08, S04-AC-09, S04-AC-10, S04-AC-11, S04-AC-12, S04-AC-13, S04-AC-14]
files_allowed:
  - crates/storage-core/**
  - xtask/src/**
  - clippy.toml
  - Cargo.toml (gốc: chỉ thêm dependency đã duyệt ở G3)
  - docs/01-decisions/ADR-005-action-engine.md
  - docs/03-contracts/manifest-schema.md
  - docs/03-contracts/tauri-commands.md
  - docs/03-contracts/error-codes.md
  - docs/05-reports/S04-*
  - <tệp Thùng rác hiện có, điền từ B0-survey>
  - <tệp đăng ký lệnh Tauri, điền từ B0-survey>
  - <tệp màn Lịch sử & Khôi phục, điền từ B0-survey>
files_forbidden:
  - crates/elevated-helper/**
  - mọi tệp khác của code hiện có
invariants: [1, 2, 3, 4, 6, 7, 8]
---
```

## 2. Mục tiêu

Một **lớp hành động duy nhất** cho mọi thao tác xóa trong app: **chạy thử (dry-run) → người dùng duyệt → thực hiện có nhật ký ghi trước → hoàn tác được**, kèm **hàng rào** chặn thư mục hệ thống. Từ S05 trở đi, mọi chức năng dọn dẹp **chỉ được xóa qua lớp này**, không tự gọi hàm xóa.

## 3. Phạm vi

**Làm:** module `action` (gồm `guard`, `plan`, `quarantine`, `manifest`, `recycle`, `recover`); định dạng manifest; Kho cách ly (vault) trên từng ổ; kiểm tra Thùng rác bằng tệp thử (canary); hoàn tác; xóa vĩnh viễn trong kho có xác nhận; khôi phục sau sự cố; lệnh Tauri; thêm nguồn «Kho cách ly» vào màn Lịch sử & Khôi phục hiện có.

**Không làm:** viết lại màn Lịch sử (chỉ thêm nguồn dữ liệu); logic chọn tệp để xóa (S05, S06); xóa thẳng thư mục tái tạo được (S06 sẽ dùng ngoại lệ của charter, qua lớp này); thao tác chéo ổ; sao lưu dự phòng; tự dọn kho theo thời gian (mặc định tắt).

## 4. Phụ thuộc

S01 qua G5 (index để lấy kích thước, số tệp). Thông tin `nlink` (số liên kết cứng) lấy từ index S02 nếu có, nếu không thì hỏi trực tiếp hệ thống bằng crate `windows` (cùng quyết định dependency ở S02). Không có thì kế hoạch ghi `nlink_info = unknown` và không cam kết số byte giải phóng chính xác.

## 5. Thiết kế và quyết định (ghi vào ADR-005)

```
Chọn mục (S05, S06, giao diện) → plan() [dry-run + hàng rào] → người dùng xem
  → execute(plan_id, băm kế hoạch) → ghi manifest TRƯỚC → chuyển từng mục → cập nhật manifest
  → undo(lô)  hoặc  purge(lô, xác nhận)
```

| Quyết định | Lý do |
| --- | --- |
| Hai backend: **Thùng rác Windows** (nếu qua kiểm tra) và **Kho cách ly** của app; chính sách mặc định `auto` | Giữ lời hứa «Thùng rác thật» của app, nhưng không phó mặc Thùng rác (xem phát hiện bên dưới) |
| Kho cách ly nằm **cùng ổ**, chuyển bằng đổi tên (`rename`), không sao chép | Tức thì với cả thư mục lớn; giữ nguyên quyền, thuộc tính, luồng dữ liệu phụ; không bao giờ làm mất dữ liệu giữa chừng do sao chép dở |
| Không bao giờ xóa hay chuyển **chéo ổ** | Chéo ổ là sao chép rồi xóa, đúng chỗ dễ mất dữ liệu |
| **Ghi nhật ký (manifest) trước, chuyển sau** | Sập nguồn giữa chừng vẫn khôi phục được trạng thái |
| Kế hoạch gắn **băm** và hết hạn sau 10 phút; `execute` phải khớp băm | Giao diện không thể thực hiện thứ khác với thứ người dùng đã xem |
| Hàng rào kiểm tra **hai lần**: lúc lập kế hoạch và ngay trước khi chuyển từng mục | Tệp có thể đổi giữa hai thời điểm |
| Xóa vĩnh viễn chỉ ở `quarantine::purge`, chỉ cho tệp trong kho, cần xác nhận từng lô | Đúng bất biến 1 |
| Chuyển vào kho **không giải phóng dung lượng** cho đến khi purge | Kế hoạch báo hai con số riêng: `bytes_moved` và `bytes_reclaimable_on_purge` |
| Mọi thao tác Thùng rác chạy trên **một luồng chuyên dụng** | Crate `trash` cảnh báo hành vi không xác định nếu gọi từ nhiều luồng |

**Phát hiện từ tài liệu đã tra (11/11/2026), là lý do không phó mặc Thùng rác:** cờ `FOF_ALLOWUNDO` chỉ là khuyến nghị; tài liệu Microsoft nói `FOF_WANTNUKEWARNING` chỉ *gửi cảnh báo* khi tệp bị hủy hẳn. Nhiều báo cáo từ cộng đồng lập trình cho biết ở ổ không có Thùng rác (ổ mạng, ổ rời) hoặc mục quá lớn so với dung lượng Thùng rác, Windows có thể **xóa vĩnh viễn** khi chạy im lặng. Crate `trash` bản 5.2 trên Windows dùng `IFileOperation` với `FOF_NO_UI`, `FOF_ALLOWUNDO`, `FOF_WANTNUKEWARNING`. Tôi **chưa kiểm chứng trên máy thật** nên spec bắt buộc thăm dò ở T02 và dùng các lớp bảo vệ ở mục 7.

## 6. Contract

### 6.1 Manifest (`docs/03-contracts/manifest-schema.md`)

Mỗi lô có một tệp `manifest.json`, khóa dạng `snake_case`, phiên bản `schema = 1`.

| Nhóm | Trường | Ghi chú |
| --- | --- | --- |
| lô | `batch_id`, `created_at` (i64 giây UTC), `app_version`, `kind` (`user_delete`, `dedupe`, `devclean`, `other`), `volume_key`, `plan_hash`, `acl_hardened` (true/false) | `batch_id` dạng `YYYYMMDD-HHMMSS-<6 ký tự>`, sinh bằng băm blake3 của thời gian và PID, không thêm crate |
| lô | `state` | `open`, `complete`, `partially_restored`, `restored`, `purged` |
| lô | `totals` | `items`, `files`, `dirs`, `bytes_moved`, `bytes_reclaimable_on_purge` |
| `items[]` | `seq`, `original_path`, `is_dir`, `backend` (`vault`, `recycle`) |  |
| `items[]` | `store_name` (tên trong kho hoặc mã nhận diện trong Thùng rác), `bin_deleted_at` |  |
| `items[]` | `size_bytes`, `file_count`, `modified_at`, `attrs`, `nlink_info` (`exact`, `unknown`) |  |
| `items[]` | `status` | `planned`, `moved`, `failed`, `restored`, `purged`, `unverified` |
| `items[]` | `error_code` | khi `failed` hoặc `unverified` |

Manifest được ghi nguyên tử: ghi `manifest.json.tmp` rồi đổi tên đè.

### 6.2 Bố cục kho

`<ổ>:/$MyOffice.Quarantine/<batch_id>/<seq>-<8 ký tự băm của đường dẫn gốc>` và `manifest.json` cạnh đó. Thư mục gốc kho đặt thuộc tính ẩn và hệ thống. Tên gốc không dùng làm tên trong kho (tránh trùng tên và đường dẫn dài).

**Quyền truy cập:** thư mục gốc kho phải hạn chế chỉ cho người dùng hiện tại, SYSTEM và nhóm Administrators, tắt kế thừa. Dùng `icacls` với **SID chuẩn** (`*S-1-5-18`, `*S-1-5-32-544`) để không phụ thuộc ngôn ngữ Windows. Lỗi thì vẫn tạo kho nhưng ghi `acl_hardened = false` và giao diện cảnh báo (người dùng khác trên cùng máy có thể đọc kho).

**Không tạo được kho ở gốc ổ** (E-QUA-002): riêng ổ chứa thư mục dữ liệu người dùng, dùng `%LOCALAPPDATA%/MyOffice/vault` nếu **cùng ổ**; ổ khác thì từ chối mục đó, không sao chép.

### 6.3 API Rust (`storage-core`)

```
pub fn plan(req: PlanRequest) -> Result<Plan, ActionError>;            // dry-run, không đổi gì trên đĩa
pub fn execute(plan_id: &str, plan_hash: &str, confirm: Confirm, cancel: &CancelToken,
               on_progress: &dyn Fn(Progress)) -> Result<BatchSummary, ActionError>;
pub fn undo(batch_id: &str, item_seqs: Option<&[u32]>) -> Result<UndoSummary, ActionError>;
pub fn list_batches(volume_key: Option<&str>) -> Result<Vec<BatchInfo>, ActionError>;
pub fn purge(batch_id: &str, confirm: Confirm) -> Result<PurgeSummary, ActionError>;
pub fn recover() -> Result<RecoverReport, ActionError>;                  // gọi khi khởi động
```

`Plan` gồm: `plan_id`, `plan_hash`, `expires_at`, danh sách mục kèm `backend` dự kiến, `bytes_moved`, `bytes_reclaimable_on_purge`, `files`, `dirs`, `warnings[]` (mức `info`, `confirm`), `blocked[]` (mục bị chặn kèm lý do tiếng Việt).

### 6.4 Lệnh Tauri và sự kiện

| Lệnh | Tham số | Trả về |
| --- | --- | --- |
| `action_plan` | `kind`, `paths[]`, `policy?` | `Plan` |
| `action_execute` | `plan_id`, `plan_hash`, `confirm` | `BatchSummary` |
| `action_undo` | `batch_id`, `item_seqs?` | `UndoSummary` |
| `action_list_batches` | `volume?` | danh sách lô |
| `action_purge` | `batch_id`, `confirm` | `PurgeSummary` |

Sự kiện `action://progress` (tối đa 10 lần mỗi giây): `{batch_id, done, total, bytes_moved}`.

### 6.5 Mã lỗi

| Mã | Ý nghĩa |
| --- | --- |
| E-QUA-001 | Mục bị hàng rào chặn |
| E-QUA-002 | Không tạo được kho trên ổ này |
| E-QUA-003 | Mục thay đổi từ lúc lập kế hoạch (kích thước, thời gian sửa, định danh) |
| E-QUA-004 | Băm kế hoạch không khớp |
| E-QUA-005 | Kế hoạch hết hạn hoặc không tồn tại |
| E-QUA-006 | `purge` bị từ chối: đường dẫn ngoài kho hoặc thiếu xác nhận |
| E-QUA-007 | Đích hoàn tác bị chiếm (đã khôi phục với tên khác) |
| E-QUA-008 | Tệp đang bị khóa |
| E-QUA-009 | Không xác nhận được mục đã vào Thùng rác (`unverified`) |
| E-QUA-010 | Thao tác chéo ổ bị từ chối |

## 7. Hành vi

### 7.1 Hàng rào (`guard`)

Chuẩn hóa đường dẫn bằng `canonicalize`, bỏ tiền tố verbatim, so **theo từng thành phần đường dẫn, không so tiền tố chuỗi** (để `Windows2` không bị chặn nhầm vì giống `Windows`), không phân biệt hoa thường. Kiểm tra **cả đường dẫn gốc lẫn đường dẫn đã chuẩn hóa**.

**Chặn tuyệt đối** (không có cách mở trong S04): thư mục Windows hệ thống và mọi thứ trong đó; `Program Files` và `Program Files (x86)`; `$Recycle.Bin`; `System Volume Information`; `bootmgr`, `BOOTNXT`, `pagefile.sys`, `hiberfil.sys`, `swapfile.sys`; gốc ổ; Kho cách ly; thư mục dữ liệu của app; chính các thư mục hồ sơ mặc định (Documents, Desktop, Pictures...; nội dung bên trong thì được phép); mục có bit 1 (reparse point) hoặc bit 2 (tệp giữ chỗ đám mây).

**Cảnh báo cần xác nhận mức cao hơn:** mục nằm trong thư mục OneDrive (nhận diện qua biến môi trường `OneDrive`, `OneDriveConsumer`, `OneDriveCommercial`): xóa có thể đồng bộ lên đám mây (`cloud_sync`); mục ẩn hoặc hệ thống; mục có liên kết cứng nằm ngoài kế hoạch (xóa không giải phóng dung lượng).

### 7.2 Lập kế hoạch (`plan`)

Không ghi gì lên đĩa người dùng. Lấy kích thước và số tệp từ index (S01) nếu mới, nếu không thì đo trực tiếp. Chọn backend cho từng mục theo 7.3. Ghi `blocked` và `warnings`. Tính `plan_hash` (blake3 của nội dung kế hoạch đã chuẩn hóa), `expires_at` = 10 phút sau.

### 7.3 Chọn backend (chính sách `auto`)

Một mục đi **Thùng rác** chỉ khi đồng thời: (1) ổ cố định; (2) **canary** của ổ đó đạt trong phiên này; (3) tổng kích thước mục không vượt `recycle_cap_bytes` (mặc định **512 MiB, cần đo**); (4) người dùng không chọn `vault`. Còn lại đi **Kho cách ly**.

**Canary:** tạo một tệp 1 byte trong kho của ổ, gửi bằng đúng đường gọi Thùng rác như mục thật, xác minh nó xuất hiện trong danh sách Thùng rác (khớp đường dẫn gốc), rồi dọn chính tệp canary đó. Đạt thì ghi nhớ cho ổ trong phiên; không đạt hoặc quá 10 giây thì ổ đó chỉ dùng kho. Canary phát hiện ổ không có Thùng rác và tùy chọn «không chuyển tệp vào Thùng rác» (nếu có), nhưng **không** phát hiện giới hạn kích thước, vì thế mới có `recycle_cap_bytes`.

**Xác minh sau:** sau mỗi lô qua Thùng rác, liệt kê Thùng rác một lần và đối chiếu từng mục. Mục không thấy: `status = unverified`, mã E-QUA-009, giao diện báo rõ.

### 7.4 Thực hiện (`execute`)

1. Kiểm tra `plan_id`, băm, hạn dùng, `confirm`.
2. Tạo thư mục lô, **ghi manifest** với mọi mục `planned` (đồng bộ xuống đĩa).
3. Với mỗi mục: kiểm tra hàng rào lần hai và so kích thước, thời gian sửa với kế hoạch (khác thì `failed`, E-QUA-003); chuyển; cập nhật `status`. Lỗi một mục không dừng lô.
4. Kiểm tra cờ hủy sau mỗi mục. Xong: cập nhật `state` và `totals`.

### 7.5 Hoàn tác (`undo`)

Vault: đổi tên về đường dẫn gốc. Thùng rác: khôi phục qua cơ chế khôi phục của Thùng rác. Đích bị chiếm: khôi phục với hậu tố tên (ví dụ «tên (khôi phục)»), **không ghi đè bao giờ**, báo E-QUA-007. Thiếu thư mục cha thì tạo lại. Sau khi khôi phục so lại kích thước và thời gian sửa với manifest.

### 7.6 Xóa vĩnh viễn (`purge`)

Chỉ cho mục `moved` ở kho. Cần `confirm` do giao diện lấy từ người dùng sau khi hiện số byte sẽ giải phóng. Đường dẫn phải nằm trong kho (E-QUA-006). Đây là nơi duy nhất ngoài `appdata` được gọi hàm xóa của `std::fs`. Mặc định **không tự dọn theo thời gian**; khi kho vượt ngưỡng cấu hình thì giao diện nhắc.

### 7.7 Khôi phục sau sự cố (`recover`)

Gọi khi app khởi động. Với mỗi lô `open`: mục `planned` mà gốc còn và kho không có thì `failed` (bị gián đoạn); gốc mất và kho có thì `moved`; cả hai cùng có thì giữ nguyên và báo xung đột. Không tự xóa gì.

## 8. Lỗi và trường hợp biên

- Tệp đang bị khóa: đổi tên thất bại, mục `failed` (E-QUA-008), lô tiếp tục, không thử lại vô hạn.
- Thư mục chứa tệp khóa: đổi tên cả thư mục thất bại, cả mục `failed`; không chuyển dở.
- Đường dẫn trên 260 ký tự, tên có dấu tiếng Việt, tên có ký tự ngoài mặt phẳng cơ bản: phải đúng.
- Hết dung lượng khi ghi manifest: không bắt đầu chuyển; báo lỗi.
- Ổ chỉ đọc, ổ rời không có quyền: E-QUA-002, từ chối mục.
- App đóng giữa lô: `recover()` ở lần mở sau.
- Hai lô chạy đồng thời trên cùng ổ: tuần tự hóa bằng khóa.
- Mục trong kế hoạch bị người dùng xóa/đổi tên bên ngoài: E-QUA-003.
- Thùng rác chặn bằng hộp thoại cảnh báo (do cờ `FOF_WANTNUKEWARNING`): luồng chuyên dụng có thời hạn 30 giây; hết hạn coi là không đạt, chuyển sang kho.

## 9. An toàn

- Đây là chức năng nguy hiểm nhất của sản phẩm; **hàng rào và `purge` là hai điểm duy nhất được quyền hủy dữ liệu**.
- Bất biến 1 và 2: mọi xóa đều qua `plan` và hoàn tác được, trừ `purge` có xác nhận.
- Hàm xóa của `std::fs` chỉ được gọi trong `quarantine::purge` và `appdata` (CR-001). `clippy.toml` giữ nguyên và CI chặn nơi khác.
- Test phá hủy chỉ trong thư mục sandbox tạm; test trên ổ ảo (VHD) làm thủ công trên máy Bùi.
- Giao diện bắt buộc hiện kế hoạch (số tệp, byte, cảnh báo) trước khi bấm xác nhận; không có nút «xóa luôn» bỏ qua kế hoạch.
- Log mức `info` không ghi đường dẫn đầy đủ.

## 10. Hiệu năng (đề xuất, **cần đo**)

| Chỉ số | Mục tiêu đề xuất |
| --- | --- |
| `plan` cho 10.000 mục (có index) | Dưới 3 giây |
| `execute` 10.000 mục vào kho | Ghi nhận; không có mốc cứng trước khi đo |
| `undo` một lô 10.000 mục | Ghi nhận |
| `recover()` với 1.000 lô | Dưới 2 giây |
| RAM | Không tăng theo số tệp trong mục (chỉ tăng theo số mục) |

## 11. Tiêu chí nghiệm thu

| Mã | Tiêu chí | Cách kiểm |
| --- | --- | --- |
| S04-AC-01 | Hàng rào chặn đúng bộ đường dẫn mẫu (Windows, Program Files, gốc ổ, `$Recycle.Bin`, `System Volume Information`, tệp khởi động, kho, thư mục dữ liệu app, chuẩn hóa `..`, tên ngắn 8.3, tiền tố verbatim, khác hoa thường) và **không chặn nhầm** `Windows2` | Unit test |
| S04-AC-02 | `plan` không đổi gì trên đĩa (băm cây trước và sau bằng nhau) | Test tích hợp |
| S04-AC-03 | Số tệp và byte trong kế hoạch khớp cây mẫu (nguồn đối chiếu độc lập); hardlink nằm ngoài kế hoạch bị loại khỏi `bytes_reclaimable_on_purge` | Test tích hợp |
| S04-AC-04 | `execute` từ chối băm sai (E-QUA-004), kế hoạch hết hạn hoặc lạ (E-QUA-005), thiếu `confirm` | Unit test |
| S04-AC-05 | Chuyển cây mẫu vào kho rồi `undo`: băm cây sau bằng băm cây gốc, gồm thuộc tính và thời gian sửa | Test tích hợp |
| S04-AC-06 | Giả lập chết tiến trình tại **từng điểm** của `execute`: `recover()` đưa về trạng thái đúng, không mất tệp nào | Fault injection |
| S04-AC-07 | `undo` khi đích bị chiếm: không ghi đè, đổi tên có hậu tố, báo E-QUA-007; thiếu thư mục cha được tạo lại | Test tích hợp |
| S04-AC-08 | Tệp bị khóa: mục `failed`, lô tiếp tục, không treo | Test tích hợp |
| S04-AC-09 | `purge` cần xác nhận; từ chối đường dẫn ngoài kho (E-QUA-006); sau `purge` dung lượng trống tăng khớp `bytes_reclaimable_on_purge` sai số tối đa 1% (ổ ảo sandbox) | Test + thủ công |
| S04-AC-10 | Hàm xóa chỉ gọi được trong `quarantine::purge` và `appdata`; thử phá ở nơi khác làm `cargo xtask check` đỏ | Thử phá |
| S04-AC-11 | Canary đạt hoặc không đạt đúng; ổ không có Thùng rác và mục vượt `recycle_cap_bytes` tự đi kho; xác minh sau báo `unverified` đúng | Thăm dò T02 + test mô phỏng |
| S04-AC-12 | Mục có bit 2 bị bỏ qua; mục trong thư mục OneDrive có cảnh báo `cloud_sync` và đòi xác nhận cao hơn | Thủ công trên máy có OneDrive |
| S04-AC-13 | Màn Lịch sử & Khôi phục hiện lô kho cách ly và khôi phục được; chức năng cũ không đổi; app cũ build và chạy | Thủ công + test build |
| S04-AC-14 | Kho tạo với quyền hạn chế, hoặc `acl_hardened = false` kèm cảnh báo hiển thị | Test + thủ công |

Ngoài ra: `cargo xtask check` xanh; dependency đúng danh sách đã duyệt.

## 12. Kế hoạch test

- **Sandbox** thư mục tạm và bộ cây mẫu từ `fixture-gen` (S01), thêm nhánh có hardlink và tệp khóa.
- **Fault injection:** một điểm hỏng đặt ở trước mỗi bước của `execute` (sau ghi manifest, sau mỗi lần chuyển, sau cập nhật trạng thái); chạy lặp qua mọi điểm.
- **Thăm dò T02 trên máy Bùi:** ổ ảo (VHD) nhỏ đã định dạng NTFS với Thùng rác giới hạn nhỏ, để xem hành vi thật khi mục vượt giới hạn và khi ổ không có Thùng rác; ghi kết quả vào `S04-probe.md` và điều chỉnh `recycle_cap_bytes`.
- Thủ công trên máy thật: AC-09 (phần ổ ảo), 11, 12, 13, 14.

## 13. Chuyển đổi và tương thích

- Lịch sử và Thùng rác hiện có **không bị đụng**; S04 chỉ thêm nguồn dữ liệu mới.
- Manifest `schema = 1`; thay đổi sau này tăng số phiên bản và có bước nâng cấp rõ ràng.
- Kho cách ly là dữ liệu của người dùng: gỡ app **không** tự xóa kho; trình gỡ cài đặt hỏi riêng.

## 14. Câu hỏi mở và việc cần Bùi quyết định

**Bùi đã duyệt (12/11/2026):** chính sách mặc định khi xóa: **(A) Tự động** (Thùng rác nếu qua kiểm tra, không thì Kho cách ly; **khuyến nghị**, giữ lời hứa «Thùng rác thật» của app) hay **(B) luôn Kho cách ly** (đảm bảo hoàn tác hơn, nhưng mục đã dọn không hiện trong Thùng rác của Windows). Dependency: dùng chung quyết định của S02 cho crate `windows`; chỉ thêm crate `trash` nếu app chưa có cơ chế Thùng rác (xem B0-survey), duyệt ở G3.

**Câu hỏi mở (không chặn):**

1. Thùng rác hành xử thế nào trên máy này với mục vượt giới hạn và ổ không có Thùng rác (thăm dò T02)?
2. App hiện dùng thư viện nào cho Thùng rác (B0-survey)? Nếu là `trash`, lưu ý crate này kéo bản `windows` 0.56, khác bản của `ntfs-reader`, nên có thể có hai bản `windows` trong tệp thực thi.
3. Dùng `icacls` hay API bảo mật trực tiếp để đặt quyền kho; mặc định spec chọn `icacls` vì không thêm dependency.
4. Có ổ nào không cho tạo thư mục ở gốc (máy doanh nghiệp)?

**Nguồn đã tra (11/11/2026):** [SHFileOperationW](https://learn.microsoft.com/windows/win32/api/shellapi/nf-shellapi-shfileoperationw), [IFileOperation::SetOperationFlags](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifileoperation-setoperationflags), [crate trash 5.2.5](https://docs.rs/crate/trash/latest/source/src/windows.rs) (cờ `FOF_NO_UI`, `FOF_ALLOWUNDO`, `FOF_WANTNUKEWARNING`; có `os_limited::list`, `restore_all`, `purge_all`).

## 15. Nhiệm vụ con

- **S04-T01** Contract, ADR-005, manifest, mã lỗi.
- **S04-T02** Thăm dò Thùng rác trên máy thật (ổ ảo, giới hạn nhỏ, ổ không có Thùng rác); ghi `S04-probe.md`.
- **S04-T03** Module `guard` + bộ test đường dẫn (AC-01).
- **S04-T04** `manifest`, `plan`, kho, `execute` có ghi trước (AC-02 đến 06, 08).
- **S04-T05** `undo`, `purge`, `recover` (AC-07, 09, 10).
- **S04-T06** Backend Thùng rác: luồng chuyên dụng, canary, xác minh sau (AC-11).
- **S04-T07** Quyền kho và thuộc tính ẩn (AC-14).
- **S04-T08** Lệnh Tauri và nguồn «Kho cách ly» trong màn Lịch sử (AC-13); cảnh báo OneDrive (AC-12).
- **S04-T09** Dừng chờ Bùi chạy thủ công các mục AC cần máy thật.
- **S04-T10** Báo cáo, session log, cập nhật STATE.

## 16. Prompt giao Antigravity (dùng sau khi spec đóng băng)

```
VAI TRÒ: Người thực thi dự án MyOffice OmniCleaner, bước S04 (chế độ ĐẦY ĐỦ).
Làm đúng spec S04-v1 đã đóng băng, không tự sửa, không làm ngoài phạm vi.
Đây là chức năng nguy hiểm nhất: không đi đường tắt, không bỏ qua hàng rào.

NẠP NGỮ CẢNH (theo thứ tự): AGENTS.md, docs/00-charter.md, docs/STATE.md,
docs/07-conventions.md, docs/glossary.md, docs/05-reports/B0-survey.md,
docs/05-reports/S01-report.md, spec S04, ADR-003, ADR-005,
docs/06-changes/CR-001-appdata-cleanup.md.

QUY TRÌNH:
1. Chạy cargo xtask check, báo kết quả. Viết 10 dòng hiểu biết, DỪNG chờ xác nhận.
2. Lập plan (điền files_allowed từ B0-survey; nêu dependency sẽ thêm). DỪNG chờ duyệt G3.
3. Làm T01 đến T08. Viết test cho từng S04-AC trước hoặc cùng lúc. Commit S04/Tnn: mô tả.
4. T02 và T09 cần tôi chạy trên máy thật: DỪNG và nói rõ cần tôi làm gì.
5. Mơ hồ, mâu thuẫn, không khả thi: DỪNG, ghi Spec Question kèm bằng chứng.

CẤM: xóa/di chuyển/ghi tệp ngoài sandbox khi chạy test; gọi hàm xóa của std::fs
ngoài quarantine::purge và appdata; thao tác chéo ổ; ghi đè khi hoàn tác; để Thùng rác
chạy im lặng không có canary và xác minh sau; thêm dependency ngoài danh sách đã duyệt;
báo xong khi còn tiêu chí chưa đạt.
```
