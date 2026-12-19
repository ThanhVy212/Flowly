# Phase 0 — Source matrix (nguồn dữ liệu)

Cập nhật: 2026-12-16. Cột "trạng thái" chỉ có hai giá trị: **đã xác minh bằng
mẫu thật** hoặc **giả thuyết**. Đã xác minh: ngân hàng hiện tại **không gửi email
biến động số dư** (chỉ SMS và thông báo trong app), nên nguồn chính là sao kê tải
về + OCR ảnh thông báo/hóa đơn. Không đăng nhập ngân hàng trong app (D21).

## 1. Bảng nguồn

| Nguồn | Cách lấy | Định dạng | Trường cần | Độ trễ | Độ phủ | Nhập tay/tháng (ước tính) | Trạng thái | Mẫu cần |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| MB Bank — email giao dịch | IMAP + app password | email HTML/text | số tiền, chiều, thời điểm, số dư, nội dung, mã GD | — | **không có email** | — | **không khả dụng** (xác minh 2026-12-16) | — (bỏ qua) |
| MB — ảnh thông báo app | Chụp màn hình thông báo/lịch sử → OCR | PNG/JPG | số tiền, thời điểm, nội dung, số dư | theo lúc chụp | giao dịch lẻ | 5–10 phút/lần | **đã có engine**, chưa đo trên thông báo | 5–10 ảnh thật đã che |
| Hóa đơn giấy/ảnh | Chụp/scan → OCR | JPG/PNG/WebP | người bán, ngày, tổng, VAT, số HĐ | tức thời | chi phí có hóa đơn | 2–5 phút/lần | **đã đo 10 ảnh**: Windows `en-US` tổng 5/10; gói Tesseract `vie` tuỳ chọn tổng 8/10 (ngày 5/10) | duyệt nhãn 10 ảnh; gói Tesseract cài/gỡ riêng trong Cài đặt |
| Techcombank — email | như trên | email | như trên | phút–giờ | chưa rõ | 0–20 | **giả thuyết** | 20–30 email đã che (nếu có) |
| Techcombank — sao kê | Xuất CSV/Excel từ internet banking | CSV (Excel: **chưa hỗ trợ**) | ngày, diễn giải, số tiền/debit-credit, số dư, mã GD | theo kỳ sao kê | đầy đủ nếu xuất đúng kỳ | 20–60 phút/lần | **giả thuyết** | 1 file CSV thật (đã che) + tên cột |
| ACB — sao kê | Xuất CSV | CSV | như trên | theo kỳ | đầy đủ nếu xuất đúng kỳ | 20–60 phút/lần | **giả thuyết** (chỉ có file synthetic) | 1 file CSV thật (đã che) |
| MoMo — lịch sử | Xuất lịch sử từ app | CSV/Excel/PDF (**chưa hỗ trợ**) | thời điểm, số tiền, mô tả, mã GD, phí | theo lần xuất | đầy đủ | 15–30 phút/lần | **chưa bắt đầu** | 1 file export thật (đã che) |
| SMS ngân hàng (iOS) | Shortcut → HTTP listener | JSON | sender, nội dung | realtime | phụ thuộc thiết bị | 0 | **deferred** (cần iPhone) | — |
| Apple Pay / VNPay | Map thẻ → tài khoản nguồn | cấu hình | 4 số cuối, ngân hàng, tài khoản | — | — | 0 | **chưa có** | bảng map thẻ thật |
| Nhập tay | UI/CLI | — | — | tức thời | 100% | phần còn lại | đã có (CLI) | — |

## 2. Ngưỡng go/no-go (plan-v3 §1.1, §11.3)

- ≥ 80% giao dịch/tháng lấy được tự động **hoặc** nhập tay ≤ 30 phút/tháng.
- Có ít nhất 20 mẫu mỗi nguồn đã che, hoặc lý do rõ ràng nếu không có.
- Định dạng sao kê/MoMo được xác nhận; không còn "giả định CSV/Excel".

Hiện tại: **chưa đạt** vì chưa có mẫu thật. Xem
[`phase-0-go-no-go.md`](phase-0-go-no-go.md).

## 3. Cách gửi mẫu an toàn

1. Che số tiền: giữ 2 chữ số cuối (`45.xxx`), hoặc đổi toàn bộ số tiền.
2. Che số tài khoản: giữ 4 số cuối.
3. Che tên người, nội dung chuyển khoản, mã giao dịch (thay bằng `FT0001`).
4. Giữ nguyên: sender, subject, bố cục, nhãn tiếng Việt, vị trí số dư/mã GD.
5. Không commit mẫu thật vào repo. Đặt ngoài repo hoặc `packs/vn/tests/real/`
   (đã bị `.gitignore` chặn).

## 4. Điều đã kiểm chứng bằng test

- CSV debit/credit và signed: `crates/xu-ingest/src/statement.rs` (dữ liệu
  synthetic).
- Decode Windows-1258 (sao kê cũ) không panic.
- Template email full/partial/failed, sender allowlist:
  `crates/xu-ingest/src/template.rs` (dữ liệu synthetic).
- Dedup chéo nguồn, merge/unmerge, fingerprint import, undo batch: test trong
  `xu-storage`, `xu-ingest`.

Những test này chứng minh **engine**, không chứng minh **định dạng thật**.
