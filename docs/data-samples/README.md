# Mẫu dữ liệu thật — cần gì và cấp dưới dạng nào

Mục đích: thay các template "giả thuyết" trong `packs/vn/` bằng parser đã kiểm
chứng trên dữ liệu thật. **Không commit dữ liệu thật.** Thư mục
`docs/data-samples/inbox/` đã được `.gitignore` chặn; để file ở đó (hoặc gửi
đường dẫn) là đủ.

## 1. Email ngân hàng (chỉ khi ngân hàng có gửi email)

> **Đã xác minh:** ngân hàng hiện tại **không gửi email biến động số dư** — chỉ
> có SMS (tốn phí) và thông báo trong app. Vì vậy **bỏ qua mục này** nếu không có
> email; dùng **sao kê tải từ Internet Banking** (mục 2) và **ảnh thông báo/hóa
> đơn** (mục 5). Mẫu email vẫn hữu ích nếu sau này đổi ngân hàng hoặc bật được
> email giao dịch.

### Định dạng ưu tiên: file `.eml` gốc

Cần **email gốc**, không phải ảnh chụp và không phải email forward.

- **Outlook**: kéo email ra thư mục (Outlook tạo `.msg`) hoặc File → Save As →
  `.msg`. `.msg` dùng được nhưng cần thư viện đọc thêm; `.eml` vẫn dễ nhất.
- **Gmail**: mở email → dấu `⋮` → **Show original** → **Download Original**
  (file `.eml`).
- **Thunderbird**: chuột phải → Save As → `.eml`.
- **Webmail khác**: tìm "Download message / Save as .eml / Xuất email".

File `.eml` phải còn **header** (`From`, `To`, `Date`, `Subject`,
`Message-ID`, `Content-Type`) và **body HTML/plain** như email gốc. Forward làm
mất header và đổi định dạng → parser sẽ học sai.

### Cần đủ các loại giao dịch, không chỉ 20 email giống nhau

Với mỗi ngân hàng, cố gắng có:

- báo nợ/ghi nợ (chi tiêu, chuyển đi, thanh toán hóa đơn),
- báo có/ghi có (lương, hoàn tiền, nhận chuyển khoản),
- giao dịch thẻ và giao dịch tài khoản (nếu email khác mẫu),
- số tiền có/không có dấu âm, có/không có chữ `VND`, phân cách `.` và `,`,
- giao dịch ngoại tệ (nếu có),
- email lỗi/hủy giao dịch (nếu có) để parser không nhập nhầm,
- 2–3 email có nội dung merchant lạ, nhiều dòng, có mã giao dịch.

**Không cần**: email OTP, cảnh báo đăng nhập, khuyến mại — trừ khi bạn muốn
parser bỏ qua chúng một cách chắc chắn.

### Che thông tin nhạy cảm nhưng giữ nguyên "hình dạng"

Đừng gõ lại email; sửa trực tiếp file `.eml` bằng find/replace:

| Trường | Cách che | Giữ nguyên |
| --- | --- | --- |
| Tên người | `NGUYEN VAN A` | vị trí, chữ hoa/thường |
| Số tài khoản/thẻ | đổi các số đầu, giữ 4 số cuối và **độ dài** (`0123456789` → `0000006789`) | số chữ số, dấu cách |
| Số tiền | nhân/chia cùng một hệ số cho cả bộ mẫu | dấu `.`/`,`, `VND`, dấu âm |
| Ngày giờ | dịch cùng một số ngày | định dạng ngày giờ |
| Merchant | có thể đổi tên, giữ cấu trúc (`GRAB* RIDE`, `SHOPEEPAY`) | tiền tố, dấu `*` |
| Email/điện thoại | `a@example.com`, `0900000000` | độ dài, domain dạng thật nếu cần |

Giữ nguyên **cấu trúc HTML/bảng** của email; parser dựa vào nhãn như
"Số tiền", "Nội dung", "Thời gian", "Số dư".

### Đặt tên và vị trí

```
docs/data-samples/inbox/
  mb/
    mb-2026-12-05-no.eml
    mb-2026-12-06-co.eml
  techcombank/
    tcb-2026-12-05-the.eml
  acb/
    ...
```

Tên file: `<ngân hàng>-<ngày>-<loại>.eml` là đủ; không cần đánh số thứ tự.

## 2. Sao kê ngân hàng

- Ưu tiên **file gốc** tải từ Internet Banking: `.csv`, `.xlsx`, hoặc `.pdf`.
- Không chụp màn hình; không dán vào Excel rồi lưu lại (mất encoding/định dạng).
- Nếu PDF có mật khẩu: gửi kèm mật khẩu hoặc bản đã bỏ mật khẩu.
- Cần 1–2 kỳ sao kê mỗi ngân hàng, có cả tháng bình thường và tháng có phí/lãi.
- Che tên/số tài khoản như mục 1, nhưng **giữ nguyên cột, tiêu đề cột, định dạng
  số và ngày** — đó chính là thứ parser cần.

## 3. MoMo — "export" cụ thể là gì?

MoMo cá nhân **không có một nút xuất CSV chuẩn giống ngân hàng**; tùy phiên bản
app và tài khoản, chọn một trong các cách sau (cách nào cũng dùng được):

1. **Sao kê giao dịch** (nếu app có): mục Ví → Lịch sử giao dịch → biểu tượng
   lọc/tùy chọn → "Sao kê" / "Yêu cầu sao kê"; thường nhận **PDF hoặc Excel qua
   email**. Gửi file nhận được, không cần chuyển sang CSV.
2. **Yêu cầu sao kê qua CSKH** (chat/hotline trong app): yêu cầu "sao kê giao
   dịch ví MoMo từ ngày … đến ngày …", nhận PDF/Excel.
3. **MoMo Business** (nếu bạn dùng ví doanh nghiệp): mục Báo cáo/Giao dịch →
   **Xuất Excel/CSV**.
4. Nếu không lấy được file: **forward email biên lai MoMo** (giữ nguyên, không
   forward dạng văn bản) hoặc chụp **toàn bộ màn hình lịch sử** (không cắt dòng,
   không che mất số tiền/ngày). Ảnh chụp sẽ được OCR để gợi ý, nhưng luôn phải
   sửa tay vì Windows OCR không có gói tiếng Việt (engine dùng `en-US`, dấu có thể sai).

Cần thấy rõ: ngày giờ, số tiền, chiều thu/chi, nội dung, người nhận/người gửi,
mã giao dịch, phí (nếu có). Nếu có cả chuyển tiền nội bộ giữa ví và ngân hàng
liên kết thì càng tốt — để parser đánh dấu là chuyển khoản, không tính là chi.

## 4. Bảng map thẻ ↔ tài khoản

Điền file [`card-map.template.csv`](card-map.template.csv) (mở bằng Excel hoặc
Notepad). Mỗi **thẻ/ví** một dòng. Giải thích cột:

| Cột | Ý nghĩa | Ví dụ |
| --- | --- | --- |
| `card_label` | Tên bạn muốn thấy trong app | `MB Visa credit` |
| `instrument_type` | `credit-card`, `debit-card`, `prepaid`, `ewallet` | `credit-card` |
| `issuer` | Ngân hàng/ví phát hành | `MB Bank` |
| `last4` | 4 số cuối in trên thẻ/ví | `1234` |
| `linked_account` | Tài khoản trong app mà thẻ này gắn với | `MB Bank` |
| `settlement_account` | Tài khoản bị trừ tiền khi trả sao kê thẻ tín dụng | `MB Bank` |
| `statement_source` | Nguồn sinh giao dịch | `email MB`, `CSV MB`, `PDF ACB`, `MoMo` |
| `appears_in_bank_statement` | Giao dịch thẻ có xuất hiện lại trong sao kê tài khoản không? (`yes`/`no`/`sometimes`) | `no` |
| `notes` | Ghi chú | `Thẻ phụ của vợ; sao kê ngày 15` |

Điểm quan trọng nhất là **`appears_in_bank_statement`**: nếu giao dịch thẻ xuất
hiện ở cả sao kê thẻ và sao kê tài khoản, parser phải gộp/không nhập trùng; nếu
chỉ có ở một nguồn thì cần biết nguồn nào.

Ví dụ tối thiểu:

```csv
card_label,instrument_type,issuer,last4,linked_account,settlement_account,statement_source,appears_in_bank_statement,notes
MB Visa credit,credit-card,MB Bank,1234,MB Bank,MB Bank,email MB,no,Sao kê ngày 15
ACB debit,debit-card,ACB,5678,ACB,ACB,CSV ACB,yes,Trừ trực tiếp tài khoản
MoMo,ewallet,MoMo,,MB Bank,MB Bank,MoMo,yes,Nạp/rút hiện trong sao kê MB
```

## 5. Ảnh hóa đơn cho OCR

10 ảnh đã được chuyển vào **`packs/vn/tests/real/ocr_bill/`** — thư mục này đã bị
`.gitignore` chặn (`packs/vn/tests/real/`), không lọt vào git. Các dạng đã thấy:
Bách Hóa Xanh (3), NANA Shop (2, nghi trùng), Gò Coffee, Korea Mini Mart, MOTA
Cafe, KEKO Việt Nam, 2 biên lai bán quần áo (một ảnh bị cắt mất tên/ngày).

Nhãn đối chiếu nằm ở [`ocr-labels.template.csv`](ocr-labels.template.csv):
`file`, `seller`, `date`, `invoice_number`, `total_vnd`, `vat_vnd`, `paid_vnd`,
`notes`. **Hãy mở file này kiểm tra/sửa** — đó chính là "đáp án" để đo OCR đúng
bao nhiêu %. Không cần nhập từng món; app chỉ cần người bán, ngày, tổng tiền,
VAT, số hóa đơn để điền sẵn form.

Engine mặc định: **`Windows.Media.Ocr`** (offline, có sẵn trong Windows 10/11,
không tải model, không gửi ảnh lên mạng) — xem
[`crates/xu-ocr`](../../crates/xu-ocr). Máy này có OCR `en-US` và
`zh-Hans-CN`. **Windows không phát hành gói OCR tiếng Việt**: bảng FOD chính
thức không có `OCR-vi-vn`, và Settings → Tiếng Việt → Language options cũng
không hiện mục OCR (chỉ Basic/Handwriting/Text-to-speech/Speech). Vì vậy không
thể cài `Language.OCR~~~vi-VN`; engine tự dùng `en-US`, đọc số/ngày tốt nhưng
dấu tiếng Việt có thể sai. Kiểm tra bằng `xu ocr --languages`. Đo trên 10 ảnh
với `en-US`: ngày 5/10, tổng tiền 5/10, người bán 10/10, VAT 1/10.

Muốn đọc dấu chính xác: cài **gói Tesseract tiếng Việt tuỳ chọn** (không kèm
bộ cài; chỉ tải khi bấm nút — xem [`docs/ocr-pack.md`](../ocr-pack.md)): màn
**Cài đặt** → *OCR tiếng Việt (tuỳ chọn)* → bấm **Cài OCR tiếng Việt** để app tự
tải/kiểm hash/cài (hoặc tự cài Tesseract + `vie.traineddata` lên máy để app tự
nhận). Đo với Tesseract 5.4 + `vie` (`tessdata_fast`) trên cùng 10 ảnh:
ngày 5/10, tổng tiền 8/10 (2 ảnh còn đọc sai chữ số), tên người bán giữ dấu tốt
hơn. Gỡ gói bằng nút trong Cài đặt hoặc `xu ocr --remove-pack`.

UI: màn **Nhập tay** → kéo thả ảnh vào khung **Kéo thả ảnh hóa đơn vào đây**
(hoặc bấm để chọn ảnh); CLI: `xu ocr <ảnh> [--json] [--text]`. Luôn hiện văn
bản OCR thô để đối chiếu trước khi lưu.

### Cách duyệt nhãn (khoảng 5 phút)

Mở `docs/data-samples/ocr-labels.template.csv` bằng **Notepad/VS Code** (lưu
UTF-8) hoặc Excel (**Data → From Text/CSV** → chọn UTF-8, phân cách dấu phẩy —
đừng mở đúp vì Excel có thể làm hỏng dấu). **Không đổi tên cột, không xoá
dòng**; tên có dấu phẩy thì bọc trong `"..."` như cột `notes`; không chắc thì
**để trống**, đừng đoán.

| Cột | Điền gì |
| --- | --- |
| `file` | Tên file ảnh trong `packs/vn/tests/real/ocr_bill/` — giữ nguyên |
| `seller` | Tên cửa hàng/công ty in trên bill; để trống nếu ảnh không có |
| `date` | `yyyy-mm-dd` (bill thường in `dd/mm/yyyy`); trống nếu không thấy |
| `invoice_number` | Số hóa đơn / số CT in trên bill |
| `total_vnd` | Tổng cuối cùng phải trả (đã gồm VAT), số nguyên không dấu chấm |
| `vat_vnd` | Tiền VAT in trên bill; trống nếu không có |
| `paid_vnd` | Số tiền thực trả/khách đưa (khác `total_vnd` khi làm tròn/điểm/trả thẻ) |
| `currency` | `VND` |
| `notes` | Ghi chú của bạn (không bắt buộc) |

Từng ảnh — mở ảnh trong thư mục trên và đối chiếu đúng các ô này:

| File | Nhãn hiện tại | Cần kiểm tra kỹ |
| --- | --- | --- |
| `272797314-…-n.jpg` | GÒ COFFEE · 2022-02-01 · HD010222-0134 · 334.000 · VAT 167.000 | Ngày có phải **01/02/2022** (không phải 02/01); VAT 167.000 |
| `5C42b1371ee6d0b889f7.jpg` | (trống tên) · 2022-04-11 · (trống số HĐ) · 1.710.000 | Ảnh có tên cửa hàng không; ngày 11/04/2022; tổng 1.710.000 |
| `664282a69630bb74aaea90f4e898ac99.png` | KOREA MINI MART - ĐỨC ANH · 2019-03-08 · 19000003 · 40.000 | Tên, ngày, số HĐ, tổng |
| `a3e5381a397cfddcf960600bc37c3567.png` | NANA SHOP - HÀNG XÁCH TAY · 2018-09-05 · 18000007 · 700.000 | Tên, ngày, số HĐ, tổng |
| `images (1).jpg` | MOTA CAFE · 2018-11-17 · 111800005 · 85.000 | Tên, ngày, số HĐ, tổng |
| `images (2).jpg` | giống hệt dòng NANA SHOP ở trên | Có phải **cùng một hóa đơn** chụp lại không — nếu có, ghi chú "trùng" (vẫn giữ dòng) |
| `images (3).jpg` | (trống tên) · 2019-08-14 · 19010904 · 3.515.000 | Ảnh có tên cửa hàng không; ngày, số HĐ, tổng |
| `images (4).jpg` | CÔNG TY TNHH CÔNG NGHỆ KEKO VIỆT NAM · 2022-07-11 · 22000007 · 6.479.000 | Dấu tên công ty, ngày, số HĐ, tổng |
| `images.jpg` | BÁCH HÓA XANH · 2026-02-04 · (trống số HĐ) · 307.802 · trả 300.000 | Ngày 04/02/2026; tổng 307.802 vs đã trả 300.000; số CT nếu thấy |
| `_119484119_bhx.jpg.webp` | BÁCH HÓA XANH · 2021-07-16 · 21070052990051966 · 187.954 · trả 187.500 | Số HĐ dài, tổng 187.954 vs đã trả 187.500 |

Duyệt xong lưu file và báo tôi; tôi sẽ chạy `xu ocr` trên cả 10 ảnh, đối chiếu
từng ô với nhãn và ghi lại tỷ lệ đúng (ngày / tổng tiền / người bán / VAT / số
HĐ). Chỉ khi bạn xác nhận các dòng này mới coi là "đáp án" (`verified`).

## 6. Sau khi bạn để file

Tôi sẽ:

0. **OCR**: Windows không có gói OCR tiếng Việt, nên đã thêm gói Tesseract tuỳ
   chọn (cài/gỡ riêng trong Cài đặt, xem [`docs/ocr-pack.md`](../ocr-pack.md)).
   Duyệt lại nhãn 10 ảnh để đo độ chính xác với `en-US` và với gói Tesseract
   `vie`; nếu vẫn chưa đủ mới cân nhắc PaddleOCR.
1. Đọc từng mẫu, ghi lại **cấu trúc thật** (header, nhãn, định dạng số/ngày).
2. Sửa template trong `packs/vn/`, thêm test bằng chính mẫu đã che.
3. Chạy dry-run trên toàn bộ mẫu, đối chiếu số dòng/số tiền, chỉ đánh dấu
   `verified` khi khớp.
4. Không đưa file thật vào git; chỉ test fixture đã che hoặc dữ liệu synthetic.
