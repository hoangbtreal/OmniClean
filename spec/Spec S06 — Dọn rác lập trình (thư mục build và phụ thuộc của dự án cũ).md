# Spec S06 — Dọn rác lập trình (thư mục build và phụ thuộc của dự án cũ)

Phiên bản 1 · Trạng thái: **Draft** · 12/11/2026 · Chế độ quy trình: **ĐẦY ĐỦ** (G1 đến G5, vì xóa dữ liệu trên đĩa)

**Điều kiện đóng băng (G2):** B0, S00, S01, S04 đã qua G5; `B0-survey.md` cho biết màn « Dọn dẹp Lập trình » và bộ luật hiện có của app. **Không có việc cần Bùi quyết định:** các lựa chọn mặc định ở mục 5 là giả định đã chọn, không đồng ý mục nào thì gạch bỏ.

```
---
id: S06
version: 1
status: draft
depends_on: [B0, S00, S01, S04]
mode: full
acceptance: [S06-AC-01, S06-AC-02, S06-AC-03, S06-AC-04, S06-AC-05, S06-AC-06, S06-AC-07, S06-AC-08, S06-AC-09, S06-AC-10, S06-AC-11, S06-AC-12, S06-AC-13, S06-AC-14]
files_allowed:
  - crates/storage-core/**
  - xtask/src/**
  - tools/fixtures/**
  - Cargo.toml (gốc: không dự kiến thêm crate mới)
  - docs/01-decisions/ADR-008-devclean.md
  - docs/03-contracts/tauri-commands.md
  - docs/03-contracts/error-codes.md
  - docs/05-reports/S06-*
  - <tệp Tauri đăng ký lệnh, điền từ B0-survey>
  - <tệp màn Dọn dẹp Lập trình hiện có, điền từ B0-survey>
files_forbidden:
  - crates/elevated-helper/**
  - mọi tệp khác của code hiện có
invariants: [1, 2, 3, 4, 6, 7, 8]
---
```

## 2. Mục tiêu

Tìm các dự án lập trình «đã lâu không đụng tới», tách phần **tái tạo được** (`node_modules`, `target`, `.venv`...) và dọn qua lớp hành động của S04. Đây là tính năng thay cho «Local AI» ban đầu: **luật kinh nghiệm (*heuristic*, quy tắc viết tay) có kiểm chứng**, không dùng mô hình ngôn ngữ. Giải phóng dung lượng lớn mà vẫn hoàn tác được và luôn nói rõ cách cài lại.

## 3. Phạm vi

**Làm:** nhận diện dự án và thư mục tái tạo được từ index (S01); tính «độ cũ»; kiểm tra Git; xếp độ tin cậy; lập kế hoạch dọn qua `action::plan` (S04) với chính sách `vault`; tùy chọn « giải phóng ngay » bằng `purge`; hiển thị lệnh khôi phục; nối vào màn «Dọn dẹp Lập trình» hiện có.

**Không làm:** cache toàn cục của công cụ (kho npm, `~/.cargo/registry`, cache pip, cache Gradle), Docker, thư mục dự án game (Unity, Unreal); sửa hay xóa bất kỳ tệp nằm ngoài thư mục tái tạo được; chạy lệnh cài lại thay người dùng; dùng AI/LLM.

## 4. Phụ thuộc

S01 (index có `total_size`, `total_files`), S04 (`plan`, `execute`, `purge`, hàng rào, `preconditions`, purge nền có hủy). Không dự kiến thêm crate: gọi `git` bằng `std::process::Command`.

## 5. Thiết kế và quyết định (ghi vào ADR-008)

```
index (S01) ─► tìm thư mục ứng viên + tệp đánh dấu cạnh bên ─► độ cũ ─► kiểm tra Git ─► độ tin cậy
  ─► chọn ─► action::plan(kind = devclean, policy = vault, preconditions) ─► S04 execute
  ─► (tùy chọn) purge để giải phóng ngay
```

| Quyết định | Lý do |
| --- | --- |
| **Chuyển vào Kho cách ly bằng đổi tên** thay vì xóa thẳng | Đổi tên thư mục cùng ổ là tức thì dù có hàng trăm nghìn tệp nhỏ; bản đầu ghi «xóa thẳng vì quá nhiều tệp» chỉ đúng với sao chép. Còn được hoàn tác tức thì |
| Chính sách cố định `vault`, **không dùng Thùng rác** | Thư mục dự án thường lớn hơn giới hạn `recycle_cap_bytes` (mặc định 512 MiB) và làm đầy Thùng rác Windows |
| Muốn giải phóng dung lượng thì **purge** sau đó, cùng một lần xác nhận | Chuyển vào kho không trả lại dung lượng; người dùng chọn «chuyển vào kho» hay «giải phóng ngay» |
| Nhận diện **chỉ khi có tệp đánh dấu cạnh bên** (§5, bảng định nhận diện) | Tên như `build`, `dist` quá chung, dễ xóa nhầm thư mục của người dùng |
| «Dự án cũ» tính từ **tệp nguồn**, không từ `package.json` | Có người sửa code hàng ngày mà không đụng `package.json` |
| Thêm tín hiệu từ `.git/logs/HEAD`; **bỏ qua** `.git/objects` | Commit, checkout, pull cập nhật `HEAD`; `gc` ghi lại `objects` làm sai lệch |
| `git status` chạy với `GIT_OPTIONAL_LOCKS=0`, hạn 20 giây, tối đa 2 tiến trình song song | Mặc định `git status` có thể ghi lại `.git/index`; chặn để không thay đổi kho |
| Thư mục có tệp bị Git theo dõi: **không bao giờ đề xuất** | Đó là nội dung người dùng cố ý commit |
| Không tự dọn `venv` nếu không có `pyvenv.cfg` bên trong | Đó mới chắc là môi trường ảo thật |
| Kết quả giữ trong bộ nhớ, phân trang | Số dự án nhỏ (tối đa vài chục nghìn); không cần DB riêng |

**Bảng nhận diện (điều kiện bắt buộc: tệp đánh dấu nằm cùng thư mục cha với thư mục cần dọn):**

| Hệ sinh thái | Tệp đánh dấu | Thư mục dọn | Độ tin cậy | Cách cài lại |
| --- | --- | --- | --- | --- |
| Node | `package.json` | `node_modules` | cao nếu có `package-lock.json`, `yarn.lock`, `pnpm-lock.yaml` hoặc `bun.lockb`; không có thì trung bình | `npm install` (hoặc yarn, pnpm) |
| Node | `package.json` | `.next`, `.nuxt`, `.turbo`, `.svelte-kit`, `.parcel-cache` | cao | chạy lại lệnh build/dev |
| Node | `package.json` | `dist`, `build`, `out` | trung bình, **chỉ khi tên nằm trong `.gitignore`** | `npm run build` |
| Rust | `Cargo.toml` | `target` | cao | `cargo build` |
| Python | `pyproject.toml`, `requirements.txt`, `setup.py`, `Pipfile` | `.venv`, `venv` (phải có `pyvenv.cfg` bên trong) | cao nếu có tệp khai báo phụ thuộc, không có thì trung bình | `python -m venv` rồi `pip install` |
| Python | như trên | `__pycache__`, `.pytest_cache`, `.mypy_cache`, `.ruff_cache`, `.tox` | cao | tự tái tạo khi chạy |
| .NET | `*.csproj` hoặc `*.sln` | `bin`, `obj` | cao | `dotnet build` |
| Maven | `pom.xml` | `target` | cao | `mvn package` |
| Gradle | `build.gradle` hoặc `build.gradle.kts` | `build`, `.gradle` | cao | `gradle build` |

Thư mục dọn **phải là con trực tiếp** của thư mục có tệp đánh dấu (monorepo có nhiều tệp đánh dấu thì mỗi cái tính riêng). Thư mục lồng trong một thư mục ứng viên khác chỉ tính thư mục ngoài cùng. `.gitignore` được đọc ở mức tối thiểu: khớp các dòng `tên`, `/tên`, `tên/`, `/tên/`; không xử lý ký tự đại diện.

**Độ cũ của dự án** = ngày sửa mới nhất trong các tệp thuộc dự án **trừ** mọi thư mục ứng viên và `.git/objects`, gộp với thời gian sửa `.git/logs/HEAD`. Ngưỡng mặc định **90 ngày** (cấu hình 30 đến 365). Tính từ index bằng truy vấn khoảng tiền tố trên `dir.path` (không duyệt lại đĩa); trước khi đề xuất, **đọc lại trực tiếp** thời gian sửa của tệp đánh dấu và `.git/logs/HEAD`.

**Trạng thái Git** của dự án: `clean`, `dirty` (có thay đổi chưa commit), `no_git` (không phải kho Git hoặc chưa cài Git), `timeout`. **Dự án `dirty` bị coi là đang làm dở, không đề xuất** (người dùng có thể bật «hiện cả dự án đang hoạt động»). `no_git` và `timeout` hạ độ tin cậy một bậc. Dự án được đề xuất khi: đủ cũ, không `dirty`, độ tin cậy cao hoặc trung bình. Mục **cao** được chọn sẵn; **trung bình** không chọn sẵn và hiện cảnh báo.

**Loại trừ cứng:** thư mục ứng viên có bất kỳ tệp nào bị Git theo dõi (kiểm bằng `git ls-files` trên thư mục đó; không có Git thì không thể kiểm nên chỉ đề xuất tên không nhập nhằng: `node_modules`, `target` có `Cargo.toml` hay `pom.xml`, `__pycache__`, `.venv` có `pyvenv.cfg`); thư mục là reparse point; vị trí bị hàng rào S04 chặn; thư mục nằm trong Kho cách ly hoặc thư mục dữ liệu của app.

## 6. Contract

### 6.1 API Rust (`storage-core::devclean`, đồng bộ)

```
pub fn devclean_scan(volume_key: &str, opts: DevOptions, cancel: &CancelToken,
                     on_progress: &dyn Fn(DevProgress)) -> Result<DevRunSummary, DevError>;
pub fn devclean_projects(run_id: i64, page: Page, sort: DevSort) -> Result<Vec<DevProject>, DevError>;
pub fn devclean_make_plan(run_id: i64, selection: &[DevSelection]) -> Result<Plan, DevError>;  // gọi action::plan
```

`DevOptions`: `inactive_days` (90), `ecosystems` (mặc định tất cả), `include_active` (false), `git` (true). `DevProject`: `root`, `ecosystem`, `last_activity`, `git_state`, `artifacts[]` gồm `rel_path`, `bytes`, `files`, `confidence`, `restore_cmd`, `warnings[]`, và `total_bytes`. `DevSelection`: `project_root` + `rel_paths[]`.

`devclean_make_plan` tạo `PlanRequest` với `kind = devclean`, `policy = vault`, `paths` là các thư mục đã chọn (đường dẫn tuyệt đối), và `preconditions` là `{path, size, modified_at}` của **tệp đánh dấu** của từng dự án (để đảm bảo dự án còn đó và cài lại được).

### 6.2 Lệnh Tauri và sự kiện

| Lệnh | Tham số | Trả về |
| --- | --- | --- |
| `devclean_scan_start` | `volume`, `inactive_days?`, `include_active?` | `{run_id}` |
| `devclean_scan_cancel` | `run_id` | `ok` |
| `devclean_projects` | `run_id`, `page`, `sort` | danh sách dự án |
| `devclean_make_plan` | `run_id`, `selection` | `Plan` (của S04) |

Sự kiện `devclean://progress`: `{run_id, phase, projects_found, done, total}` với `phase` là `discover`, `activity`, `git`; tối đa 10 lần mỗi giây. Thực hiện, hoàn tác và xóa vĩnh viễn dùng `action_*` của S04 (`action_purge` với `confirm`).

### 6.3 Mã lỗi

| Mã | Ý nghĩa |
| --- | --- |
| E-DEV-001 | Ổ chưa có index hoàn chỉnh (kèm E-IDX-007) |
| E-DEV-002 | `git` hết hạn 20 giây cho một dự án (không dừng lượt quét, chỉ hạ độ tin cậy) |
| E-DEV-003 | Mục chọn không còn là ứng viên (dự án hoạt động lại, tệp đánh dấu mất, thư mục đã đổi) |

## 7. Hành vi

**Quét (`devclean_scan`):**

1. Đọc danh sách `dir` có tên thuộc bảng thư mục dọn (đệm tên không phân biệt hoa thường); với mỗi ứng viên kiểm tra thư mục cha có tệp đánh dấu tương ứng trong `entry`. Không có index hoàn chỉnh: E-DEV-001.
2. Giữ thư mục ngoài cùng; gộp theo thư mục dự án.
3. Tính `bytes` và `files` từ `total_size`, `total_files` của index; tính độ cũ (mục 5).
4. Với dự án đủ cũ, chạy kiểm tra Git (nếu bật): `git status --porcelain`, và `git ls-files` trên từng thư mục ứng viên. Lệnh chạy với `GIT_OPTIONAL_LOCKS=0` và thư mục làm việc là gốc dự án.
5. Xếp độ tin cậy, lập cảnh báo và dòng «cách cài lại» bằng tiếng Việt. Sắp theo `total_bytes` giảm dần.

**Lập kế hoạch (`devclean_make_plan`):** với mỗi mục đã chọn, đọc lại trực tiếp: thư mục còn đó, tệp đánh dấu còn đó, dự án vẫn đủ cũ và không `dirty`. Không đạt: E-DEV-003 cho mục đó, mục khác vẫn đi tiếp. Rồi gọi `action::plan`.

**Thực hiện:** người dùng xem kế hoạch của S04 (số thư mục, byte, cảnh báo, lệnh cài lại). Họ chọn **«Chuyển vào kho»** (hoàn tác được, chưa trả dung lượng) hoặc **«Giải phóng ngay»** (chuyển vào kho rồi `purge` ngay trong cùng lượt, cần xác nhận nêu rõ số byte sẽ giải phóng và rằng thao tác này không hoàn tác được, nhưng có thể cài lại bằng lệnh đã hiện).

## 8. Lỗi và trường hợp biên

- **Dev server, trình soạn thảo hoặc antivirus đang giữ tệp** trong thư mục: đổi tên thất bại (E-QUA-008), báo bằng tiếng Việt: «đang được sử dụng, hãy đóng trình soạn thảo hoặc máy chủ dev rồi thử lại». Không xóa dở.
- **pnpm và các công cụ tạo junction hoặc symlink** trong `node_modules`: chỉ đổi tên thư mục ngoài cùng. `purge` phải xóa **chính liên kết**, không bao giờ đi theo để xóa thư mục đích bên ngoài (xem AC-09).
- Đường dẫn trên 260 ký tự (rất phổ biến trong `node_modules` lồng sâu): phải đúng.
- Dự án nằm trong thư mục OneDrive: S04 hiện cảnh báo `cloud_sync` và đòi xác nhận cao hơn (xóa có thể đồng bộ lên đám mây).
- Kho Git hỏng hoặc `git` báo lỗi: `git_state = no_git`, hạ độ tin cậy, không dừng lượt quét.
- Git chạy quá 20 giây (kho rất lớn): E-DEV-002, `timeout`, hạ độ tin cậy.
- Sao chép hoặc tải dự án về làm mốc thời gian sửa bị đặt lại: độ cũ sai; bù bằng tín hiệu `.git/logs/HEAD` nếu có.
- Hai dự án dùng chung một `node_modules` ở thư mục cha (monorepo): chỉ đề xuất khi tất cả dự án con đều đủ cũ; không thì ghi cảnh báo và hạ xuống trung bình.
- Index cũ: trước khi lập kế hoạch luôn đọc lại trực tiếp; khác nhiều so với index thì thông báo «đã thay đổi, hãy làm mới».

## 9. An toàn

- **Bất biến 1 và 2:** mọi xóa đều qua S04; S06 không gọi hàm xóa nào. Ngoại lệ của charter cho thư mục tái tạo được được thể hiện bằng tùy chọn «giải phóng ngay» (`purge` có xác nhận), mặc định vẫn là chuyển vào kho.
- **Chỉ dọn thư mục tái tạo được nằm cạnh tệp đánh dấu.** Không bao giờ dọn tên chung chung khi không có bằng chứng (tệp đánh dấu, `pyvenv.cfg`, `.gitignore`).
- **Không bao giờ đề xuất thư mục có tệp bị Git theo dõi.**
- `git` chạy với `GIT_OPTIONAL_LOCKS=0`, không đổi trạng thái kho; không chạy lệnh Git nào khác ngoài `status`, `ls-files`, `rev-parse`.
- Hàng rào S04 và các cảnh báo OneDrive áp dụng nguyên vẹn.
- Bất biến 4: không đọc nội dung tệp; không đụng tệp đám mây chưa tải.
- Test có xóa chỉ chạy trong thư mục sandbox, đi qua S04.

## 10. Hiệu năng (đề xuất, **cần đo**)

| Chỉ số | Mục tiêu đề xuất |
| --- | --- |
| Tìm ứng viên và tính độ cũ trên index 1 triệu entry | Dưới 5 giây (không gồm Git) |
| Kiểm tra Git | Tối đa 2 tiến trình song song, hạn 20 giây mỗi dự án |
| `execute` vào kho cho một thư mục 200.000 tệp | Dưới 2 giây (đổi tên, không phụ thuộc số tệp) |
| RAM | Không tăng theo số tệp; chỉ theo số dự án |

## 11. Tiêu chí nghiệm thu

| Mã | Tiêu chí | Cách kiểm |
| --- | --- | --- |
| S06-AC-01 | Nhận diện đúng theo bảng §5 trên các dự án giả (Node, Rust, Python, .NET, Maven, Gradle) **và không nhận nhầm**: `build`, `dist` không có tệp đánh dấu hoặc `.gitignore`; `venv` không có `pyvenv.cfg`; `target` không có `Cargo.toml` hay `pom.xml`; thư mục cùng tên nằm ngoài dự án | Test trên fixture |
| S06-AC-02 | Chỉ chọn thư mục ngoài cùng; monorepo nhiều tệp đánh dấu xử lý đúng | Test |
| S06-AC-03 | Độ cũ tính từ tệp nguồn (loại thư mục ứng viên và `.git/objects`) cộng `.git/logs/HEAD`; dự án mới sửa không được đề xuất; ngưỡng cấu hình được | Test |
| S06-AC-04 | Git: `dirty` thì không đề xuất; không có Git thì `no_git` và hạ độ tin cậy; thư mục có tệp bị Git theo dõi bị loại; **sau khi chạy quét, `.git/index` và thư mục `.git` không đổi** (so băm trước và sau) | Test (có Git) + test giả lập không Git |
| S06-AC-05 | Không có tệp khóa phiên bản (Node) hoặc tệp khai báo phụ thuộc (Python): độ tin cậy trung bình, có cảnh báo, không chọn sẵn | Test |
| S06-AC-06 | `bytes` và `files` trong kết quả khớp đo lại trên fixture khi index mới | Test tích hợp |
| S06-AC-07 | Kế hoạch dùng `policy = vault`, có `preconditions` trên tệp đánh dấu; `execute` chỉ đổi tên (thời gian không phụ thuộc số tệp: so 10.000 với 200.000 tệp) | Test tích hợp với S04 |
| S06-AC-08 | `undo` khôi phục `node_modules` nguyên vẹn (băm cây trước và sau bằng nhau) | Test tích hợp |
| S06-AC-09 | **`purge` cây có junction hoặc symlink trỏ ra ngoài không chạm thư mục đích**: fixture có liên kết trỏ tới thư mục chứa tệp đánh dấu; sau `purge` tệp đó nguyên vẹn. Test symlink có thể cần quyền đặc biệt: ghi `ignored` kèm lý do, junction luôn chạy được | Test tích hợp trên Windows |
| S06-AC-10 | Hủy `purge` giữa chừng: dừng trong 2 giây, phần còn lại nằm trong kho, trạng thái `purging` đúng, giao diện nói rõ không khôi phục nguyên vẹn | Test tích hợp |
| S06-AC-11 | Tệp bị giữ bởi tiến trình khác (mô phỏng máy chủ dev): mục `failed` với E-QUA-008 và thông báo tiếng Việt, không xóa dở | Test tích hợp |
| S06-AC-12 | Đường dẫn trên 260 ký tự trong `node_modules` lồng sâu được chuyển và xóa đúng | Test tích hợp |
| S06-AC-13 | Đạt hay không đạt mục 10 theo số đo trên máy Bùi; RAM không tăng theo số tệp | Báo cáo + JSON + `bench-compare` |
| S06-AC-14 | Màn «Dọn dẹp Lập trình» hiển thị dự án, độ cũ, cảnh báo, lệnh cài lại, hai lựa chọn «Chuyển vào kho» và «Giải phóng ngay»; đường cũ chọn lại được bằng cờ `devclean_v2`; không mất luật hữu ích của bộ luật cũ (so sánh ở T02) | Thủ công + build |

Ngoài ra: `cargo xtask check` xanh; không thêm dependency ngoài danh sách đã duyệt.

## 12. Kế hoạch test

- **Mở rộng `fixture-gen`** (`--dev-projects N`): tạo dự án giả cho từng hệ sinh thái, cả trường hợp phủ định (tên giống mà không có tệp đánh dấu), monorepo, `node_modules` có junction trỏ ra ngoài, đường dẫn dài, dự án có Git (khởi tạo bằng `git init` nếu máy có Git), thời gian sửa đã đặt trước. Dùng bộ sinh số giả ngẫu nhiên tự viết, không thêm crate.
- **Test Git**: phần cần Git chỉ chạy khi máy có Git, còn lại dùng giả lập đầu ra của Git.
- **Test với S04**: kế hoạch, `execute`, `undo`, `purge`, hủy, tệp khóa.
- **Thủ công trên máy Bùi** (theo S00 mục 14): AC-13, 14, và chạy thử trên dự án thật (chỉ xem kế hoạch, không bấm xác nhận lần đầu).

## 13. Chuyển đổi và tương thích

- Không đổi schema index. Không có DB mới.
- Bộ luật «Dọn dẹp Lập trình» cũ giữ lại, bật bằng cờ `devclean_v2`; gỡ ở bước sau.
- **Phụ thuộc vào thay đổi S04 đã ghi ở Phụ lục D:** `purge` nền có hủy, trạng thái `purging`, `preconditions`.

## 14. Câu hỏi mở (không câu nào chặn)

1. Bộ luật «Dọn dẹp Lập trình» hiện có có luật nào ngoài bảng §5 mà người dùng đang dùng (xem B0-survey, T02).
2. Thư mục dự án nằm trên ổ khác C: và ổ đó chưa có index: giao diện mời quét ổ đó trước.
3. Ngưỡng 90 ngày và việc loại dự án `dirty` có hợp với thói quen của Bùi: ghi nhận sau lần chạy thử đầu tiên.
4. Hiệu lực của `git ls-files` với kho rất lớn (hàng triệu tệp): cần đo; nếu chậm, chỉ chạy trên thư mục ứng viên thay vì cả kho.

## 15. Nhiệm vụ con

- **S06-T01** Contract, ADR-008, mã lỗi, bảng nhận diện.
- **S06-T02** So sánh với bộ luật «Dọn dẹp Lập trình» cũ; ghi luật hữu ích cần giữ; thăm dò `git ls-files` trên một kho lớn.
- **S06-T03** Mở rộng `fixture-gen` cho dự án giả.
- **S06-T04** Nhận diện ứng viên, thư mục ngoài cùng, `.gitignore` tối thiểu (AC-01, 02, 05, 06).
- **S06-T05** Độ cũ và kiểm tra Git (AC-03, 04).
- **S06-T06** `devclean_make_plan` với `preconditions`; tích hợp S04 (AC-07, 08, 09, 10, 11, 12).
- **S06-T07** Lệnh Tauri, sự kiện, nối vào màn hiện có, cờ `devclean_v2` (AC-14).
- **S06-T08** Dừng chờ Bùi chạy thử thật và đo (AC-13, 14).
- **S06-T09** Báo cáo, session log, cập nhật STATE.

## 16. Prompt giao Antigravity (dùng sau khi spec đóng băng)

```
VAI TRÒ: Người thực thi dự án MyOffice OmniCleaner, bước S06 (chế độ ĐẦY ĐỦ).
Làm đúng spec S06-v1 đã đóng băng, không tự sửa, không làm ngoài phạm vi.
Đây là chức năng xóa dữ liệu trên đĩa: không đi đường tắt, không bỏ qua S04.

NẠP NGỮ CẢNH (theo thứ tự): AGENTS.md, docs/00-charter.md, docs/STATE.md,
docs/07-conventions.md, docs/glossary.md, docs/05-reports/B0-survey.md,
docs/05-reports/S01-report.md, docs/05-reports/S04-report.md, spec S06,
ADR-003, ADR-005, ADR-008.

QUY TRÌNH:
1. Chạy cargo xtask check, báo kết quả. Viết 10 dòng hiểu biết, DỪNG chờ xác nhận.
2. Lập plan. DỪNG chờ duyệt G3.
3. Làm T01 đến T07. Test cho từng S06-AC trước hoặc cùng lúc. Commit S06/Tnn: mô tả.
4. T02 và T08 cần tôi chạy trên máy thật: DỪNG và nói rõ cần tôi làm gì.
5. Mơ hồ, mâu thuẫn, không khả thi: DỪNG, ghi Spec Question kèm bằng chứng.

CẤM: gọi hàm xóa của std::fs; xóa hoặc chuyển thư mục ngoài action::execute; nhận diện
thư mục chỉ theo tên mà không có tệp đánh dấu; đề xuất thư mục có tệp bị Git theo dõi;
chạy lệnh Git ngoài status, ls-files, rev-parse hoặc quên GIT_OPTIONAL_LOCKS=0; dùng Thùng rác
cho thư mục dự án; đi theo junction hoặc symlink khi xóa; dùng AI/LLM; thêm dependency ngoài danh
sách đã duyệt; báo xong khi còn tiêu chí chưa đạt.
```
