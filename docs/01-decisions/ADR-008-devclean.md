# ADR-008: Dọn rác lập trình (Build artifacts và dependencies của dự án cũ)

- **Trạng thái:** Chấp nhận (Accepted) · Bước S06
- **Ngày:** 2026-11-17
- **Người quyết định:** Antigravity (NEXUS Orchestrator) & Bùi (Chủ sản phẩm)

---

## 1. Bối cảnh & Vấn đề

Các thư mục phụ thuộc và build artifact trong các dự án phát triển phần mềm (`node_modules`, `target`, `.venv`, `bin`/`obj`, `build`...) thường chiếm dung lượng khổng lồ trên ổ đĩa lập trình viên. Nhiều dự án đã hoàn thành hoặc không còn hoạt động trong nhiều tháng vẫn giữ lại hàng trăm nghìn tệp nhỏ và hàng chục GB dữ liệu.
Tuy nhiên, đây là chức năng dẫn tới xóa dữ liệu trực tiếp trên đĩa, đòi hỏi các rào chắn kỹ thuật khắt khe:
1. **Tránh xóa nhầm mã nguồn người dùng:** Các thư mục có tên như `build`, `dist`, `out` có thể chứa tài liệu hoặc mã nguồn do người dùng tự đặt tên. Phải có bằng chứng chắc chắn mới được xem là tệp tái tạo được.
2. **Bảo vệ kho Git:** Không được chạm vào các tệp mà người dùng đã cố ý commit và theo dõi trong Git (`tracked files`). Không được để thao tác kiểm tra làm thay đổi trạng thái của kho Git (`.git/index`).
3. **Hiệu năng I/O trên Windows:** Thư mục `node_modules` có thể chứa hàng trăm nghìn tệp nhỏ. Việc xóa hay sao chép từng tệp có thể mất hàng chục phút và làm đơ giao diện.
4. **An toàn hoàn tác & Khả năng khôi phục:** Phải luôn đi qua cơ chế hoàn tác hoặc cung cấp hướng dẫn lệnh cài đặt lại rõ ràng bằng tiếng Việt.
5. **Cấm tuyệt đối dùng AI/LLM phỏng đoán:** Việc nhận diện phải hoàn toàn dựa trên tập luật kinh nghiệm (*heuristics*) có kiểm chứng chặt chẽ.

---

## 2. Quyết định kiến trúc

### 2.1. Bảng nhận diện 8 Hệ sinh thái và Rào chắn tệp đánh dấu (Marker File)
Thư mục chỉ được xem là ứng viên dọn dẹp khi là **con trực tiếp** của thư mục chứa tệp đánh dấu hợp lệ:

| Hệ sinh thái | Tệp đánh dấu (Marker) | Thư mục dọn | Điều kiện & Độ tin cậy | Cách cài lại |
|---|---|---|---|---|
| **Node.js** | `package.json` | `node_modules` | **Cao** nếu có lockfile (`package-lock.json`, `yarn.lock`, `pnpm-lock.yaml`, `bun.lockb`); **Trung bình** nếu không có | `npm install` (hoặc yarn, pnpm) |
| **Node.js** | `package.json` | `.next`, `.nuxt`, `.turbo`, `.svelte-kit`, `.parcel-cache` | **Cao** | Chạy lại lệnh build/dev |
| **Node.js** | `package.json` | `dist`, `build`, `out` | **Trung bình**, **CHỈ KHI tên nằm trong `.gitignore`** | `npm run build` |
| **Rust** | `Cargo.toml` | `target` | **Cao** | `cargo build` |
| **Python** | `pyproject.toml`, `requirements.txt`, `setup.py`, `Pipfile` | `.venv`, `venv` | **Cao** nếu có tệp phụ thuộc; **BẮT BUỘC có `pyvenv.cfg` bên trong** | `python -m venv` rồi `pip install` |
| **Python** | Như trên | `__pycache__`, `.pytest_cache`, `.mypy_cache`, `.ruff_cache`, `.tox` | **Cao** | Tự tái tạo khi chạy |
| **.NET** | `*.csproj`, `*.sln` | `bin`, `obj` | **Cao** | `dotnet build` |
| **Maven** | `pom.xml` | `target` | **Cao** | `mvn package` |
| **Gradle** | `build.gradle`, `build.gradle.kts` | `build`, `.gradle` | **Cao** | `gradle build` |

- Thư mục lồng nhau trong một cây ứng viên chỉ tính **thư mục ngoài cùng (outermost)**.
- Phân tích `.gitignore` tối thiểu: khớp các dòng `name`, `/name`, `name/`, `/name/`.

### 2.2. Tính toán độ cũ dự án (Inactivity Calculation)
- **Độ cũ** = Thời gian hiện tại trừ mốc sửa đổi mới nhất (`MAX(modified_at)`) trong số các tệp mã nguồn thuộc dự án, **loại trừ** mọi thư mục ứng viên và `.git/objects`, gộp với thời gian sửa của `.git/logs/HEAD`.
- Ngưỡng mặc định: **90 ngày** (cấu hình từ 30 đến 365 ngày).
- Tận dụng SQLite index sẵn có (S01/S02) để truy vấn khoảng tiền tố trên `dir.path`, không quét lại đĩa. Trước khi lập kế hoạch, đọc lại trực tiếp tệp đánh dấu từ đĩa.

### 2.3. Quy trình kiểm tra Git an toàn (Safe Git Inspection)
- Biến môi trường bắt buộc: `GIT_OPTIONAL_LOCKS=0` (ngăn Git tự động ghi đè hay cập nhật `.git/index`).
- Giới hạn tiến trình: Tối đa 2 tiến trình Git song song, timeout 20 giây mỗi dự án.
- Lệnh được phép: `git status --porcelain`, `git ls-files <dir>`, `git rev-parse --show-toplevel`. Cấm mọi lệnh Git khác.
- Dự án `dirty` (có thay đổi chưa commit): **Loại bỏ hoàn toàn, không đề xuất**.
- Thư mục ứng viên có tệp bị Git theo dõi (`git ls-files` trả về kết quả): **Loại bỏ hoàn toàn**.
- Kho Git hỏng hoặc timeout: gán trạng thái `no_git` hoặc `timeout`, hạ độ tin cậy một bậc nhưng không làm dừng lượt quét.

### 2.4. Cơ chế di chuyển & Dọn dẹp qua Hàng rào S04
- **Đổi tên vào Kho cách ly (`policy = vault`):** Di chuyển thư mục vào kho cách ly NTFS bằng đổi tên (`MoveFileExW` / `rename`), diễn ra tức thì dù có 200.000 tệp con, bảo toàn khả năng `undo` tức thì.
- **Cấm dùng Thùng rác (Recycle Bin):** Do kích thước thư mục dev thường vượt quá giới hạn Thùng rác Windows (mặc định 512 MiB).
- **Giải phóng ngay (`purge`):** Người dùng có thể chọn giải phóng ngay: di chuyển vào kho rồi kích hoạt tác vụ `purge` nền có hỗ trợ hủy và yêu cầu hộp thoại xác nhận rõ ràng.
- **Bảo vệ Junction / Symlink:** Khi purge cây thư mục (như pnpm store link), chỉ xóa bản thân reparse point / link, tuyệt đối không duyệt theo liên kết để xóa thư mục đích bên ngoài.
- **Điều kiện tiên quyết (`preconditions`):** Lưu lại `{path, size, modified_at}` của tệp đánh dấu để bảo đảm dự án vẫn còn nguyên vẹn trước khi dọn.

---

## 3. Hệ quả & Lợi ích

- **Ưu điểm:**
  - Giải phóng hàng chục GB dung lượng đĩa cho lập trình viên một cách an toàn tuyệt đối.
  - Tốc độ xử lý tức thì nhờ cơ chế đổi tên nguyên tử vào kho cách ly.
  - Hoàn toàn độc lập, không phụ thuộc vào kết nối mạng hay mô hình AI/LLM.
  - Bảo vệ 100% kho Git và dữ liệu chưa commit của người dùng.
- **Nhược điểm:**
  - Cần chạy thêm tiến trình Git kiểm tra (được bù đắp bằng timeout 20s và giới hạn 2 luồng).
  - Dự án không có Git hoặc thiếu lockfile sẽ yêu cầu người dùng xác nhận thủ công (độ tin cậy trung bình).
