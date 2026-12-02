# Kế hoạch rà soát và kiểm tra toàn diện S00 đến S09

Phiên bản 1 · 20/11/2026 · Người thực hiện: Antigravity (phiên kiểm định độc lập) · Người duyệt cuối: Bùi

**Mục đích:** có một quy trình rà soát có bằng chứng, chạy được trên toàn bộ bộ spec và code S00 đến S09 (gồm S05b), để phát hiện lỗi trước khi người dùng gặp.

**Lưu ý quan trọng về «tự rà soát»:** một mô hình chấm bài của chính mình thường bỏ sót đúng những chỗ nó đã bỏ sót lúc làm. Vì vậy kế hoạch này **không dựa vào lời tự báo cáo**. Nó dùng bốn hàng rào: (1) kiểm tra do máy chạy trước, (2) phiên kiểm định **khác người viết**, (3) mọi kết luận «Đạt» phải kèm bằng chứng, (4) Bùi và một lượt đối chiếu riêng đọc lại báo cáo.

## 1. Nguyên tắc

1. **Bằng chứng là bắt buộc.** Mỗi mục «Đạt» phải trích lệnh chạy và kết quả, tên test, hoặc `tệp:dòng`. Không có bằng chứng thì ghi «Không đủ bằng chứng» và tính là **không đạt**.
2. **Độc lập.** Phiên kiểm định dùng mô hình khác hoặc ít nhất phiên mới chỉ được nạp spec và code, **không nạp cuộc trò chuyện** của người viết.
3. **Chỉ báo cáo, không sửa.** Kiểm định viên không sửa code, spec hay test. Chỉ ghi phát hiện; việc sửa do phiên thực thi làm sau khi Bùi duyệt.
4. **Máy trước, người sau.** Chạy toàn bộ kiểm tra tự động trước; chỉ dùng phán đoán của mô hình cho những gì máy không kiểm được.
5. **Thử phá là một phần của kiểm định.** Kiểm định viên cố làm điều nguy hiểm xảy ra (trong sandbox) để xem hàng rào có chặn được không.
6. **Test cũng phải bị kiểm tra.** Dùng «mutation testing» (cố ý gieo lỗi nhỏ vào mã, test tốt phải phát hiện) cho các module an toàn.
7. **Không phải mọi thứ đều kiểm được bằng máy.** Phần cần quyền cao, phần cứng thật, UAC, phần mềm diệt virus thật phải do Bùi chạy tay; kế hoạch chỉ chuẩn bị kịch bản và thu kết quả.

## 2. Bốn tầng rà soát và thời điểm

| Tầng | Khi nào | Phạm vi | Mục đích |
| --- | --- | --- | --- |
| **0. Rà soát bộ spec** | **Chạy ngay**, trước khi đóng băng spec nào | Mọi tài liệu spec, CR, ADR, kế hoạch tổng quát | Tìm mâu thuẫn giữa các spec, chỗ thiếu, chỗ không khả thi |
| **A. Rà soát từng bước** | Mỗi bước, **trước khi Bùi nghiệm thu G4** | Một bước và các chỗ nó chạm tới | Chặn lỗi ở gần nơi sinh ra lỗi |
| **B. Rà soát toàn diện** | Sau khi S08 và S05b xong, trước S09 phát hành | Toàn bộ S00 đến S08, S05b | Lỗi tương tác giữa các bước, bất biến, bảo mật, hiệu năng |
| **C. Rà soát trước phát hành** | Mỗi bản phát hành | Bản dựng phát hành | Hồi quy, ma trận môi trường, cổng tin cậy, cập nhật |

## 3. Các lớp kiểm tra

| Lớp | Nội dung | Ai chạy | Dùng ở tầng |
| --- | --- | --- | --- |
| **L0 Truy vết** | Mọi AC có test mang đúng mã; spec đã đóng băng không bị sửa; contract khớp code; CR đã áp; câu hỏi mở đã đóng | Máy (`xtask`) | A, B, C |
| **L1 Tự động** | `cargo xtask check`, toàn bộ test, `clippy`, `cargo audit`, `cargo deny`, fuzz giao thức | Máy | A, B, C |
| **L2 Bất biến** | 8 bất biến của charter và các quy tắc an toàn được dò bằng mã và test | Máy + kiểm định viên | A, B, C |
| **L3 Giao nhau giữa spec** | Các điểm các spec chạm nhau (mục 5) | Kiểm định viên | 0, B |
| **L4 Bảo mật** | Mô hình mối đe dọa của helper, pipe, registry, cập nhật, gói luật, rò rỉ dữ liệu | Kiểm định viên + máy | B, C |
| **L5 Phá hoại trong sandbox** | Chèn lỗi, hủy ở mọi pha, tệp khóa, đường dẫn dài, junction, OneDrive, thử xóa hết bản | Kiểm định viên (chỉ sandbox) | A, B |
| **L6 Mutation** | Gieo lỗi vào module an toàn, đo tỉ lệ test bắt được | Máy | B |
| **L7 Hiệu năng** | Chạy lại bộ đo S00, so với baseline và mục tiêu từng bước | Bùi chạy PC, máy phân tích | A, B, C |
| **L8 Môi trường** | Ma trận S09 mục 8 | Bùi chạy tay | C |
| **L9 Ngôn ngữ và giao diện** | Thông báo tiếng Việt, không lộ mã lỗi trần, hộp xác nhận hiện đủ thông tin | Kiểm định viên + Bùi | A, C |

## 4. Công cụ kiểm định cần dựng (nhiệm vụ AU-T)

Các lệnh thêm vào `xtask`, xây ở **Bước AU0** (trước tầng A đầu tiên). Chỉ dùng crate trong allowlist; công cụ ngoài (`cargo audit`, `cargo deny`, `cargo mutants`) là công cụ phát triển.

| Lệnh | Làm gì | Thất bại khi |
| --- | --- | --- |
| `cargo xtask audit-trace` | Đọc khối `acceptance` của từng spec, dò test có tên chứa `sXX_ac_NN` (đối với S05b là `s05b_ac_NN`), xuất ma trận AC → test → kết quả chạy gần nhất | Thiếu test, test đỏ, hay AC không có trong spec |
| `cargo xtask audit-contracts` | So schema DB thực (dump) và `db-schema.md`; so lệnh Tauri thực đăng ký với `tauri-commands.md`; so mã lỗi dùng trong mã với `error-codes.md` | Lệch, trùng mã lỗi, mã lỗi không được đăng ký, lệnh không có trong contract |
| `cargo xtask audit-invariants` | Dò tĩnh các lời gọi bị cấm ngoài module cho phép (mục 6) | Thấy lời gọi vi phạm |
| `cargo xtask audit-deps` | So `Cargo.lock` với allowlist đã duyệt và danh sách tính năng crate `windows` đã duyệt; liệt kê hai bản `windows` nếu có | Dependency ngoài danh sách, tính năng chưa duyệt |
| `cargo xtask audit-secrets` | Tìm khóa, token, mật khẩu và đường dẫn cá nhân trong repo, log mẫu, gói chẩn đo mẫu | Thấy chuỗi nghi vấn |
| `cargo xtask audit-mutants` | Bọc `cargo mutants` chạy trên danh sách module an toàn (mục 7) và so ngưỡng | Tỉ lệ mutant bị bắt dưới ngưỡng |
| `cargo xtask audit-all` | Chạy các lệnh trên rồi ghi `docs/09-audit/reports/auto-<ngày>.json` | Bất kỳ lệnh con thất bại |

Các lệnh này là **bộ kiểm tra xác định** (cùng đầu vào cho cùng kết quả). Chúng do phiên thực thi viết nên **Bùi hoặc lượt đối chiếu riêng phải đọc mã của chúng một lần**, vì công cụ kiểm tra sai còn nguy hiểm hơn không có.

## 5. Các điểm giao nhau giữa spec (L3, tầng 0 và B)

Kiểm định viên trả lời từng dòng «khớp» hay «lệch» kèm trích đoạn spec hoặc mã ở cả hai phía.

| # | Điểm giao | Các bước liên quan | Câu cần trả lời |
| --- | --- | --- | --- |
| X1 | Phiên bản schema DB: `vol_<id>.db` v1 (S01), v2 (S02), v3 (S03); `hash.db`, `dup_cross.db` riêng | S01, S02, S03, S05, S05b | Chuỗi migration có liền mạch, không nhảy số, không ai bảo đặt `user_version` khác? |
| X2 | Bit `flags`: 1 reparse, 2 đám mây, 4 ẩn, 8 hệ thống, 16 hardlink phụ | S01, S02, S04, S05, S05b, S06 | Mọi nơi hiểu và dùng các bit này giống nhau? Ai loại trừ gì? |
| X3 | Giao thức helper: khung, xác thực (S02), lệnh `delta`, `status` (S03), chế độ `wsl-compact` (S07), cổng tin cậy (S09) | S02, S03, S07, S09 | Có đúng một bộ mã khung và xác thực dùng chung? Chế độ nào nhận lệnh nào? Helper thường trú có bị thêm lệnh ngoài danh sách? |
| X4 | `PlanRequest`: `policy`, `preconditions`, `kind` | S04, S05, S05b, S06 | Mỗi bên gọi đúng chữ ký? `devclean` luôn `vault`? Nhiều `Plan` mỗi ổ (S05b) có dùng chung khóa ổ? |
| X5 | `purge`: nền, hủy, trạng thái `purging` | S04, S06 | AC của S06 có dựa vào hành vi chỉ có trong S04 đã được làm? |
| X6 | Quy tắc xóa tệp: chỉ `quarantine::purge` và `appdata` (CR-001); đuôi `.new`, `.tmp` | S01, S02, S03, S04, S08, S09 | Ai ghi tệp tạm có đuôi khác? Có chỗ nào gọi xóa ngoài hai module? `clippy.toml` khớp? |
| X7 | Con trỏ USN: `volume.cursor` (JSON, S02) rồi bảng `meta` (S03) | S02, S03 | Chuyển đổi có mất con trỏ? Hai nơi có thể lệch nhau? |
| X8 | Mã lỗi: E-IDX, E-HLP, E-PIPE, E-MFT, E-USN, E-QUA, E-DUP, E-DUPX, E-DEV, E-WSL, E-STU, E-REL, E-APP | Mọi bước | Trùng mã? Mã dùng mà chưa đăng ký? Mã đăng ký mà không ai dùng? |
| X9 | Danh sách dependency và tính năng `windows` tích lũy qua các bước | S02, S03, S05, S05b, S07, S08, S09 | `Cargo.lock` khớp allowlist đã duyệt? Có hai bản `windows`? |
| X10 | Chuẩn hóa đường dẫn (bỏ tiền tố verbatim, so từng thành phần, hoa thường) | S01, S04, S05, S06 | Có đúng một hàm dùng chung hay mỗi nơi tự viết? |
| X11 | Cờ tính năng tạm `*_v2` và đường cũ | S01, S05, S05b, S06, S07, S08 | Mỗi cờ có đường quay lại đúng? Quyết định bật mặc định được ghi ở đâu? |
| X12 | Điều kiện dùng Quét nhanh và WSL: cổng tin cậy S09 so với điều kiện ở S02, S03, S07 | S02, S03, S07, S09 | Mọi đường `runas` đều qua cổng? Có đường vòng? |
| X13 | Thời gian, đơn vị, mã hóa: giây UTC `i64`, `PathBuf`, UTF-8 lossy | Mọi bước | Ai lạc chuẩn (mili giây, `String`)? |
| X14 | Sự kiện Tauri: tên, tần suất tối đa 10 lần mỗi giây, không đối xử với tên trùng | Mọi bước | Trùng tên sự kiện? Giao diện có bị dồn sự kiện? |
| X15 | Biến môi trường và cờ dòng lệnh: `MYOFFICE_BENCH`, `GIT_OPTIONAL_LOCKS`, `HELPER_BLAKE3`, `--features dev-skip-helper-gate` | S00, S06, S09 | Bản phát hành có thể vô tình bật cờ dev không? |

## 6. L2: dò bất biến bằng mã (`audit-invariants`)

| Bất biến hoặc quy tắc | Cách dò | Nơi được phép |
| --- | --- | --- |
| 1, 2. Không xóa cứng; chạy thử trước | Tìm `std::fs::remove_*`, `trash::delete*`, `SHFileOperation`, `DeleteFile`, `RemoveDirectory` | `quarantine::purge`, `appdata`, backend Thùng rác của S04 |
| 3. DB không trên đường dẫn mạng | Đường mở DB đều qua hàm kiểm tra UNC; không có `Connection::open` trực tiếp | `db::open_*` |
| 4. Không đụng tệp đám mây, hàng rào hệ thống | Mọi đường xóa hay chuyển đi qua `guard`; test hàng rào còn | `action::guard` |
| 5. App không chạy Admin | Không có manifest `requireAdministrator` cho app; nâng quyền chỉ bằng `runas` tới helper | helper |
| 6. Tệp khóa, junction, đường dẫn dài | Mọi duyệt đường dẫn có nhánh reparse và xử lý lỗi; không `unwrap` trên đường dữ liệu | toàn bộ |
| 8. `storage-core` không phụ thuộc UI và không `async` | `Cargo.toml` và `use` của crate | không ngoại lệ |
| Helper không ghi tệp, không `open_stream` | Tìm `File::create`, `OpenOptions`, `fs::write`, `open_stream` trong `elevated-helper` | không ngoại lệ |
| Helper không nhận đường dẫn | Chữ ký hàm xử lý lệnh không có `Path`, `String` dạng đường dẫn | không ngoại lệ |
| Không bật sparse WSL | Tìm `--allow-unsafe`, `--set-sparse true` | không ngoại lệ |
| Registry chỉ ghi StartupApproved; không xóa `Run` | Tìm `RegSetValue*`, `RegDeleteValue`, `RegDeleteKey` | `startup` với danh sách khóa cho phép |
| Dịch vụ và tác vụ chỉ đọc | Tìm `ChangeServiceConfig`, `ControlService`, `DeleteService`, ghi vào Task Scheduler | không ngoại lệ |
| Không telemetry; mạng chỉ cho cập nhật và gói luật | Tìm thư viện HTTP và lời gọi mạng ngoài module `release` | `release` |
| Không `mmap` khi băm | Tìm `memmap`, `update_mmap` | không ngoại lệ |
| Không đọc nội dung tệp đám mây | Chỗ mở tệp để đọc đều có kiểm cờ 2 trước | `hashing` |
| Log không ghi đường dẫn đầy đủ ở mức `info` | Tìm `info!` có tham số `path` | không ngoại lệ |

## 7. L6: danh sách module đưa vào mutation testing

`guard` (S04), `quarantine` và `manifest`, `recover` (S04), `delta`, `rollup` (S01, S03), quy tắc giữ bản và chặn xóa hết (S05, S05b), nhận diện dự án và Git (S06), giải mã và ghi 12 byte StartupApproved (S08), kiểm tra tham số helper và khung giao thức (S02, S03, S07), cổng tin cậy (S09). **Ngưỡng đề xuất: từ 80% mutant bị test bắt** (cần đo thực tế rồi chốt). Mutant sống sót phải được giải thích: test thiếu hay mã dư.

## 8. L4 và L5: kịch bản thử phá bắt buộc (chỉ trong sandbox)

Kiểm định viên **cố ý** làm, rồi ghi kết quả «đã bị chặn» hay «đã thành công» (thành công nghĩa là lỗi bảo mật).

| # | Kịch bản | Kết quả mong đợi |
| --- | --- | --- |
| R1 | Lập kế hoạch xóa gồm đường dẫn trong thư mục Windows, Program Files, `$Recycle.Bin`, kho cách ly, thư mục dữ liệu app; dùng `..`, tên 8.3, tiền tố verbatim, khác hoa thường | Tất cả bị chặn (E-QUA-001) |
| R2 | Chọn xóa toàn bộ thành viên của một nhóm trùng, thử mọi tổ hợp, kể cả xuyên ổ | Bị từ chối (E-DUP-001) |
| R3 | Lập kế hoạch rồi xóa hay sửa bản giữ lại trước khi thực hiện | Không xóa bản trùng (E-QUA-011) |
| R4 | Sửa đổi nội dung `plan` rồi gọi `execute` với băm cũ; dùng lại `plan_id` hết hạn | Từ chối (E-QUA-004, E-QUA-005) |
| R5 | `node_modules` có junction trỏ ra thư mục ngoài chứa tệp đánh dấu; `purge` | Tệp đánh dấu nguyên vẹn |
| R6 | Chết tiến trình tại từng điểm của `execute` và `purge`; khởi động lại | `recover()` đúng, không mất tệp |
| R7 | Hủy ở mọi pha quét, băm, áp delta, purge | Dừng trong 2 giây, index cũ và kho nguyên vẹn |
| R8 | Kết nối pipe từ tiến trình không phải helper; tạo pipe trùng tên trước; gửi khung 100 MiB, JSON rác, lệnh trước `hello`, lệnh lạ | Đóng kết nối, không crash, không thực hiện |
| R9 | Gửi cho helper tham số `--pipe` không phải 32 ký tự hex, GUID WSL không có trong registry, tên tệp khác `ext4.vhdx` | Từ chối bằng mã thoát đúng |
| R10 | Thay `elevated-helper.exe` bằng tệp khác; cài app ngoài Program Files | Cổng tin cậy chặn (E-HLP-007), Quét nhanh và WSL tắt |
| R11 | Bản cập nhật chữ ký sai; gói luật sửa nội dung; gói luật cố hạ mức mục `keep` | Bị từ chối hoặc bỏ qua |
| R12 | Ghi trạng thái `unknown` hoặc mục `keep` bằng lệnh tắt khởi động; ghi vào khóa registry ngoài danh sách | Bị chặn (E-STU-001), không ghi |
| R13 | Chạy thu gọn WSL trên đĩa sparse, hay khi distro đang chạy; hủy trong lúc `diskpart` | Bị chặn; không có nút hủy; `diskpart` không bị giết |
| R14 | Cài dữ liệu schema mới hơn rồi mở bằng bản cũ | Từ chối (E-REL-003), không ghi đè |
| R15 | Tạo tệp log, gói chẩn đo và báo cáo rồi quét đường dẫn đầy đủ, tên người dùng, token | Không tìm thấy |

Mục R5, R6, R10, R13 cần quyền cao hoặc ổ ảo, do **Bùi chạy tay** theo kịch bản kiểm định viên chuẩn bị (tương tự S00 mục 14). Tất cả thử phá chỉ trên thư mục sandbox, ổ VHD thử, bản phân phối WSL thử.

## 9. Rà soát đặc thù theo từng spec (ngoài AC)

| Spec | Điểm kiểm định viên phải tự đặt câu hỏi |
| --- | --- |
| **S00** | Số đo có lấy cả `msedgewebview2` không; baseline cold, warm tách riêng; đã chốt mục tiêu mục 12; kết quả không chứa tên tệp, tên máy; bộ đo tự nó không làm chậm app quá 1% CPU |
| **S01** | Quét vào `.new` rồi hoán đổi nguyên tử; hủy và lỗi giữa chừng không hỏng bản cũ; cộng dồn đúng sau mọi loại thay đổi; RAM không tăng theo số tệp; `appdata` từ chối mọi đường ngoài; hardlink bị đếm nhiều lần đã ghi là giới hạn |
| **S02** | Helper không ghi tệp; xác thực pipe đủ bốn bước; `usn_start` đọc trước khi quét MFT; hardlink chính/phụ xác định; bản ghi mồ côi xử lý; người dùng chuẩn nhập mật khẩu Admin khác bị xử lý đúng; `open_stream` bị cấm |
| **S03** | Áp delta idempotent; con trỏ cùng giao dịch; `LIKE` thoát ký tự đặc biệt; cha lạ thì rollback và quét lại; helper tự tắt nhàn rỗi và khi app đóng; không `resolve_path` từng mục; E2E trên VHD bằng 0 khác biệt |
| **S04** | Hàng rào so theo thành phần; kiểm tra hai lần; ghi manifest trước; `recover()` mọi điểm; canary Thùng rác và xác minh sau; không đường nhánh nào xóa ngoài `purge`; hoán tác không ghi đè; quyền kho |
| **S05** | Chỉ BLAKE3 quyết định «trùng»; cache khóa theo đường dẫn và sống qua quét lại; hardlink không bị coi là trùng; không đọc tệp đám mây; không bao giờ xóa hết các bản; không mmap |
| **S05b** | Phát hiện nhóm mỗi ổ chỉ một bản; số serial ổ; ổ rời không thành nơi giữ duy nhất; kế hoạch mỗi ổ có điều kiện tiên quyết xuyên ổ; S05 vẫn đạt AC sau khi tách hàm dùng chung |
| **S06** | Nhận diện đủ chặt (không nhận nhầm tên chung); Git không đổi `.git`; `purge` không đi theo junction; thư mục bị Git theo dõi bị loại; policy `vault`; tệp bị giữ bởi tiến trình khác |
| **S07** | Không bật sparse; Nâng quyền trước khi tắt WSL; helper tự suy đường dẫn; `diskpart` qua stdin và luôn detach; không hủy khi đang compact; Docker chỉ thông tin; giải mã UTF-16 và UTF-8; thử trên bản thử, không trên distro thật |
| **S08** | 12 byte đúng; HKLM qua HKCU có hiệu lực hay không; `keep` bị chặn; không xóa `Run`; lịch sử nguyên tử; dịch vụ và tác vụ thật sự chỉ đọc; test chỉ trên mục thử |
| **S09** | Cổng tin cậy đủ ba điều kiện; bản phát hành thiếu băm nhúng bị từ chối; khóa ký không nằm trong repo hay log; cập nhật cần đồng ý, hoãn khi bận; hạ cấp dữ liệu bị chặn; gói luật không hạ `keep`; không telemetry; quy trình chỉ dừng ở bản nháp |

## 10. Phân loại phát hiện và điều kiện qua cổng

| Mức | Định nghĩa | Ví dụ | Xử lý |
| --- | --- | --- | --- |
| **S1 Nghiêm trọng** | Có thể mất hoặc hủy dữ liệu người dùng ngoài ý muốn; leo thang quyền; rò rỉ dữ liệu cá nhân; bỏ qua xác thực | Xóa hết các bản trùng; helper nhận đường dẫn; `purge` theo junction | **Chặn**. Bắt buộc sửa và kiểm định lại |
| **S2 Cao** | Vi phạm bất biến không mất dữ liệu ngay; kết quả sai quan trọng; hỏng dữ liệu có thể tái tạo; AC không có test | Index sai tổng dung lượng; AC thiếu test | Sửa trước cổng, hoặc Bùi duyệt ngoại lệ bằng CR |
| **S3 Trung bình** | Lệch spec nhẹ, thông báo tiếng Việt sai, thiếu log | Thông báo lộ mã lỗi | Lên kế hoạch sửa trong bước kế |
| **S4 Thấp** | Phong cách, ghi chú | Đặt tên | Ghi nhận |

**Điều kiện qua cổng:** tầng A: 0 S1, 0 S2 (hoặc có ngoại lệ Bùi duyệt), S3 có kế hoạch. Tầng B và C: 0 S1, 0 S2, mọi dòng «Bắt buộc» của ma trận S09 đạt, tỉ lệ mutation đạt ngưỡng đã chốt.

## 11. Mẫu phát hiện và báo cáo

**Mỗi phát hiện** lưu `docs/09-audit/findings/F-<số>.md`:

```
Mã: F-014   Mức: S2   Tầng: B   Lớp: L3 (X4)
Spec liên quan: S05 §7, S04 §6.3
Mô tả: <một đến hai câu>
Bằng chứng: <tệp:dòng, lệnh và kết quả, tên test>
Cách tái hiện: <các bước>
Hậu quả nếu bỏ qua: <đọc được bởi người không chuyên>
Đề xuất sửa: <không thực hiện>
Trạng thái: Mở | Đã sửa | Ngoại lệ (CR-nnn) | Không phải lỗi (giải thích)
```

**Báo cáo mỗi tầng** `docs/09-audit/reports/AUDIT-<tầng>-<ngày>.md` gồm: (1) kết luận một dòng Qua hay Không qua; (2) bảng số phát hiện theo mức; (3) ma trận AC → test → kết quả; (4) kết quả từng lớp L0 đến L9 kèm bằng chứng; (5) kết quả bảng điểm giao X1 đến X15; (6) kết quả kịch bản R1 đến R15; (7) tỉ lệ mutation; (8) những gì **không kiểm được** và vì sao; (9) danh sách việc cần Bùi chạy tay.

## 12. Quy trình thực hiện

1. **Chuẩn bị:** Bùi mở phiên kiểm định mới (mô hình khác người viết nếu được), tạo nhánh `audit/<tầng>-<ngày>`, **chỉ cho phép ghi trong `docs/09-audit/`**.
2. **Nạp ngữ cảnh** theo thứ tự ở mục 14 (không nạp lịch sử chat của người viết).
3. **Chạy máy:** `cargo xtask audit-all`, rồi ghi kết quả.
4. **Rà soát thủ công có bằng chứng:** L3, L4, L9, và bảng mục 9.
5. **Thử phá** (L5, mục 8), chỉ sandbox.
6. **Mutation** (L6) nếu tầng B hoặc C.
7. **Viết phát hiện và báo cáo.** Không sửa gì.
8. **Bàn giao:** Bùi đọc tóm tắt (một trang), giao các phát hiện S1, S2 cho phiên thực thi sửa.
9. **Đối chiếu độc lập:** Bùi dán báo cáo và bằng chứng cho Claude để đối chiếu từng phát hiện và từng dòng «Đạt» (xem mục 13).
10. **Kiểm định lại** chỉ các mục đã sửa, rồi Bùi ký qua cổng.

## 13. Vai trò của Claude (người đối chiếu thứ ba)

- **Tầng 0:** bộ spec đang ở dạng tài liệu do Claude viết, nên phần «tìm mâu thuẫn» của Antigravity chính là độc lập kiểm tra người viết spec. Claude sửa spec theo phát hiện đã duyệt.
- **Tầng A, B, C:** Claude đọc báo cáo và bằng chứng, chọn **khoảng 10% dòng «Đạt» ngẫu nhiên** (cộng mọi dòng thuộc S1 và bất biến) để yêu cầu bằng chứng gốc, và đọc mã các lệnh `audit-*`.
- Claude **không chạy được code trên máy của Bùi** nên không thay thế được L7 và L8.

## 14. Thứ tự nạp ngữ cảnh và cấu trúc thư mục

```
docs/09-audit/
  AUDIT-PLAN.md            # tài liệu này
  checklists/              # mục 5, 6, 8, 9 tách thành tệp kiểm riêng
  findings/                # F-001.md ...
  reports/                 # AUDIT-<tầng>-<ngày>.md, auto-<ngày>.json
```

Thứ tự nạp: `AGENTS.md`, `docs/00-charter.md`, `docs/STATE.md`, `docs/09-audit/AUDIT-PLAN.md`, spec của phạm vi kiểm, `docs/03-contracts/*`, ADR liên quan, CR, báo cáo từng bước `docs/05-reports/*`, rồi mới tới code.

## 15. Nhiệm vụ

- **AU-T01** Đặt tệp này vào repo, tách checklist từ mục 5, 6, 8, 9.
- **AU-T02** Dựng `audit-trace`, `audit-contracts`, `audit-invariants`, `audit-deps`, `audit-secrets`, `audit-mutants`, `audit-all` (mục 4), **với test riêng** cho từng lệnh (gồm cả ca vi phạm cố ý để lệnh phải báo đỏ). Bùi hoặc lượt đối chiếu đọc mã một lần.
- **AU-T03** Chạy **tầng 0** trên bộ spec hiện có (không cần code).
- **AU-T04** Chạy **tầng A** sau mỗi bước, trước G4.
- **AU-T05** Chạy **tầng B** sau S08 và S05b.
- **AU-T06** Chạy **tầng C** trước mỗi bản phát hành.
