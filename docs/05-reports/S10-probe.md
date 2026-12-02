# S10 Probe Report: Khảo sát thực tế môi trường & đối chiếu Smart Clean V2

- **Thời gian thực hiện:** 2026-11-24
- **Mục tiêu:** Kiểm chứng cấu trúc thư mục thực tế của Chrome, Edge, Brave, Firefox trên hệ thống Windows của máy và đối chiếu với 283 luật của Smart Clean V2.

---

## 1. Kết quả thăm dò thực tế trên máy

### 1.1 Khảo sát đường dẫn dữ liệu trình duyệt
- **Vị trí `%LOCALAPPDATA%`:** `C:\Users\DELL\AppData\Local`
- **Vị trí `%APPDATA%`:** `C:\Users\DELL\AppData\Roaming`

| Trình duyệt | Trạng thái | Đường dẫn thực tế | Ghi chú cấu trúc hồ sơ & cache |
|---|---|---|---|
| **Google Chrome** | ĐÃ CÀI ĐẶT | `C:\Users\DELL\AppData\Local\Google\Chrome\User Data` | - Hồ sơ `Default` có `Preferences` (chuẩn nhận diện hồ sơ hợp lệ).<br>- Các thư mục thành phần khác (`Crashpad`, `WidevineCdm`, `Safe Browsing`...) không có `Preferences` -> loại trừ chính xác.<br>- Trong `Default`: Có `Service Worker`, `IndexedDB`, `Cache`. |
| **Microsoft Edge** | ĐÃ CÀI ĐẶT | `C:\Users\DELL\AppData\Local\Microsoft\Edge\User Data` | - Hồ sơ `Default` có `Preferences`.<br>- Trong `Default`: Có `Cache`, `Code Cache`, `Service Worker`, `IndexedDB`. |
| **Brave Browser** | CHƯA CÀI ĐẶT | `C:\Users\DELL\AppData\Local\BraveSoftware\Brave-Browser\User Data` | Bỏ qua an toàn, không báo lỗi. |
| **Mozilla Firefox** | CHƯA CÀI ĐẶT | `C:\Users\DELL\AppData\Local\Mozilla\Firefox\Profiles` | Bỏ qua an toàn, không báo lỗi. |

---

## 2. Đối chiếu với Smart Clean V2 (283 Luật)

Khi rà soát tệp `src-tauri/src/core/cleaner/data/builtin_rules.json` và `app_knowledge_rules.json`:
1. **Luật hiện có trong `builtin_rules.json`:**
   - `rule.browser.chrome_cache`: Quét `%LOCALAPPDATA%\Google\Chrome\User Data\Default\Cache\*` và `Code Cache\*`.
   - `rule.browser.edge_cache`: Quét `%LOCALAPPDATA%\Microsoft\Edge\User Data\Default\Cache\*` và `Code Cache\*`.
2. **Khoảng trống của luật cũ:**
   - Chỉ hardcode hồ sơ `Default`, bỏ sót các hồ sơ khác (`Profile 1`, `Profile 2`...).
   - Bỏ sót `GPUCache`, `Service Worker/CacheStorage`, `Service Worker/ScriptCache`.
   - Không hỗ trợ Brave và Firefox.
   - Không kiểm tra xem trình duyệt có đang chạy nền hay không (nguy cơ lỗi khóa tệp hoặc hỏng cache khi đang duyệt web).
   - Không đi qua Kho cách ly (Vault) / S04 Action Engine.
3. **Quyết định chuyển đổi:**
   - Khi cờ tính năng `browser_clean_v2` được bật: Vô hiệu hóa hoặc bỏ qua `rule.browser.chrome_cache` và `rule.browser.edge_cache` trong bộ quét Smart Clean cũ để tránh dọn kép.
   - S10 quản lý chuyên biệt tab "Trình duyệt", hỗ trợ đa hồ sơ, an toàn tiến trình tuyệt đối và luồng `purge_now` qua S04.
