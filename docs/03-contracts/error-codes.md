# Contract Mã lỗi hệ thống (`error-codes`)

- **Trạng thái:** Hiệu lực (Cập nhật S04-T01 · 2026-11-16)
- **Định dạng chuẩn:** `E-<KHU>-<NNN>` theo [07-conventions.md](../07-conventions.md).

| Mã | Module | Ý nghĩa | Cách xử lý chuẩn |
|---|---|---|---|
| `E-IDX-001` | `storage_core::db` | Đường dẫn DB là đường dẫn mạng (`UNC` / `\\?\UNC\...`) hoặc nằm ngoài thư mục dữ liệu cục bộ của app | Từ chối mở/tạo DB ngay lập tức (Bất biến 3) |
| `E-IDX-002` | `storage_core::db` | Phiên bản schema SQLite (`PRAGMA user_version`) không khớp bản hỗ trợ (`1`, `2` hoặc `3`) | Báo lỗi rõ ràng, không tự động sửa/xóa DB |
| `E-IDX-003` | `storage_core::scan` / Tauri state | Đang có phiên quét chạy trên `volume` này | Từ chối khởi chạy trùng phiên, trả thông báo trạng thái |
| `E-IDX-004` | `storage_core::db` / `query` | Không tìm thấy bản ghi `volume` (ví dụ khóa ổ không tồn tại hoặc không hợp lệ) | Chuẩn hóa khóa ổ hoặc báo chưa có ổ tương ứng |
| `E-IDX-005` | `storage_core::scan` | Phiên quét bị hủy qua `CancelToken` / `cancel-<id>.tmp` | Dọn tệp `.new` qua `appdata`, giữ nguyên bản DB cũ (không fallback) |
| `E-IDX-006` | `storage_core::db` / `writer` / `rollup` | Lỗi I/O hoặc lỗi ghi/hoán đổi SQLite (ví dụ hết dung lượng đĩa, khóa DB) | Hủy transaction, dọn tệp `.new` qua `appdata`, giữ nguyên bản cũ |
| `E-IDX-007` | `storage_core::query` / Tauri | Chưa có bản index hoàn chỉnh (`scan_state != 'complete'` hoặc tệp `vol_<id>.db` chưa tồn tại) | Giao diện nhắc người dùng chạy quét lần đầu hoặc tự chuyển trạng thái chờ quét |
| `E-APP-001` | `storage_core::appdata` | `appdata` từ chối xóa do đường dẫn nằm ngoài thư mục dữ liệu index, không phải tệp thường, hoặc sai đuôi (chỉ cho phép `.new`, `.tmp`) | Tuyệt đối không gọi xóa; trả lỗi về lớp gọi |
| `E-HLP-001` | App helper launcher | Người dùng từ chối hộp thoại UAC | Dọn tệp tạm, tự chuyển về quét thường (`TraversalSource`) |
| `E-HLP-002` | App helper launcher | Không tìm thấy `elevated-helper.exe` cạnh ứng dụng | Tự chuyển về quét thường (`TraversalSource`) |
| `E-HLP-003` | App helper launcher | Helper thoát với mã lỗi khác `0` và khác `6` (kèm mã thoát) | Dọn `.new` qua `appdata`, tự chuyển về quét thường |
| `E-HLP-004` | App helper watcher | Quá 30 giây không có tiến độ từ helper | Dọn `.new` qua `appdata`, tự chuyển về quét thường |
| `E-HLP-005` | App helper verifier | Kiểm tra DB do helper tạo không đạt (`user_version != 2`, thiếu gốc, lệch `result`) | Dọn `.new` qua `appdata`, tự chuyển về quét thường |
| `E-HLP-006` | App helper watcher | Helper tự tắt vì nhàn rỗi (10 phút) | Đánh dấu `helper_state = idle_timeout`; lần sau yêu cầu UAC mới |
| `E-MFT-001` | `storage_core` / `elevated-helper` | Ổ không phải NTFS cố định | Không gọi helper; tự chuyển về quét thường |
| `E-MFT-002` | `elevated-helper` / `MftSource` | Không đọc được MFT (BitLocker khóa, từ chối truy cập, boot sector sai) | Helper thoát `5`; app tự chuyển về quét thường |
| `E-MFT-003` | `elevated-helper` / `MftSource` | Dữ liệu không nhất quán: bản ghi mồ côi quá 1% số tệp sau một lần thử lại | Helper thoát `5`; app tự chuyển về quét thường |
| `E-USN-001` | `storage_core::delta` | Nhật ký USN Journal chưa bật trên ổ đĩa | Quét lại toàn phần bằng S02 mỗi lần làm mới |
| `E-USN-002` | `storage_core::delta` | Con trỏ USN không còn hợp lệ (nhật ký bị ghi đè hoặc đổi Journal ID) | Kích hoạt quét lại toàn phần (S02) |
| `E-USN-003` | `storage_core::delta` | Lô delta vượt ngưỡng (>200.000 bản ghi hoặc >5% số mục) | Kích hoạt quét lại toàn phần (S02) |
| `E-USN-004` | `storage_core::delta` | Bản ghi delta có thư mục cha không xác định (không nhất quán) | Rollback giao dịch, kích hoạt quét lại toàn phần |
| `E-USN-005` | `storage_core::delta` | Sự kiện USN liên quan đến hardlink | Đặt `dirty_hardlinks = 1`, kích hoạt quét lại toàn phần |
| `E-PIPE-001` | App pipe auth | Xác thực kết nối Named Pipe thất bại (sai PID hoặc exe không phải helper) | Đóng kết nối ngay, ghi log, chuyển về quét thường |
| `E-PIPE-002` | IPC framed codec | Khung vượt giới hạn 8 MiB hoặc chuỗi JSON UTF-8 không hợp lệ | Đóng kết nối ngay |
| `E-PIPE-003` | App pipe client | Helper không phản hồi lệnh trong vòng 30 giây | Dừng helper, đóng kết nối, chuyển về quét thường |
| `E-QUA-001` | `storage_core::action` | Mục bị hàng rào an toàn (`guard`) chặn (thư mục hệ thống, Program Files, gốc ổ, v.v.) | Từ chối mục, báo lý do tiếng Việt trong danh sách `blocked` |
| `E-QUA-002` | `storage_core::action` | Không tạo được Kho cách ly trên ổ này (ví dụ ổ chỉ đọc, ổ di động không có quyền) | Từ chối mục trên ổ này, không sao chép |
| `E-QUA-003` | `storage_core::action` | Mục đã bị thay đổi từ lúc lập kế hoạch (kích thước, mtime, hoặc bị xóa bên ngoài) | Đánh dấu mục `failed`, lô tiếp tục |
| `E-QUA-004` | `storage_core::action` | Băm kế hoạch `plan_hash` không khớp với kế hoạch đã duyệt | Từ chối thực thi toàn bộ lô |
| `E-QUA-005` | `storage_core::action` | Kế hoạch hết hạn (>10 phút) hoặc không tồn tại trong bộ nhớ tạm | Yêu cầu người dùng lập kế hoạch chạy thử lại |
| `E-QUA-006` | `storage_core::action` | Lệnh `purge` bị từ chối: đường dẫn nằm ngoài kho hoặc thiếu tham số xác nhận | Tuyệt đối không xóa; trả lỗi |
| `E-QUA-007` | `storage_core::action` | Đích hoàn tác đã bị chiếm bởi tệp/thư mục khác | Khôi phục với tên hậu tố `(khôi phục)`, không bao giờ ghi đè |
| `E-QUA-008` | `storage_core::action` | Tệp hoặc thư mục đang bị tiến trình khác khóa | Đánh dấu mục `failed`, lô tiếp tục, không thử lại vô hạn |
| `E-QUA-009` | `storage_core::action` | Không xác nhận được mục đã vào Thùng rác sau khi gửi (`unverified`) | Đánh dấu `status = unverified`, cảnh báo trên UI |
| `E-QUA-010` | `storage_core::action` | Thao tác di chuyển hoặc xóa chéo ổ đĩa bị từ chối | Tuyệt đối từ chối thao tác chéo ổ |
| `E-QUA-011` | `storage_core::action` | Điều kiện tiên quyết (`preconditions`) không thỏa: bản giữ lại của nhóm trùng bị mất hoặc thay đổi | Hủy toàn bộ lô dọn dẹp, không chuyển tệp |
| `E-DUP-001` | `storage_core::dedupe` | Lựa chọn sẽ xóa hết các bản của một nhóm tệp trùng | Chặn thao tác, buộc giữ lại ít nhất 1 bản |
| `E-DUP-002` | `storage_core::dedupe` | Thành viên của nhóm đã đổi hoặc mất khi lập kế hoạch | Đánh dấu lỗi cho nhóm đó, nhóm khác tiếp tục |
| `E-DUP-003` | `storage_core::dedupe` | Đang có lượt quét tệp trùng chạy trên ổ này | Từ chối bắt đầu lượt chạy mới |
| `E-DUP-004` | `storage_core::dedupe` | Ổ chưa có index hoàn chỉnh (kèm E-IDX-007) | Yêu cầu quét chỉ mục trước |
| `E-DEV-001` | `storage_core::devclean` | Ổ chưa có index hoàn chỉnh (kèm E-IDX-007) | Yêu cầu quét chỉ mục ổ đĩa trước khi dò rác lập trình |
| `E-DEV-002` | `storage_core::devclean` | `git` hết hạn 20 giây cho một dự án | Không dừng lượt quét, hạ độ tin cậy của dự án xuống một bậc |
| `E-DEV-003` | `storage_core::devclean` | Mục chọn không còn là ứng viên (dự án hoạt động lại, tệp đánh dấu mất, thư mục đã đổi) | Đánh dấu lỗi cho mục đó, các mục khác vẫn tiếp tục lập kế hoạch |
| `E-WSL-001` | `storage_core::wsl` | Không có WSL hoặc không có bản phân phối WSL2 | Thông báo người dùng cần cài đặt hoặc nâng cấp WSL2 |
| `E-WSL-002` | `storage_core::wsl` | Không tìm thấy đĩa ảo hoặc tệp không phải VHDX hợp lệ | Chặn kế hoạch, không cho phép compact |
| `E-WSL-003` | `storage_core::wsl` | Đĩa là sparse, cần chuyển về thường trước | Hướng dẫn người dùng chuyển về non-sparse trước khi compact |
| `E-WSL-004` | `storage_core::wsl` | Không đủ dung lượng trống trên ổ chứa đĩa ảo | Yêu cầu tối thiểu `max(2 GiB, 5% kích thước đĩa)` để chạy an toàn |
| `E-WSL-005` | `storage_core::wsl` | `wsl --shutdown` thất bại hoặc đĩa chưa nhả sau 20 giây | Hủy quy trình, tuyệt đối chưa gọi `diskpart` |
| `E-WSL-006` | `storage_core::wsl` | Phân tích thất bại (bản phân phối không khởi động được) | Báo lỗi phân tích, cho phép bỏ qua bước ước tính |
| `E-WSL-007` | `elevated-helper` | `diskpart` thất bại trong khi attach hoặc compact | Luôn chạy `detach vdisk` sau cùng, báo lỗi rõ ràng |
| `E-WSL-008` | `storage_core::wsl` | Kiểm tra sau thất bại (chữ ký sai, kích thước tăng, tệp bị khóa) | Cảnh báo trạng thái đĩa sau khi chạy helper |
| `E-WSL-009` | `storage_core::wsl` | Người dùng từ chối UAC | Hủy quy trình, giữ nguyên trạng thái không tắt WSL |
| `E-WSL-010` | `elevated-helper` | Helper từ chối (registry không khớp, tên tệp không đúng `ext4.vhdx`, cờ sparse/reparse) | Chặn đứng hành vi giả mạo đường dẫn |
| `E-STU-001` | `storage_core::startup` | Mục được bảng tri thức gắn `keep`, bị chặn tắt hoàn toàn | Khóa cứng mục bảo mật, âm thanh, bộ gõ |
| `E-STU-002` | `storage_core::startup` | Không đọc hoặc ghi được registry (thiếu quyền, khóa lạ, chính sách nhóm) | Báo lỗi tiếng Việt chi tiết |
| `E-STU-003` | `storage_core::startup` | Trạng thái đã đổi từ lúc hiển thị (`expected_state` không khớp) | Ngăn ngừa xung đột ghi đè trạng thái |
| `E-STU-004` | `storage_core::startup` | Mục HKLM không tắt được (cờ HKCU không có hiệu lực trên phiên bản Windows này) | Đặt mục là chỉ-đọc, hướng dẫn người dùng |
| `E-STU-005` | `storage_core::startup` | Không hoàn tác được (mục hoặc khóa không còn tồn tại trên hệ thống) | Báo lỗi khi hoàn tác mục đã biến mất |
| `E-DUPX-001` | `storage_core::dedupe_cross` | Ổ bị từ chối (ổ mạng, không phải ổ cục bộ, ổ rời chưa chọn tường minh) | Từ chối bắt đầu lượt quét |
| `E-DUPX-002` | `storage_core::dedupe_cross` | Ổ đã đổi (số serial khác) hoặc không còn gắn | Không thay đổi gì trên ổ đó, các ổ khác tiếp tục |
| `E-DUPX-003` | `storage_core::dedupe_cross` | Ổ chưa có index hoàn chỉnh (kèm E-IDX-007) | Yêu cầu quét chỉ mục ổ đĩa trước |
| `E-DUPX-004` | `storage_core::dedupe_cross` | Nhóm chỉ còn bản giữ trên ổ rời, cần người dùng chọn tường minh | Đánh dấu nhóm `needs_choice`, yêu cầu chọn rõ ràng |
| `E-DUPX-005` | `storage_core::dedupe_cross` | Đang có lượt chạy quét xuyên ổ khác | Chặn chạy đồng thời hai phiên quét xuyên ổ |
| `E-BRW-001` | `storage_core::browser` | Trình duyệt (họ này) đang chạy, không dọn | Thông báo người dùng đóng hẳn trình duyệt và bấm kiểm tra lại |
| `E-BRW-002` | `storage_core::browser` | Không nhận diện được hồ sơ hợp lệ (thiếu `Preferences`, cấu trúc lạ) | Bỏ qua hồ sơ hỏng, không dọn dẹp |
| `E-BRW-003` | `storage_core::browser` | Mục chọn không còn hợp lệ khi lập kế hoạch (thư mục đã đổi hoặc mất) | Đánh dấu lỗi cho mục đó, kế hoạch tiếp tục với các mục còn lại |
| `E-BRW-004` | `storage_core::browser` | Đường dẫn nằm ngoài danh sách cho phép (Allowlist) | Tuyệt đối từ chối lập kế hoạch, ghi log cảnh báo an toàn |
| `E-UNI-001` | `storage_core::uninstall` | Ứng dụng bị chặn (`NoRemove = 1`, WebView2 Runtime, chính MyOffice/Omniclean) | Không cho phép gỡ qua Omniclean, giải thích lý do rõ ràng |
| `E-UNI-002` | `storage_core::uninstall` | Không phân tích được lệnh gỡ (không tìm thấy tệp `.exe` thực tế, chuỗi rỗng) | Chặn lập kế hoạch gỡ, hướng dẫn gỡ qua Windows Settings |
| `E-UNI-003` | `storage_core::uninstall` | Lệnh gỡ dùng trình thông dịch script (`cmd`, `powershell`, `wscript`, `mshta`, `rundll32`, `regsvr32`) | Chặn tuyệt đối để phòng ngừa thực thi mã độc |
| `E-UNI-004` | `storage_core::uninstall` | Không khởi chạy được trình gỡ (kể cả người dùng từ chối UAC) | Ghi nhật ký `failed_to_start`, thông báo rõ cho người dùng |
| `E-UNI-005` | `storage_core::uninstall` | Gỡ chưa hoàn tất hoặc bị hủy (khóa Uninstall vẫn còn sau khi trình gỡ thoát) | Đặt trạng thái `not_completed`, không tự quét tàn dư trừ khi xác nhận thủ công |
| `E-UNI-006` | `storage_core::uninstall` | Mục tàn dư nằm ngoài vị trí cho phép hoặc thuộc thư mục hệ thống nguy hiểm | Từ chối lập kế hoạch S04 |
| `E-UNI-007` | `storage_core::uninstall` | Kế hoạch gỡ đã hết hạn (>10 phút) hoặc `plan_hash` không khớp | Yêu cầu lập lại kế hoạch mới |
