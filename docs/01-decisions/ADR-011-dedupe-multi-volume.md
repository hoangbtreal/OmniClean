# ADR-011: Kiến trúc Tìm và Dọn Tệp Trùng Xuyên Nhiều Ổ Cục Bộ (Cross-Volume Deduplication)

- **Trạng thái:** Chấp nhận (Accepted) · Bước S05b
- **Ngày:** 2026-11-19
- **Người quyết định:** Antigravity (NEXUS Orchestrator) & Bùi (Chủ sản phẩm)
- **Tài liệu liên quan:** Spec S05b-v1, ADR-005 (Action Engine), ADR-007 (Băm ba tầng đơn ổ)

---

## 1. Bối cảnh & Vấn đề

Bước S05 đã hoàn thành giải pháp tìm kiếm và dọn tệp trùng lặp trong phạm vi một ổ đĩa đơn lẻ (`vol_<id>.db`). Tuy nhiên, nhu cầu thực tế của người dùng là dọn dẹp các tệp trùng **giữa nhiều ổ đĩa cục bộ khác nhau** (ví dụ giữa ổ hệ thống `C:` và ổ dữ liệu `D:`).

Các thách thức kỹ thuật và rủi ro cốt lõi:
1. **Ranh giới an toàn ổ đĩa:** Thao tác di chuyển tệp (`rename`) của hệ điều hành chỉ hoạt động nguyên tử trong cùng một phân vùng. Chuyển tệp chéo ổ thực chất là copy rồi delete, có nguy cơ làm hỏng dữ liệu và vi phạm ranh giới kho cách ly của S04.
2. **Nguy cơ xóa mất dữ liệu gốc khi ổ khác bị tháo hoặc đổi:** Nếu hệ thống đề xuất xóa bản ở ổ `C:` vì đã có bản sao ở ổ `D:`, nhưng sau đó ổ `D:` bị rút ra, hỏng hoặc đổi ký tự ổ, người dùng sẽ mất vĩnh viễn tệp nếu không có cơ chế kiểm tra điều kiện tiên quyết.
3. **Đặc thù ổ rời (USB / External Drive):** Nếu hệ thống tự động chọn ổ rời làm nơi giữ bản sao duy nhất rồi xóa bản sao trên ổ cứng máy tính, người dùng sẽ gặp rủi ro lớn khi tháo ổ rời.
4. **Ổ mạng (Network Shares):** Không đảm bảo tính nhất quán, không hỗ trợ USN/MFT và có thể gây mất dữ liệu ngoài tầm kiểm soát.

---

## 2. Quyết định Kiến trúc

```
Index ổ C:, D:, ... ─► Tầng 0 xuyên ổ (size, SQL) ─► Tầng 1/2 theo Từng ổ (cache S05) ─► Nhóm xuyên ổ
   ─► Giữ bản (ổ ưu tiên / mỗi ổ 1 bản) ─► MỘT kế hoạch S04 cho MỖI ổ (preconditions xuyên ổ) ─► Execute từng ổ
```

### 2.1 Cơ sở dữ liệu độc lập `dup_cross.db`
- Toàn bộ kết quả quét xuyên ổ được lưu vào SQLite riêng biệt tại `<data_dir>/dup_cross.db` (`user_version = 1`, WAL mode, foreign keys ON).
- Tuyệt đối không can thiệp hay sửa đổi CSDL hash cache `vol_<id>.hash.db` của từng ổ đĩa.
- Bảng tạm `dupx_cand` gom ứng viên Tầng 0 và được dọn dẹp sạch sau khi hoàn tất lượt quét.

### 2.2 Tầng 0 xuyên ổ & Xử lý tuần tự từng ổ ở Tầng 1 và 2
- **Tầng 0 (SQL size):** Gom ứng viên từ tất cả các ổ được chọn theo kích thước tệp; giữ các nhóm kích thước xuất hiện ít nhất 2 lần trên toàn bộ các ổ (nhận diện cả nhóm mà mỗi ổ chỉ có đúng 1 tệp).
- **Tầng 1 & Tầng 2:** Xử lý tuần tự từng ổ, tận dụng tối đa cache `vol_<id>.hash.db` của ổ đó. Không chạy đồng thời hai ổ để tránh xung đột di chuyển đầu đọc khi hai phân vùng nằm trên cùng một đĩa vật lý (ví dụ C: và D: cùng là phân vùng của 1 ổ NVMe/HDD).

### 2.3 Cách ly Action Engine theo từng ổ & Preconditions xuyên ổ
- S05b tuân thủ triệt để nguyên tắc cấm chuyển tệp chéo ổ của S04.
- Với mỗi ổ có tệp cần xóa, hệ thống sinh ra **MỘT `Plan` riêng cho ổ đó** (`BatchKind::Dedupe`).
- Điểm đột phá: Trường `preconditions` trong kế hoạch của ổ này chứa thông tin `{path, size, modified_at}` của **mọi bản giữ lại**, kể cả bản giữ nằm ở ổ khác.
- Trước khi xóa tệp tại ổ A, Action Engine S04 kiểm tra bản giữ tại ổ B: nếu bản giữ tại ổ B bị sửa đổi hoặc xóa mất, kế hoạch tại ổ A lập tức dừng lại với mã lỗi `E-QUA-011`.

### 2.4 Nhận diện và xác thực số serial phần cứng của ổ đĩa
- Sử dụng API Windows `GetVolumeInformationW` để đọc số serial lúc bắt đầu quét và lưu vào bảng `dupx_volume`.
- Trước khi lập kế hoạch (`dupx_make_plans`) và trước khi thực thi, kiểm tra lại số serial: nếu ổ bị tháo hoặc đổi ký tự ổ, trả mã lỗi `E-DUPX-002` và hủy thao tác trên ổ đó mà không đụng chạm dữ liệu.

### 2.5 Quy tắc chọn bản giữ lại 7 bước tất định
1. Bản bị hàng rào S04 chặn hoặc có cờ Reparse (bit 1) / Cloud (bit 2): luôn giữ (`keep = 1`).
2. Bản nằm trong `keep_folders` do người dùng cấu hình: luôn giữ (`keep = 1`).
3. Nếu có `prefer_volumes` (danh sách có thứ tự): giữ các bản nằm trên ổ ưu tiên đầu tiên có bản; các ổ khác đề xuất xóa (`keep = 0`).
4. Trong cùng một ổ, áp quy tắc S05 (`created_at` sớm nhất &rarr; đường dẫn ngắn nhất &rarr; so chuỗi).
5. **Không đặt ổ ưu tiên: MỖI Ổ GIỮ ĐÚNG MỘT BẢN** (không bao giờ tự động đề xuất xóa bản cuối cùng của bất kỳ ổ nào).
6. Bản giữ lại duy nhất nằm trên ổ rời (`DRIVE_REMOVABLE`): nhóm đánh dấu `needs_choice = 1`, không tự chọn (`E-DUPX-004`).
7. Luôn còn ít nhất một bản giữ; từ chối mọi trường hợp chọn xóa hết (`E-DUP-001`).

### 2.6 Từ chối ổ mạng và bảo vệ ổ rời
- Ổ mạng (`DRIVE_REMOTE`): Kiên quyết từ chối (`E-DUPX-001`).
- Ổ rời (`DRIVE_REMOVABLE`): Chỉ quét khi người dùng chọn tường minh (`include_removable = true`) kèm cảnh báo.
- Ổ chưa có index hoàn chỉnh: Từ chối với `E-DUPX-003` (kèm `E-IDX-007`).

---

## 3. Hệ quả

- **Tích cực:** Người dùng giải phóng được lượng lớn dung lượng trùng lặp giữa các phân vùng ổ đĩa một cách an toàn tuyệt đối; mỗi ổ có kho cách ly riêng và có thể hoàn tác độc lập.
- **Tiêu cực:** Cần tạo thêm file CSDL `dup_cross.db` và điều phối nhiều kế hoạch S04 tuần tự trên UI.
