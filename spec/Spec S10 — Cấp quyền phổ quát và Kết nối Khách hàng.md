# Spec S10 — Cấp quyền phổ quát, Chính sách Marketing và Kết nối Khách hàng

## 📝 Thông tin chung
- **Phạm vi:** Triển khai thành **module độc lập ngang hàng với `omniclean`** trong hệ sinh thái `myoffice` / SEMAS (không phụ thuộc ngược vào `omniclean`), kế thừa và nâng cấp từ `src-tauri/src/core/license/mod.rs` để dùng chung cho `omniclean`, các module tiếp theo của `myoffice`, và các sản phẩm Desktop / SaaS khác.
- **Vị trí kiến trúc (ngang hàng `omniclean`):**
  - **Thư mục độc lập:** `D:\SEMAS\quan-ly-ban-quyen\`
    - `crates/entitlement-core/` (Rust Shared Core — ngang hàng với `myoffice/crates/storage-core/`)
    - `packages/entitlement-sdk/` (TypeScript SDK dùng chung cho Web SaaS & Frontend)
    - `server/` (Central Customer & License Service chạy Node.js/TS + Gmail SMTP)
- **Quyết định kỹ thuật đã chốt:**
  - **Shared Client Core:** Rust crate `crates/entitlement-core` (cho Desktop Tauri) + `@semas/entitlement` (TypeScript SDK cho Web SaaS & UI).
  - **Central Service Stack (Đề xuất tối ưu):** **Node.js + TypeScript** (Hono hoặc Fastify + Drizzle/Prisma + SQLite cho giai đoạn đầu, dễ nâng lên PostgreSQL). Lý do: đồng bộ ngôn ngữ TypeScript với Frontend/SaaS, `node:crypto` hỗ trợ ký Ed25519 native, tích hợp Gmail SMTP và Webhook CSKH nhanh nhất.
  - **Email Provider:** **Gmail SMTP** (`nodemailer` với App Password hoặc Google Workspace OAuth2), bọc sau interface `MailTransport` để dễ nâng cấp lên Resend/Postmark khi vượt ngưỡng gửi của Gmail.

---

## 🎯 Mục tiêu cốt lõi
1. **Đơn giản cho Omniclean trước mắt:** Kế thừa nền tảng Ed25519 offline sẵn có (`LicenseCertificate` v1), không làm gián đoạn bản build hiện tại.
2. **Linh hoạt theo chính sách Marketing:** Chuyển từ `is_pro: bool` cứng sang mô hình **Entitlements + Campaign Rules** (Trial, Promo code, Referral, Feature flags, Giới hạn thiết bị).
3. **Kết nối khách hàng qua Email:** Kích hoạt/khôi phục bản quyền qua Email (OTP/Magic Link + gửi file `.dtl`), gửi phản hồi/hỗ trợ từ trong app, và email chăm sóc tự động theo vòng đời.
4. **Tái sử dụng & Dễ mở rộng:** Tách thành **Shared Verification Module** + **1 Central Customer & License Service** (Modular Monolith) dùng chung cho cả Desktop và SaaS.

---

## 🏗️ Kiến trúc Tổng thể

```mermaid
flowchart LR
    subgraph Apps["Sản phẩm (Omniclean, App Desktop khác, Web SaaS)"]
        OMNI["Omniclean (Tauri)"]
        SAAS["Web SaaS (React/TS)"]
        SDK_RS["Shared Crate: entitlement-core (Rust)"]
        SDK_TS["Shared SDK: @semas/entitlement (TS)"]
        OMNI --> SDK_RS
        SAAS --> SDK_TS
    end

    subgraph Service["Central Customer & License Service (Node.js/TS)"]
        API["REST API (Auth / Activate / Feedback)"]
        POLICY["Marketing Policy Engine<br/>(Trial, Promo, Tiers, Quotas)"]
        SIGNER["Ed25519 / JWT Signer (node:crypto)"]
        MAIL["Gmail SMTP Adapter (nodemailer)<br/>+ Webhook CSKH"]
        DB[("SQLite / PostgreSQL<br/>Customers, Licenses, Campaigns, Feedback")]
    end

    SDK_RS <-->|"Online khi kích hoạt / sync<br/>Offline verify bằng Ed25519"| API
    SDK_TS <-->|"JWT / Session"| API
    API --> POLICY --> SIGNER
    API --> MAIL
    API --> DB
```

---

## 🚀 Giai đoạn 1: Tách Lõi & Nâng cấp Schema v2 (Cho Omniclean — Ưu tiên chạy ngay)
**Mục tiêu giai đoạn:** Tách phần kiểm tra bản quyền ra khỏi `myoffice`, hỗ trợ cấp quyền linh hoạt theo tính năng/chiến dịch nhưng vẫn đọc được `license.dtl` v1 cũ.

### Bước 1.1: Tách `crates/entitlement-core` khỏi `src-tauri` `[HIGH RISK]` ✅ (Đã xong)
- [x] **Mô tả:** Tạo Rust crate độc lập `entitlement-core` tại `D:\SEMAS\quan-ly-ban-quyen\crates\entitlement-core\`; chuyển logic canonical JSON + Ed25519 verify từ `src-tauri/src/core/license/mod.rs` sang crate này.
- [x] **File ảnh hưởng:** `D:\SEMAS\quan-ly-ban-quyen\crates\entitlement-core\Cargo.toml`, `src/{lib,schema,machine,verify}.rs`, `myoffice/src-tauri/Cargo.toml`, `myoffice/src-tauri/src/core/license/mod.rs`
- [x] **Ràng buộc:** Không hardcode `MASTER_PUBLIC_KEY_MYOFFICE`, prefix `DTPC-`, hay đường dẫn `MyOffice`; truyền qua `ProductConfig`.
- [x] **Tiêu chí Xác minh:** `cargo test --offline --manifest-path D:\SEMAS\quan-ly-ban-quyen\crates\entitlement-core\Cargo.toml` pass (`3 passed, 0 failed`). *(Lưu ý: `myoffice` cần xử lý lỗi sẵn có tại `crates/storage-core/src/devclean/git.rs` để `cargo check -p myoffice` chạy hết workspace.)*

### Bước 1.2: Mở rộng Schema `LicenseCertificate` v2 (Marketing & Feature Flags) ✅ (Đã xong)
- [x] **Mô tả:** Nâng cấp schema hỗ trợ `schema_version: 2` (vẫn fallback v1):
  - `entitlements`: `{ features: Vec<String>, quotas: BTreeMap<String, u64>, max_devices: u32 }`
  - `marketing`: `{ campaign_id: Option<String>, promo_code: Option<String>, tier: String, trial_days: Option<u32>, referral_source: Option<String> }`
  - `customer`: `{ email: String, name: Option<String>, customer_id: Option<String> }`
- [x] **File ảnh hưởng:** `D:\SEMAS\quan-ly-ban-quyen\crates\entitlement-core\src\schema.rs`, `verify.rs`, `lib.rs`
- [x] **Ràng buộc:** Canonical JSON ký Ed25519 phải sort key ổn định (`BTreeMap`) cho cả v1 và v2.
- [x] **Tiêu chí Xác minh:** Unit test verify thành công cả chứng chỉ v1 cũ và v2 mới có `features` + `marketing`.

### Bước 1.3: Chuẩn hóa `EntitlementGuard` trong Omniclean ✅ (Đã xong)
- [x] **Mô tả:** Thay việc kiểm tra `is_pro` rải rác bằng helper `has_feature("devclean_pro")`, `has_feature("cross_dedupe")`, giúp bật/tắt tính năng linh hoạt theo từng chiến dịch marketing.
- [x] **File ảnh hưởng:** `src-tauri/src/core/license/mod.rs`, `src-tauri/src/commands.rs`, `src-tauri/src/main.rs`, `src/App.tsx`
- [x] **Tiêu chí Xác minh:** Command `get_license_info` trả về danh sách `features`, `tier`, `expires_at`, `campaign_id`; `check_license_feature` đã được đăng ký.

---

## 🚀 Giai đoạn 2: Central Customer & License Service (Node.js/TS + Gmail SMTP) ✅ (Đã xong)
**Mục tiêu giai đoạn:** Dựng 1 service gọn nhẹ tại `D:\SEMAS\quan-ly-ban-quyen\server\` để quản lý khách hàng qua Email, cấp quyền tự động theo chính sách marketing, và nhận phản hồi.

### Bước 2.1: Thiết kế Data Model & Marketing Policy Engine ✅ (Đã xong)
- [x] **Mô tả:** Tạo store & engine quản lý `customers`, `campaigns` (`OMNI_TRIAL_14D`, `TET_2027_PROMO`, `SEMAS_PRO_LIFETIME`), `licenses`, `devices`, `feedbacks` tại `D:\SEMAS\quan-ly-ban-quyen\server\src\policy.ts` và `store.ts`.
- [x] **Ràng buộc:** Mỗi `campaign` gắn được cho 1 hoặc nhiều `product_id` để chạy combo/cross-sell giữa các sản phẩm SEMAS.
- [x] **Tiêu chí Xác minh:** Endpoint `GET/POST /v1/campaigns` cho phép thêm/cập nhật campaign không cần deploy lại app.

### Bước 2.2: Luồng Kích hoạt & Khôi phục qua Gmail (Passwordless) ✅ (Đã xong)
- [x] **Mô tả:**
  - `POST /v1/auth/request-otp`: Khách nhập Email → server gửi mã OTP 6 số qua `GmailSmtpTransport` (`node:tls`, port 465).
  - `POST /v1/licenses/activate`: Xác thực OTP + `machine_id` + `promo_code` → áp dụng Marketing Policy → ký `LicenseCertificate` v2 bằng Ed25519 (`node:crypto`) và gửi bản sao `.dtl` qua Gmail.
  - Hỗ trợ kiểm soát giới hạn `max_devices` và khôi phục key qua Email.
- [x] **Tiêu chí Xác minh:** `node --test D:\SEMAS\quan-ly-ban-quyen\server\test\server.test.ts` pass toàn bộ luồng OTP → Promo → Verify chữ ký.

### Bước 2.3: Kênh Phản hồi & Chăm sóc Khách hàng (Feedback & Lifecycle Email) ✅ (Đã xong)
- [x] **Mô tả:**
  - `POST /v1/feedback`: Lưu phản hồi, gửi email xác nhận cho khách và gửi cảnh báo tới `supportEmail`.
  - `POST /v1/jobs/lifecycle-reminders`: Quét các gói sắp hết hạn trong 3 ngày để gửi email nhắc nhở & ưu đãi gia hạn.
- [x] **Ràng buộc:** Tách lớp `MailTransport` (`GmailSmtpTransport` / `InMemoryMailTransport`) để dễ mở rộng provider.
- [x] **Tiêu chí Xác minh:** Test tự động xác nhận đủ 5 email vòng đời (OTP, License, Feedback customer, Feedback CSKH, Expiry reminder) pass.

---

## 🚀 Giai đoạn 3: Giao diện Omniclean & Mở rộng Đa sản phẩm (Desktop + SaaS) ✅ (Đã xong)
**Mục tiêu giai đoạn:** Hoàn thiện UX trên Omniclean và đóng gói SDK cho sản phẩm tiếp theo.

### Bước 3.1: Nâng cấp UI "Settings & License" và Form Phản hồi trên Omniclean ✅ (Đã xong)
- [x] **Mô tả:** Bổ sung UI nhập Email + OTP / Mã khuyến mãi (song song nút nạp file `.dtl` offline), hiển thị `tier`/`campaign_id`/`features`, và form "Gửi phản hồi & Hỗ trợ".
- [x] **File ảnh hưởng:** `D:\SEMAS\myoffice\src\App.tsx`
- [x] **Tiêu chí Xác minh:** TypeScript type-check (`tsc --noEmit`) pass không lỗi.

### Bước 3.2: Đóng gói `@semas/entitlement` SDK cho Web SaaS & App khác ✅ (Đã xong)
- [x] **Mô tả:** Tạo package `D:\SEMAS\quan-ly-ban-quyen\packages\entitlement-sdk\` (`EntitlementClient`, `hasFeature`).
- [x] **Tiêu chí Xác minh:** `node --test D:\SEMAS\quan-ly-ban-quyen\packages\entitlement-sdk\test\sdk.test.ts` pass.

---

## 📌 Nguyên tắc Mở rộng Dài hạn
- **Backward Compatibility:** Luôn giữ `schema_version` và `key_id` để xoay vòng khóa bảo mật (key rotation) mà không làm hỏng bản cài đặt cũ.
- **Offline-first cho Desktop, Token-first cho SaaS:** Cùng một `Customer` & `Marketing Policy` ở server, nhưng Desktop nhận chứng chỉ Ed25519 chạy offline, còn SaaS nhận JWT ngắn hạn.
- **Tách biệt UAC:** Giữ `crates/elevated-helper` riêng cho lớp OS Desktop, không trộn vào module cấp quyền.
