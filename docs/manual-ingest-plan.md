# Kế hoạch nhập liệu thủ công trước (M1 → M4)

Cập nhật: 2026-12-17. Thay cho giả định "tự động đọc email MB" trong plan-v3 §4.

## 1. Vì sao thủ công trước

- Ngân hàng cá nhân ở Việt Nam **không có API** và **không gửi email biến động số
  dư** (xác minh 2026-12-16): chỉ có SMS (tốn phí) và thông báo trong app.
- Đăng nhập/scrape ngân hàng bị loại (D21): phải lưu mật khẩu, vượt OTP/2FA, vi
  phạm điều khoản, rủi ro khóa tài khoản.
- Vì vậy đường đi thực tế là: người dùng **tự tải sao kê** và **dán/chụp thông
  báo**, app chỉ đọc dữ liệu người dùng đưa vào. Mục tiêu là làm phần thủ công
  nhanh, ít lỗi, có đối soát — không phải cố tự động hoá bằng mọi giá.

**Nguyên tắc chung**

1. Mọi nguồn (dán tay, OCR, CSV) chỉ tạo **gợi ý**; người dùng xem lại rồi lưu.
2. Giao dịch mới vẫn `pending` mặc định; không tự ghi vào số dư.
3. Luôn có đường sửa/xoá/undo; không tự xoá hay gộp im lặng.
4. Mỗi tháng đo **thời gian nhập** và **độ phủ**; vượt ngưỡng thì cắt phạm vi,
   không thêm cơ chế rủi ro.

## 2. M1 — Nhập tay & dán thông báo (xong phần lõi)

Đã có:

- [x] Form Nhập tay đầy đủ (tài khoản, số tiền, ngày dd/mm/yyyy, danh mục, loại
      cá nhân/doanh nghiệp, trạng thái).
- [x] **Dán tin nhắn/thông báo** → parser gợi ý số tiền (có dấu), ngày, 4 số cuối
      tài khoản, nội dung, số dư; cảnh báo khi không chắc.
- [x] **OCR hóa đơn từ ảnh** (Windows.Media.Ocr) → điền người bán, ngày, tổng,
      VAT, số hóa đơn; hiện văn bản thô.
- [x] Nhớ tài khoản dùng lần trước (localStorage).
- [x] CLI: `xu parse-notification --text "..." [--json]`, `xu ocr <ảnh>`,
      `xu ocr --languages`.
- [x] **Cảnh báo trùng mềm** khi lưu: cùng tài khoản + cùng số tiền + ngày ±1 +
      nội dung giống/một bên trống → cảnh báo, bấm Lưu lần nữa mới lưu.
- [x] **Gợi ý danh mục** theo lịch sử merchant (rời ô Nội dung → hiện danh mục
      đã dùng lần trước; bấm để chọn, không tự gán).
- [x] **Hoàn tác giao dịch vừa lưu** ngay màn Nhập tay (xoá mềm + điền lại form
      để sửa).
- [x] Hành vi "Lưu & nhập tiếp": sau khi lưu giữ tài khoản/ngày, xoá số tiền và
      nội dung; nhớ tài khoản dùng lần trước.
- [x] Sửa lỗi form: `addTransaction` luôn gửi `reimbursable` (trước đây lưu
      giao dịch không phải doanh nghiệp bị Tauri báo thiếu key).

- [x] **Dán nhiều tin nhắn** (mỗi tin cách nhau dòng trống; nếu mọi dòng
      trong một khối đều tự phân tích được thì coi mỗi dòng là một tin): xem
      trước bảng từng dòng (ngày, số tiền, nội dung, 4 số cuối), dòng không
      đọc được giữ lại kèm lỗi và lý do, dòng trùng bị đánh dấu đỏ và bỏ chọn,
      bấm **Nhập N giao dịch (chờ duyệt)** để tạo hàng loạt `pending`; sửa ô
      dán là xoá bảng xem trước. CLI: `xu parse-notification --batch --text
      "..." [--json]`. Chỉ nhập VND (tài khoản VND).

## 3. M2 — Sao kê tải từ Internet Banking

Hiện có:

- CSV + profile TOML (`packs/vn/statements/*.toml`), dry-run, fingerprint chống
  trùng, undo batch, encoding utf-8/cp1258.

Còn làm:

- [x] **Excel `.xlsx`** (cũng nhận `.xls/.xlsb/.ods`) bằng `calamine`: nhận
      diện theo magic bytes (ZIP/OLE), đọc **sheet đầu tiên**, dòng tiêu đề ở
      `skip_rows`, ô ngày kiểu Excel → `yyyy-mm-dd`, số → chuỗi; cùng profile
      TOML và fingerprint chống trùng như CSV. Đã chạy CLI + UI với file
      `.xlsx` tổng hợp (2 dòng mới, 1 lỗi ngày; nhập lại 0 mới/2 trùng).
- [ ] **PDF sao kê**: trích bảng text trước; OCR từng trang là phương án cuối.
- [x] **UI map cột**: chọn file → hiện 12 dòng đầu kèm chữ cột, tự chọn dòng
      tiêu đề (dòng đầu có ≥ 2 ô) và tự đoán cột theo tên; chọn cột Ngày, Số
      tiền (hoặc Ghi nợ + Ghi có), Nội dung, Số dư, Mã GD + dấu phân cách CSV;
      lưu thành profile TOML (mặc định `%APPDATA%\Flowly\statements\`) rồi xem
      trước ngay. Đã chạy UI thật với `.xlsx` và `.csv` tổng hợp; CLI đọc lại
      profile thấy đúng 2 dòng + 1 lỗi ngày.
- [ ] Bảng **map thẻ ↔ tài khoản** (`appears_in_bank_statement`) để sao kê thẻ
      vào đúng tài khoản.
- [ ] Checklist đầu tháng: nhắc tải sao kê kỳ trước cho từng tài khoản.

## 4. M3 — Đối soát & đo độ phủ

- [x] **Checkpoint + drift trên UI** (Tổng quan → panel "Đối soát số dư"): chọn
      tài khoản, ngày, nhập số dư thực tế từ sao kê; bảng hiện Sao kê / Sổ app /
      Lệch / Khớp hay "Lệch — kiểm tra" (ghi lại cùng ngày là cập nhật đè). Drift
      chỉ tính giao dịch **đã duyệt** có ngày ≤ ngày checkpoint, nên checkpoint
      cuối kỳ cũ không bị lệch khi nhập giao dịch tháng sau. Đã chạy UI thật:
      khớp 0 ₫ → sửa sai thành +302.000 ₫ → sửa lại khớp; CLI `report drift` đọc
      cùng DB khớp.
- [x] **Drift chi tiết** (dưới bảng đối soát, mỗi tài khoản đang lệch): liệt kê
      giao dịch **chờ duyệt** có ngày ≤ ngày checkpoint (tổng, và "nếu duyệt hết
      sẽ khớp" / "lệch còn bao nhiêu"); cảnh báo **nghi thiếu dòng sao kê** khi
      chuỗi số dư sau giao dịch của các dòng đã import bị đứt, kèm số tiền thiếu
      (âm = thiếu khoản chi). `xu report drift` in cùng chi tiết. Đã chạy UI thật:
      Ví thử lệch +50.000 ₫ do 1 khoản chờ duyệt -50.000 ₫ → "Nếu duyệt hết sẽ
      khớp"; Thẻ Visa lệch +55.000 ₫ kèm cảnh báo thiếu -55.000 ₫ giữa 02/12 và
      04/12 (số dư sau GD 9.955.000 → 9.800.000 ₫).
- [ ] Chỉ số **độ phủ tháng**: số giao dịch nhập / số dòng sao kê; thời gian nhập.
- [ ] Hàng đợi **chưa phân loại** + nhắc phân loại trước khi xuất báo cáo.

## 5. M4 — MoMo & ảnh lịch sử

- [ ] Nhận file export/sao kê MoMo (CSV/Excel) qua cùng pipeline M2.
- [ ] Ảnh chụp lịch sử MoMo: OCR từng dòng (số tiền + thời gian + nội dung) →
      bảng xem trước; người dùng sửa rồi nhập. Chỉ làm khi M1–M3 ổn định.
- [ ] Biên lai email (nếu có) qua template message hiện có.

## 6. Quy trình hằng tháng (SOP)

1. **Trong tháng**: giao dịch lẻ → dán thông báo/SMS vào app (10–20 giây/giao dịch).
2. **Đầu tháng sau**: tải sao kê kỳ trước của từng tài khoản → import (dry-run →
   xem lỗi → nhập).
3. **Đối soát**: nhập số dư cuối kỳ từ sao kê → xem drift; xử lý giao dịch thiếu.
4. **Phân loại**: dọn hàng chờ "chưa phân loại" → xuất báo cáo cá nhân/doanh nghiệp.

## 7. Ngưỡng quyết định

| Chỉ số | Ngưỡng | Nếu vượt |
| --- | --- | --- |
| Thời gian nhập/tháng | ≤ 30 phút | Cắt bớt nguồn, ưu tiên sao kê; không thêm scrape |
| Độ phủ giao dịch | ≥ 90% dòng sao kê | Bổ sung parser/Excel; kiểm tra tài khoản map |
| Drift số dư | = 0 sau đối soát | Chặn xuất báo cáo kế toán |
| Giao dịch chưa phân loại | 0 trước báo cáo | Nhắc ở Tổng quan/Báo cáo |

## 8. Việc cần người dùng cung cấp

1. 1–2 file sao kê gốc mỗi ngân hàng (CSV/XLSX/PDF) — không cần mật khẩu.
2. File export/sao kê MoMo, hoặc ảnh lịch sử không cắt dòng.
3. Bảng map thẻ ↔ tài khoản (`docs/data-samples/card-map.template.csv`).
4. Duyệt nhãn 10 hóa đơn (`docs/data-samples/ocr-labels.template.csv`).
5. Gói OCR tiếng Việt đã có (Tesseract tuỳ chọn, cài/gỡ riêng trong Cài đặt);
   chỉ cần duyệt nhãn 10 ảnh; không bắt buộc cài nếu chấp nhận `en-US` + đối
   chiếu tay.
