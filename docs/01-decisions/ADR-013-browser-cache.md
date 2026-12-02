# ADR-013: Dọn bộ nhớ đệm trình duyệt (Browser Cache Cleaner)

- **Trạng thái:** Được chấp thuận (S10-T01 · 2026-11-24)
- **Thuộc Spec:** S10 (Chế độ đầy đủ G1 -> G5)
- **Tác giả:** Antigravity / NEXUS Orchestrator

---

## 1. Ngữ cảnh

Các trình duyệt phổ biến trên Windows (Google Chrome, Microsoft Edge, Brave, Mozilla Firefox) sau một thời gian hoạt động có thể tích tụ bộ nhớ đệm (HTTP cache, Code cache, GPU cache, Service Worker cache) lên tới hàng chục Gigabyte. Tuy nhiên, thư mục hồ sơ (User Profile) của trình duyệt cũng là nơi lưu trữ các dữ liệu cực kỳ nhạy cảm và quan trọng của người dùng:
- Mật khẩu đăng nhập (`Login Data`)
- Cookie xác thực phiên (`Network\Cookies` hoặc `Cookies`)
- Lịch sử duyệt web (`History`)
- Dữ liệu tiện ích mở rộng (`Extensions`)
- Dữ liệu ứng dụng web cục bộ (`IndexedDB`, `Local Storage`)
- Phiên làm việc và Bookmarks (`Sessions`, `Bookmarks`)

Nếu công cụ dọn dẹp nhầm lẫn hoặc xóa không đúng cách, người dùng có thể bị mất tài khoản, đăng xuất hàng loạt hoặc mất dữ liệu làm việc quan trọng.

---

## 2. Các Quyết định Kiến trúc Cốt lõi

| Quyết định | Lý do & Cơ chế bảo vệ |
|---|---|
| **Danh sách cho phép tường minh (Explicit Allowlist)** | Chỉ các thư mục cache được chỉ định rõ ràng mới được phép đưa vào kế hoạch dọn dẹp. Bất kỳ thư mục nào không nằm trong allowlist đều bị từ chối với lỗi `E-BRW-004`. |
| **Kiểm tra tiến trình trình duyệt nghiêm ngặt** | Chỉ cho phép dọn dẹp khi toàn bộ tiến trình của họ trình duyệt đó đã đóng hẳn (`browser_running == false`). Kiểm tra cả lúc lập kế hoạch và ngay trước khi thực thi. |
| **Không kết thúc tiến trình thay người dùng** | Tuyệt đối không can thiệp tắt hay kill tiến trình trình duyệt để tránh mất tab chưa lưu hoặc bản nháp của người dùng. |
| **Phân biệt rạch ròi với WebView2** | Chỉ phát hiện các tệp thực thi chính thống: `chrome.exe`, `msedge.exe`, `brave.exe`, `firefox.exe`. Tuyệt đối không nhầm lẫn `msedgewebview2.exe` là Edge. |
| **Cơ chế Kho cách ly (Vault) & Luồng Purge Now** | Sử dụng thao tác đổi tên (rename) nguyên tử đưa vào Vault (S04), không dùng Thùng rác (Recycle Bin) để tránh nghẽn I/O và làm tràn rác. Luồng mặc định là `purge_now` (vào Vault rồi purge ngay khi người dùng xác nhận số byte). |
| **Chỉ báo thống kê dung lượng `IndexedDB`** | `IndexedDB` của các tiện ích/web app có thể rất nặng nhưng chứa dữ liệu người dùng, không phải cache. S10 chỉ đo đạc để cảnh báo (`indexeddb_bytes`), tuyệt đối không dọn. |
| **Trừu tượng hóa đường dẫn qua Trait `BrowserPaths`** | Toàn bộ đường dẫn được cấp qua trait `BrowserPaths`: bản `SystemBrowserPaths` đọc `%LOCALAPPDATA%` thật, bản `TestBrowserPaths` trỏ sandbox tạm, đảm bảo test không đụng hồ sơ thật. |
| **Kiểm toán bất biến mã nguồn (`audit-invariants`)** | `xtask audit-invariants` quét tĩnh mã nguồn để đảm bảo các chuỗi dữ liệu người dùng (`Cookies`, `History`, `Login Data`, `IndexedDB`, `Local Storage`, `Extensions`) không bao giờ xuất hiện ngoài danh sách loại trừ hoặc test mock. |

---

## 3. Danh sách Thư mục Cho phép (Allowlist)

### 3.1 Chromium-based (Chrome, Edge, Brave)
- Nhận diện hồ sơ: Thư mục con trực tiếp dưới `User Data` có chứa tệp `Preferences` (ví dụ `Default`, `Profile 1`, `Profile 2`).
- Thư mục cache cho phép trong mỗi hồ sơ:
  - `Cache`
  - `Code Cache`
  - `GPUCache`
  - `Service Worker/CacheStorage`
  - `Service Worker/ScriptCache`

### 3.2 Gecko-based (Firefox)
- Nhận diện hồ sơ: Thư mục con dưới `Profiles` (hoặc `Local` tương ứng).
- Thư mục cache cho phép:
  - `cache2`
  - `startupCache`

---

## 4. Hậu quả & Đánh đổi

- **Tích cực:** Giải phóng triệt để dung lượng rác (thường 2 - 20 GB) mà 100% không ảnh hưởng tới mật khẩu, cookie, bookmarks, tiện ích của người dùng.
- **Đánh đổi:** Trong lần mở trình duyệt đầu tiên sau khi dọn, một số trang web có thể tải chậm hơn vài giây do phải tải lại ảnh/script đệm. Các PWA ngoại tuyến cần tải lại dữ liệu tĩnh.
