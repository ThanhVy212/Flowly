# Phase 0 — Source matrix (nguồn dữ liệu)

Cập nhật: 2026-12-12. Cột "trạng thái" chỉ có hai giá trị: **đã xác minh bằng
mẫu thật** hoặc **giả thuyết**. Hiện **chưa có mẫu thật nào**, nên mọi parser
ngân hàng đều là giả thuyết (plan-v3 §4.1, §11.2).

## 1. Bảng nguồn

| Nguồn | Cách lấy | Định dạng | Trường cần | Độ trễ | Độ phủ | Nhập tay/tháng (ước tính) | Trạng thái | Mẫu cần |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| MB Bank — email giao dịch | IMAP + app password (Gmail/Outlook) | email HTML/text | số tiền, chiều, thời điểm, số dư, nội dung, mã GD, 4 số cuối | phút–giờ | chưa rõ (có thể không có email cho mọi GD) | 0–20 | **giả thuyết** | 20–30 email thật đã che |
| Techcombank — email | như trên | email | như trên | phút–giờ | chưa rõ | 0–20 | **giả thuyết** | 20–30 email đã che |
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
