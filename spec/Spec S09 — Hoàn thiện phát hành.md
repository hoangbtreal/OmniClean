# Spec S09 — Hoàn thiện phát hành

Phiên bản 1 · Trạng thái: **Draft** · 19/11/2026 · Chế độ quy trình: **ĐẦY ĐỦ** (G1 đến G5, vì sửa cổng tin cậy của helper quyền cao và quy trình phát hành)

**Điều kiện đóng băng (G2):** B0 đến S08 và S05b đã qua G5 (hoặc đã chốt bỏ khỏi bản phát hành đầu); `B0-survey.md` cho biết cách app đang đóng gói và repo đang nằm ở đâu. **Cần Bùi quyết định một việc** ở mục 14 (đường ký số), liên quan tiền và danh tính pháp lý; spec vẫn viết được vì bước ký số có thể bật tắt.

```
---
id: S09
version: 1
status: draft
depends_on: [B0, S00, S01, S02, S03, S04, S05, S05b, S06, S07, S08]
mode: full
acceptance: [S09-AC-01, S09-AC-02, S09-AC-03, S09-AC-04, S09-AC-05, S09-AC-06, S09-AC-07, S09-AC-08, S09-AC-09, S09-AC-10, S09-AC-11, S09-AC-12, S09-AC-13, S09-AC-14]
files_allowed:
  - crates/storage-core/**
  - crates/elevated-helper/**
  - xtask/src/**
  - .github/workflows/**
  - tools/**
  - Cargo.toml (gốc)
  - <tệp cấu hình Tauri và đóng gói, điền từ B0-survey>
  - <tệp Tauri gọi helper (cổng tin cậy), điền từ B0-survey>
  - <tệp giao diện: cài đặt, cập nhật, chẩn đo, điền từ B0-survey>
  - docs/01-decisions/ADR-012-release.md
  - docs/03-contracts/rules-pack-schema.md
  - docs/03-contracts/error-codes.md
  - docs/05-reports/R-*
  - docs/CHANGELOG.md
  - THIRD-PARTY-NOTICES.md
files_forbidden:
  - mọi tệp khác của code hiện có
invariants: [1, 3, 5, 7, 8]
---
```

## 2. Mục tiêu

Biến các tính năng đã làm thành một bản **cài được, cập nhật được, đáng tin và kiểm thử được**: đóng gói, cổng tin cậy cho helper quyền cao, ký số, tự cập nhật, cập nhật bảng luật, nâng cấp dữ liệu, ma trận test, kiểm tra bảo mật và quy trình phát hành có người duyệt.

## 3. Phạm vi

**Làm:** installer cài cho toàn máy; **cổng tin cậy helper**; tích hợp ký số (bật tắt được); tự cập nhật có xác minh chữ ký; gói luật có chữ ký; nâng cấp và phát hiện hạ cấp dữ liệu; gói chẩn đo cục bộ; ma trận test; kiểm tra bảo mật và giấy phép; workflow phát hành; hướng dẫn gỡ cài đặt.

**Không làm:** Microsoft Store (gói MSIX hạn chế nâng quyền và đọc ổ thô, không hợp helper); telemetry gửi về máy chủ; Windows service; bản Linux, macOS hay NAS; cập nhật ép buộc hoặc ngầm.

## 4. Phụ thuộc

Tất cả bước trước. Dùng công cụ đã có của Tauri v2 (bundler NSIS hoặc MSI, plugin updater). Crate chỉ thêm nếu cần: `tauri-plugin-updater` (chính thức) và tính năng `windows` xác minh chữ ký (`WinVerifyTrust`). Công cụ ngoài repo (`cargo audit`, `cargo deny`) là công cụ phát triển, không phải dependency của app. Chốt danh sách ở G3.

## 5. Thiết kế và quyết định (ghi vào ADR-012)

| Quyết định | Lý do |
| --- | --- |
| **Chỉ cài cho toàn máy** (Program Files); không cung cấp bản cài theo người dùng | Thư mục cài đặt người dùng thường ghi được: kẻ khác có thể thay helper rồi hưởng quyền Admin (rủi ro đã ghi ở S02 và S03) |
| **Cổng tin cậy helper** trước mọi lần `runas`: (1) app và helper nằm dưới `%ProgramFiles%`; (2) **băm BLAKE3 của helper khớp băm nhúng vào app lúc biên dịch**; (3) nếu bản phát hành đã ký: chữ ký Authenticode của helper hợp lệ và cùng nhà phát hành với app | Không tin vào việc «đã ký» vì bản beta có thể chưa ký; vị trí và băm đủ chặn việc thay helper |
| Không đạt cổng: **tắt Quét nhanh (S02, S03) và Thu gọn WSL2 (S07)**, dùng quét thường, thông báo lý do bằng tiếng Việt | An toàn trước tính năng |
| **Beta không ký số được phép**, kèm công bố SHA-256 và đường tải chính thức; ký số là bước cấu hình bật tắt được | Ký số tốn tiền và cần danh tính pháp lý (mục 14) |
| Tự cập nhật bằng **plugin updater của Tauri**; chữ ký cập nhật **bắt buộc** và **tách biệt** với ký số Windows | Tài liệu Tauri nói chữ ký cập nhật không thể tắt và độc lập với Authenticode; không ký Windows thì vẫn bị SmartScreen dù chữ ký cập nhật hợp lệ |
| **Khóa riêng của cập nhật**: nằm trong secret của CI và có **một bản sao lưu ngoại tuyến** | Mất khóa thì **không thể đẩy bản cập nhật cho người đã cài** (theo tài liệu Tauri) |
| Cập nhật **chỉ khi người dùng đồng ý**; kiểm tra tối đa mỗi 24 giờ; **hoãn** khi đang quét, đang thực hiện thao tác xóa hoặc thu gọn WSL | Không cập nhật giữa lúc đang sửa dữ liệu |
| Yêu cầu kiểm tra phiên bản chỉ mang **phiên bản, hệ điều hành, kiến trúc** (mẫu của Tauri), không có định danh | Riêng tư |
| Đóng gói WebView2: `embedBootstrapper` | Chạy được khi máy chưa có WebView2 mà không phình bản cài như `offlineInstaller`; xác minh ở T02 |
| **Gói luật** (bảng tri thức khởi động của S08, luật nhận diện dự án của S06) tách khỏi app, có chữ ký riêng; **chỉ là dữ liệu**, không chứa mã | Sửa luật không phải phát hành lại app; nhưng không được là đường để đưa hành vi nguy hiểm |
| Gói luật **không được hạ mức** mục đã là `keep` trong bản nhúng, không chạm hàng rào S04 hay danh sách bất biến | Những thứ này chỉ đổi bằng phát hành app có duyệt |
| **Không telemetry**; gói chẩn đo xuất ra tệp cục bộ do người dùng tự gửi nếu muốn | Cam kết riêng tư của sản phẩm |
| Nâng cấp dữ liệu **chỉ đi tiến**; hạ cấp bị phát hiện và từ chối | Tránh ghi đè dữ liệu bằng schema cũ |

**Thông tin đã tra (19/11/2026):**

- **Plugin updater Tauri:** chữ ký cập nhật không thể tắt; hai khóa (công khai nhúng trong cấu hình, riêng dùng khi biên dịch); hỗ trợ `latest.json` trên máy chủ hoặc GitHub Releases; TLS bắt buộc khi phát hành; trên Windows có `installMode` (`passive` là mặc định), riêng chế độ `quiet` không tự xin quyền Admin nên chỉ hợp bản cài theo người dùng. Vì ta cài cho toàn máy, **việc cập nhật cần quyền Admin chưa được kiểm chứng**; T02 thăm dò, có phương án dự phòng ở mục 7.
- **Ký số Windows (Microsoft Learn, 10 ngày trước):** Azure Artifact Signing (trước đây Trusted Signing) khoảng 9,99 USD mỗi tháng, tổ chức ở Mỹ, Canada, EU, Anh; **cá nhân chỉ Mỹ và Canada**; cần gói Azure trả phí và xác minh danh tính; không cần token phần cứng. Chứng chỉ OV khoảng 150 đến 300 USD mỗi năm, dùng được toàn cầu, **khóa phải nằm trong HSM hoặc token** từ 6/2023. **EV không còn bỏ qua SmartScreen** từ 8/2024; mọi loại đều tích lũy uy tín dần.

## 6. Contract

### 6.1 Bản dịch có băng nhúng cho cổng tin cậy

Bước biên dịch: build helper trước, tính BLAKE3 của `elevated-helper.exe`, truyền vào lúc biên dịch app (biến môi trường `HELPER_BLAKE3`, đọc bằng `env!` hoặc tệp sinh bởi `build.rs`). Nếu biến thiếu thì bản dựng **từ chối biên dịch bản phát hành** (bản dev được phép bỏ qua cổng, với cờ rõ ràng `--features dev-skip-helper-gate` và không bao giờ bật trong CI phát hành).

### 6.2 `rules-pack.json` (`docs/03-contracts/rules-pack-schema.md`)

```
{ pack_version: 1,
  schema: 1,
  issued_at: <giây UTC>,
  min_app_version: 'x.y.z',
  startup_kb: [ ... theo startup-kb-schema (S08) ... ],
  devclean_ecosystems: [ ... theo bảng nhận diện S06 ... ] }
```

Tệp chữ ký `rules-pack.json.sig` dùng **khóa ký riêng** (không dùng chung với khóa cập nhật app); khóa công khai nhúng trong app. Quy tắc hợp nhất: gói **thêm hoặc sửa** mục tri thức; **không được** đổi mức `keep` của mục đã có trong bản nhúng, không đổi hàng rào hay bất biến. Sai chữ ký, sai schema, `min_app_version` cao hơn: **bỏ qua và dùng bản nhúng**, báo nhẹ trên giao diện.

### 6.3 Lệnh Tauri

| Lệnh | Tham số | Trả về |
| --- | --- | --- |
| `release_check_update` | không | `{available, version?, notes?}` (không tự tải) |
| `release_install_update` | `confirm` | tiến độ, hoặc lỗi |
| `release_rules_status` | không | \`{source: embedded |
| `release_export_diagnostics` | `dest_dir` | đường dẫn gói chẩn đo cục bộ |

### 6.4 Mã lỗi

| Mã | Ý nghĩa |
| --- | --- |
| E-HLP-007 | Cổng tin cậy helper không đạt (vị trí, băm, hoặc chữ ký); tắt Quét nhanh và WSL |
| E-REL-001 | Chữ ký bản cập nhật không hợp lệ |
| E-REL-002 | Không cập nhật lúc này (đang quét, đang xóa, đang thu gọn WSL) |
| E-REL-003 | Dữ liệu thuộc phiên bản mới hơn app (hạ cấp) |
| E-REL-004 | Gói luật không hợp lệ, bị bỏ qua |

## 7. Hành vi

**Cổng tin cậy helper:** chạy mỗi lần trước khi nâng quyền (S02, S03, S07). Đạt khi: app và helper cùng nằm dưới `%ProgramFiles%` (so theo từng thành phần đường dẫn sau chuẩn hóa, không so tiền tố chuỗi); băm BLAKE3 của helper khớp bản nhúng; nếu app mang chữ ký Authenticode thì helper có chữ ký hợp lệ cùng nhà phát hành. Không đạt: E-HLP-007, thông báo rõ («Ứng dụng được cài ngoài Program Files hoặc tệp hỗ trợ đã bị thay đổi, nên Quét nhanh tạm tắt»), dùng quét thường.

**Cài đặt:** installer một lần UAC, cài vào `%ProgramFiles%`; nhúng hoặc tải WebView2 theo cấu hình; không tạo dịch vụ, không tự thêm khởi động; không để lại tiến trình helper.

**Gỡ cài đặt:** tắt app và helper trước; xóa tệp ứng dụng; hỏi riêng «Xóa dữ liệu ứng dụng» (index, cache hash, lịch sử). **Kho cách ly không bao giờ tự xóa**: hiển thị vị trí và dung lượng từng kho trên mỗi ổ và hướng dẫn tự xóa nếu muốn. Các mục khởi động đã tắt (S08) giữ nguyên; lịch sử để người dùng tự bật lại nếu muốn trước khi gỡ. (Dùng trình móc mở rộng của NSIS nếu bundler hỗ trợ: xác minh ở T02.)

**Cập nhật:** `release_check_update` gọi `latest.json` (GitHub Releases hoặc máy chủ HTTPS tùy repo, xem B0-survey); có bản mới thì hiện ghi chú phiên bản, chờ người dùng bấm. Trước khi cài: kiểm E-REL-002 (không có thao tác đang chạy), kiểm dung lượng trống. Chữ ký sai: E-REL-001, không cài. Vì cài toàn máy cần quyền Admin: nếu `passive` không xin được quyền (kết quả T02), phương án dự phòng là app **tải bộ cài đã xác minh chữ ký cập nhật** rồi chạy nó bằng `runas` (một UAC), đóng app trước khi cài.

**Nâng cấp dữ liệu:** mỗi DB có `user_version`; app mới nâng cấp tự động khi nhận ra bản cũ (các bước migration đã ghi ở từng spec); index và cache hash là dữ liệu **tái tạo được** nên nếu migration lỗi thì đổi tên tệp sang `.tmp` rồi dọn qua `appdata` và quét lại; `manifest` Kho cách ly và `startup-history.json` **không bao giờ** bị xoá hay sửa khi nâng cấp lỗi. Phiên bản schema mới hơn app (hạ cấp): E-REL-003, app chỉ đọc hoặc từ chối mở dữ liệu đó, không ghi.

**Gói luật:** khi khởi động và tối đa mỗi 24 giờ, kiểm tra gói luật mới từ cùng máy chủ cập nhật; xác minh chữ ký và schema; hợp nhất theo quy tắc ở 6.2; lưu bản gói đã duyệt ở thư mục dữ liệu. Người dùng tắt được, khi đó chỉ dùng bản nhúng.

**Gói chẩn đo (cục bộ):** tệp nén gồm phiên bản app, hệ điều hành, kết quả `bench-result.json` gần nhất (S00), mã lỗi gần đây, nhật ký có che đường dẫn (chỉ giữ phần đuôi tệp và băm của đường dẫn). Người dùng tự gửi; app không gửi.

**Quy trình phát hành (`.github/workflows/release.yml`, hoặc tương đương):** chạy trên runner Windows: `cargo xtask check` → `cargo audit` và `cargo deny` → build helper, tính băm → build app cùng băm nhúng → ký Windows (nếu bật) → tạo installer và gói cập nhật có chữ ký → SHA-256 → `latest.json` → **bản nháp chờ Bùi duyệt** → Bùi bấm xuất bản. **Không tự xuất bản.**

## 8. Ma trận test (bắt buộc trước mỗi bản phát hành)

| Môi trường hoặc kịch bản | Mức | Vì sao |
| --- | --- | --- |
| Windows 11 bản mới nhất | Bắt buộc | Nền tảng chính |
| Windows 10 22H2 | Nên (hỗ trợ cố gắng; Microsoft đã ngừng hỗ trợ thường) | Nhiều máy còn dùng |
| Windows ngôn ngữ **tiếng Việt** và tiếng Anh | Bắt buộc | Thông báo `wsl.exe`, `diskpart`, tên bộ đếm bị dịch |
| Người dùng chuẩn và Admin | Bắt buộc | Quyền, UAC |
| SSD NVMe | Bắt buộc | Máy của Bùi |
| Ổ HDD | Nên | Phát hiện HDD của S05 |
| Máy RAM 4 GB | Nên | Mục tiêu nhẹ |
| USB exFAT hay FAT32 | Bắt buộc | Quay về quét thường, không MFT |
| BitLocker đang khóa hoặc mở | Nên | E-MFT-002 |
| OneDrive bật, có tệp chỉ-có-trên-cloud | Bắt buộc | Bất biến 4 |
| WSL2 có và không có; đĩa sparse | Bắt buộc | S07 |
| Defender bật | Bắt buộc | Phát hiện nhầm |
| Phần mềm diệt virus bên thứ ba | Nên | Phát hiện nhầm |
| Máy có hai ổ cục bộ trở lên | Bắt buộc | S05b |
| Ổ ReFS hay Dev Drive | Nên | Không phải NTFS |
| Nâng cấp từ bản trước có dữ liệu thật | Bắt buộc | Migration |

Mỗi bản phát hành có `docs/05-reports/R-<phiên bản>.md` ghi kết quả từng dòng.

## 9. An toàn

- Đây là nơi **khóa ký, băm nhúng và cổng tin cậy** quyết định an toàn của tiến trình quyền cao; không có đường tắt.
- Khóa cập nhật và khóa gói luật **không được nằm trong repo**, không in ra log CI; chỉ ở secret và bản sao ngoại tuyến.
- Gói luật không đổi hành vi nguy hiểm (xem 6.2). Hợp nhất gói có test riêng.
- Không tải hay chạy mã từ mạng ngoài bản cập nhật đã xác minh chữ ký.
- Chẩn đo không chứa tên tệp đầy đủ, tên máy hay tên người dùng.
- Phần mềm dọn dẹp dễ bị diệt virus đánh dấu nhầm (đọc ổ thô, ghi registry khởi động, `diskpart`, quyền cao): không nén hay giấu mã (UPX), công bố băm, gửi báo cáo phát hiện nhầm cho Microsoft khi xảy ra.

## 10. Hiệu năng

S09 **không thêm mục tiêu mới** mà chạy lại bộ đo S00 trên bản dựng phát hành để chắc chắn: không chỉ số nào kém baseline, và ghi số đo vào `R-<phiên bản>.md`. Thêm: dung lượng installer, thời gian khởi động app, RAM khi rảnh (ghi nhận, **cần đo**).

## 11. Tiêu chí nghiệm thu

| Mã | Tiêu chí | Cách kiểm |
| --- | --- | --- |
| S09-AC-01 | Installer cài vào Program Files bằng một UAC; gỡ cài tắt app và helper, không xóa Kho cách ly, hỏi riêng việc xóa dữ liệu ứng dụng | Thủ công trên máy sạch |
| S09-AC-02 | Cổng tin cậy: cài ngoài Program Files hoặc helper bị thay (sai băm) thì E-HLP-007, tắt Quét nhanh và WSL, quét thường vẫn chạy | Test + thủ công |
| S09-AC-03 | Bản đã ký: chữ ký helper phải hợp lệ và cùng nhà phát hành với app; bản chưa ký vẫn qua cổng bằng vị trí và băm, có ghi cảnh báo | Test + thủ công |
| S09-AC-04 | Bản dựng phát hành thiếu băm nhúng bị từ chối biên dịch; bản dev cần cờ rõ | Test CI |
| S09-AC-05 | Updater: bản cập nhật chữ ký sai bị từ chối (E-REL-001); bản đúng cập nhật thành công trên máy sạch | Thủ công + test với bản giả |
| S09-AC-06 | Cập nhật cài toàn máy xử lý được quyền Admin (qua updater hoặc phương án dự phòng); không cập nhật khi đang quét, đang xóa, đang thu gọn WSL (E-REL-002) | Thủ công + test |
| S09-AC-07 | Cập nhật chỉ khi người dùng đồng ý; yêu cầu kiểm tra chỉ mang phiên bản, hệ điều hành, kiến trúc | Kiểm tra gói tin + xem xét mã |
| S09-AC-08 | Nâng cấp từ bản trước giữ nguyên index, cache hash, manifest, lịch sử; migration lỗi không đụng manifest và lịch sử; hạ cấp bị phát hiện (E-REL-003) không ghi đè | Test + thủ công với dữ liệu thật |
| S09-AC-09 | Gói luật: chữ ký hợp lệ mới nhận; sai chữ ký hoặc schema thì bỏ qua (E-REL-004); không hạ mức `keep`, không chạm hàng rào | Test hợp nhất |
| S09-AC-10 | Không có telemetry (không gửi gói tin nào ngoài kiểm tra cập nhật và gói luật); gói chẩn đo không chứa đường dẫn đầy đủ hay tên người dùng | Quan sát mạng + quét chuỗi |
| S09-AC-11 | Ma trận mục 8: mọi dòng «Bắt buộc» đạt và ghi trong `R-<phiên bản>.md` | Báo cáo |
| S09-AC-12 | Bộ đo S00 chạy lại trên bản phát hành: không chỉ số nào kém baseline; ghi dung lượng installer, thời gian khởi động, RAM rảnh | Báo cáo + `bench-compare` |
| S09-AC-13 | Quy trình phát hành tạo installer, gói cập nhật, SHA-256, `latest.json` và **chỉ dừng ở bản nháp**, không tự xuất bản | Chạy CI thử |
| S09-AC-14 | Trước phát hành: `cargo audit` không còn lỗ hổng mức cao chưa xử lý; `cargo deny` đạt giấy phép; `THIRD-PARTY-NOTICES.md` đủ; quét bản dựng bằng Defender và một dịch vụ nhiều engine, ghi kết quả; mọi phát hiện nhầm có hồ sơ gửi Microsoft; fuzz giao thức pipe và test xác thực pipe (S02, S03) vẫn xanh | Báo cáo + CI |

Ngoài ra: `cargo xtask check` xanh; dependency đúng danh sách đã duyệt.

## 12. Kế hoạch test

- **CI trên runner Windows:** unit, tích hợp, hợp nhất gói luật, cổng tin cậy (với helper và app giả lập), phiên bản dữ liệu, kiểm tra « không telemetry » bằng quan sát kết nối mạng của test.
- **Máy thật hoặc máy ảo của Bùi:** ma trận mục 8; phần cần quyền cao chỉ chạy tay (theo S00 mục 14).
- **Test cập nhật:** máy chủ cập nhật giả trên máy cục bộ với hai bản: đúng chữ ký và sai chữ ký; kiểm tra phương án dự phòng khi `passive` không nâng quyền.
- **Bản dữ liệu nguồn để thử nâng cấp:** bộ dữ liệu tạo sẵn ở các schema cũ (do `xtask` dựng từ các bước đã phát hành).

## 13. Chuyển đổi và tương thích

- Người dùng đã cài bản dev hoặc theo người dùng: hướng dẫn gỡ và cài lại bản toàn máy; dữ liệu ở thư mục dữ liệu giữ nguyên.
- Tất cả cờ tính năng tạm (`*_v2`) được quyết định bật mặc định hay gỡ đường cũ theo kết quả nghiệm thu từng bước; ghi quyết định vào ADR-012.

## 14. Câu hỏi mở và việc cần Bùi quyết định

**Bùi quyết định (trước khi phát hành bản chính thức, không chặn viết hay làm bản beta):** **đường ký số Windows.** Quyết định liên quan tiền và danh tính pháp lý.

| Lựa chọn | Chi phí | Điều kiện | Ghi chú |
| --- | --- | --- | --- |
| **A. Azure Artifact Signing** | Khoảng 9,99 USD mỗi tháng | Tổ chức ở Mỹ, Canada, EU, Anh; cá nhân chỉ Mỹ và Canada; cần gói Azure trả phí và xác minh danh tính | Không cần token; dễ gắn vào CI |
| **B. Chứng chỉ OV** | Khoảng 150 đến 300 USD mỗi năm | Dùng được toàn cầu; khóa phải trong HSM hoặc token (hoặc dịch vụ ký đám mây của nhà cấp) | Thực tế nhất nếu không đủ điều kiện A; token khó dùng trong CI đám mây |
| **C. Bản beta không ký** | 0 | Chấp nhận cảnh báo SmartScreen «Windows protected your PC» | Công bố SHA-256 và đường tải chính thức; cổng tin cậy helper vẫn hoạt động bằng vị trí và băm |

**Khuyến nghị của tôi:** dùng **C cho beta** để kiểm thử sớm, chuẩn bị A (nếu đủ điều kiện) hoặc B cho bản chính thức. Lưu ý cả A và B đều **không** cứu được SmartScreen ngay: uy tín tích lũy theo lượt tải. Tôi không biết Bùi đang ở nước nào hay có tổ chức nào đứng tên, nên chỉ Bùi chốt được.

**Câu hỏi mở (không câu nào chặn):**

1. `installMode = passive` có xin được quyền Admin khi cập nhật bản cài toàn máy không: thăm dò ở T02; nếu không dùng phương án dự phòng ở mục 7.
2. Trình đóng gói hiện dùng NSIS hay MSI, và có hỗ trợ móc tùy biến lúc gỡ để hỏi riêng về dữ liệu ứng dụng: xem B0-survey và thăm dò T02.
3. Repo đang ở GitHub không: quyết định nơi đặt `latest.json` và bản phát hành; không phải GitHub thì dùng máy chủ HTTPS tương đương.
4. `embedBootstrapper` có đủ trên máy không có mạng: thử ở T02, nếu không đủ thì cân nhắc `offlineInstaller`.
5. Phạm vi hỗ trợ Windows 10: ghi rõ « hỗ trợ cố gắng » trong tài liệu phát hành.

**Nguồn đã tra (19/11/2026):** [Tauri v2: Updater](https://v2.tauri.app/plugin/updater/), [Code signing options for Windows app developers (Microsoft Learn)](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/code-signing-options), [SmartScreen reputation for Windows app developers (Microsoft Learn)](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation).

## 15. Nhiệm vụ con

- **S09-T01** ADR-012, `rules-pack-schema.md`, mã lỗi, kế hoạch phát hành.
- **S09-T02** Thăm dò: bundler hiện dùng, `installMode` và quyền Admin khi cập nhật, móc gỡ cài NSIS, `embedBootstrapper`, repo đang ở đâu; ghi `R-probe.md`.
- **S09-T03** Cổng tin cậy helper và băm nhúng lúc biên dịch; gắn vào S02, S03, S07 (AC-02, 03, 04).
- **S09-T04** Installer toàn máy, gỡ cài, WebView2 (AC-01).
- **S09-T05** Tích hợp plugin updater: khóa, cấu hình, kiểm tra có đồng ý, hoãn khi bận, phương án dự phòng (AC-05, 06, 07).
- **S09-T06** Nâng cấp và phát hiện hạ cấp dữ liệu (AC-08).
- **S09-T07** Gói luật: định dạng, chữ ký, hợp nhất (AC-09).
- **S09-T08** Gói chẩn đo cục bộ và kiểm tra không telemetry (AC-10).
- **S09-T09** Workflow phát hành, `cargo audit`, `cargo deny`, THIRD-PARTY (AC-13, 14).
- **S09-T10** Bước ký số có thể bật tắt theo quyết định ở mục 14.
- **S09-T11** Chạy ma trận test và bộ đo S00 trên bản phát hành; Bùi chạy phần thủ công (AC-11, 12).
- **S09-T12** Báo cáo `R-<phiên bản>.md`, `CHANGELOG.md`, session log, STATE.

## 16. Prompt giao Antigravity (dùng sau khi spec đóng băng)

```
VAI TRÒ: Người thực thi dự án MyOffice OmniCleaner, bước S09 (chế độ ĐẦY ĐỦ).
Làm đúng spec S09-v1 đã đóng băng, không tự sửa, không làm ngoài phạm vi.
Đây là bước quyết định độ tin cậy của tiến trình quyền cao và quy trình phát hành: không
đi đường tắt.

NẠP NGỮ CẢNH (theo thứ tự): AGENTS.md, docs/00-charter.md, docs/STATE.md,
docs/07-conventions.md, docs/glossary.md, docs/05-reports/B0-survey.md, báo cáo S02, S03, S07, S08,
spec S09, ADR-004, ADR-006, ADR-009, ADR-010, ADR-012.

QUY TRÌNH:
1. Chạy cargo xtask check, báo kết quả. Viết 10 dòng hiểu biết, DỪNG chờ xác nhận.
2. Lập plan (nêu dependency và tính năng sẽ thêm). DỪNG chờ duyệt G3.
3. Làm T01 đến T10. Test cho từng S09-AC trước hoặc cùng lúc. Commit S09/Tnn: mô tả.
4. T02 và T11 cần tôi chạy trên máy thật: DỪNG và nói rõ cần tôi làm gì.
5. Mơ hồ, mâu thuẫn, không khả thi: DỪNG, ghi Spec Question kèm bằng chứng.

CẤM: để khóa ký hoặc secret trong repo hay log; bỏ qua cổng tin cậy helper trong bản phát hành;
tự xuất bản; cài theo người dùng khi còn bật Quét nhanh; telemetry; cập nhật không hỏi người dùng;
gói luật đổi được bất biến hoặc hàng rào; nén hay giấu mã (UPX); thêm dependency ngoài danh
sách đã duyệt; báo xong khi còn tiêu chí chưa đạt.
```
