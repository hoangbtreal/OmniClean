# Charter — MyOffice OmniCleaner

## Vấn đề gốc
OmniCleaner quét lại cả ổ đĩa mỗi lần (traversal), không có index lưu sẵn,
nên nặng và chậm. Mục tiêu: index SQLite cục bộ, đọc MFT/USN, dọn dẹp an toàn.

## Trong phạm vi
Index SQLite mỗi ổ + dung lượng cộng dồn cho Treemap; MFT + USN qua helper quyền cao;
quarantine + hoàn tác + dry-run; băm ba tầng + dọn trùng an toàn; dọn rác lập trình;
thu gọn WSL2; Startup/Services an toàn; hoàn thiện phát hành (ký số, tự cập nhật, test).

## Ngoài phạm vi (cần Change Request mới được thêm)
Thay Windows Explorer; Hybrid Cloud; Local AI/LLM; Semantic Tag; tự cài lại Windows;
EmptyWorkingSet; dọn trùng trên cloud (nếu làm sau: chỉ-đọc).

## 8 bất biến
1. Không xóa cứng dữ liệu người dùng. Ngoại lệ duy nhất: thư mục tái tạo được
   (build artifacts) và tệp tạm hệ thống, vẫn phải có dry-run và xác nhận.
2. Dry-run trước khi xóa; byte báo cáo khớp byte thực, sai số tối đa 1%.
3. DB index chỉ ở ổ cục bộ; từ chối mở DB trên đường dẫn mạng.
4. Whitelist chặn: thư mục Windows hệ thống, Program Files, tệp boot,
   tệp OneDrive chỉ-có-trên-cloud.
5. App chính không chạy Admin; phần cần quyền cao qua helper riêng.
   Nếu người dùng từ chối UAC, app chạy chế độ fallback.
6. Xử lý tệp bị khóa, symlink/junction loop, đường dẫn trên 260 ký tự.
7. Mọi số liệu hiệu năng đo trên máy thật, lưu docs/05-reports/.
8. storage-core không phụ thuộc UI; UI chỉ gọi qua lệnh Tauri.

## Chế độ quy trình
- ĐẦY ĐỦ (đụng dữ liệu người dùng hoặc quyền cao: S02, S04, S05, S06, S07, S08):
  spec 15 mục, 5 cổng G1 đến G5.
- GỌN (không phá hủy, không quyền cao: S00, S01, S03, S09):
  spec tối đa 2 trang gồm mục tiêu, phạm vi, contract, tiêu chí nghiệm thu;
  chỉ cần cổng G2 (đóng băng) và G4 (nghiệm thu).
Mọi bước đều phải có tiêu chí nghiệm thu mã Sxx-AC-nn đo được.

## Quy tắc đổi
Đổi phạm vi, contract hay bất biến: tạo docs/06-changes/CR-nnn.md, Bùi quyết định.

