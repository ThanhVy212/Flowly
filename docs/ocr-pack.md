# OCR tiếng Việt tuỳ chọn (Tesseract) — cài bằng 1 nút

Windows 11 **không phát hành gói OCR `vi-VN`** (xem
[`phase-0-decision-log.md`](phase-0-decision-log.md) D25), nên engine
`Windows.Media.Ocr` có sẵn chỉ đọc được với `en-US`: số tiền/ngày thường đúng
nhưng **mất dấu tiếng Việt**. Flowly vẫn chạy tốt nếu không cài gì thêm; phần
dưới là gói **tuỳ chọn**, cài và gỡ riêng, **không kèm trong bộ cài chính thức**
và **không tự tải gì từ mạng cho tới khi người dùng bấm nút cài** (D29).

## Thứ tự ưu tiên engine

1. Biến môi trường `XU_TESSERACT_DIR` (trỏ tới thư mục có `tesseract.exe`).
2. Gói Flowly quản lý: `%APPDATA%\xu\ocr\tesseract` (cài/gỡ trong **Cài đặt**).
3. Tesseract cài trên máy: `%ProgramFiles%\Tesseract-OCR`,
   `%ProgramFiles(x86)%\Tesseract-OCR`, `%LOCALAPPDATA%\Programs\Tesseract-OCR`.
4. `tesseract.exe` trên `PATH`.

Khi Tesseract đang bật và có `vie` (`--list-langs`), mỗi ảnh được đọc bằng
**cả hai engine**: Tesseract (6 lượt tiền xử lý/PSM khác nhau) và Windows OCR
(5 lượt tiền xử lý). Kết quả từng engine được gộp trường theo độ tin cậy, rồi
app chọn kết quả có điểm chất lượng cao hơn (số trường đọc được, chất lượng
dòng hàng, đối chiếu tổng dòng hàng với tổng tiền, phạt tên/dòng hàng rác của
Tesseract). Nhờ vậy **cài gói không
làm giảm chất lượng ảnh khó**: Tesseract thắng khi hoà/hơn điểm (giữ dấu tiếng
Việt); ảnh mà Tesseract đọc kém hơn Windows OCR sẽ quay về Windows OCR kèm
cảnh báo trong kết quả. Nếu Tesseract lỗi giữa chừng, app dùng Windows OCR và
ghi cảnh báo. Lệnh `xu ocr --languages` in engine đang dùng.

## Cài bằng 1 nút trong Cài đặt

Màn **Cài đặt → OCR tiếng Việt (tuỳ chọn)** chỉ có một nút **Cài OCR tiếng
Việt** (khi chưa cài) hoặc **Gỡ OCR tiếng Việt** (khi đã cài gói của Flowly):

- Bấm **Cài OCR tiếng Việt** → app tự tải, kiểm tra, giải nén và cài gói vào
  `%APPDATA%\xu\ocr\tesseract`; thanh tiến độ hiện từng bước và lỗi cụ thể nếu
  có. Không cần tự tìm/tải/tạo/chép file `.zip`; không cần đổi ngôn ngữ Windows.
- Không tải trước, không tải ngầm: mạng chỉ được gọi khi người dùng bấm nút
  (hoặc chạy `xu ocr --install`).
- Cài xong, engine đọc hóa đơn chuyển sang `vi-VN (Tesseract)` với `vie+eng`.
- Bấm **Gỡ OCR tiếng Việt** → xoá `%APPDATA%\xu\ocr\tesseract`, app quay về
  Windows OCR. Tesseract cài trên hệ thống (nếu có) không bị đụng tới.

### Nguồn tải cố định (pinned)

Mọi file đều tải qua **HTTPS** bằng `curl.exe` có sẵn của Windows (Windows 10
1803+), và **kiểm tra kích thước + SHA-256** trước khi dùng; file sai kích
thước/hash bị xoá và báo lỗi, gói cũ (nếu có) giữ nguyên.

| File | Nguồn | Kích thước | SHA-256 |
| --- | --- | --- | --- |
| `tesseract-ocr-w64-setup-5.5.6.20261219.exe` | GitHub `tesseract-ocr/tesseract` tag `5.5.6` | 20 531 742 | `094084a2c183be3b2d834ae5e15a942ebb85695ea164b1364e50d650c931d7e8` |
| `7zr.exe` | GitHub `ip7z/7zip` tag `26.06` | 600 064 | `e80db2dad715a6c5adabe292d31ed54e11f4e9b99ca349827b50573b175891bc` |
| `7z2606-x64.exe` | GitHub `ip7z/7zip` tag `26.06` | 1 659 704 | `9b697f65ecc2d9b0152f5ee96d72dde522a7827690349d9307935dacf40f42ec` |
| `vie.traineddata` | `tesseract-ocr/tessdata_fast` commit `87416418657359cb625c412a48b6e1d6d41c29bd` | 531 275 | `79df64caf7bcfb2a27df5042ecb6121e196eada34da774956995747636d5bfa1` |
| `eng.traineddata` | `tesseract-ocr/tessdata_fast` commit `87416418657359cb625c412a48b6e1d6d41c29bd` | 4 113 088 | `7d4322bd2a7749724879683fc3912cb542f19906c83bcc1a52132556427170b2` |

Tổng tải khoảng **26,2 MB**; gói cài xong trong `%APPDATA%\xu\ocr\tesseract`
khoảng **74 MB** (chỉ `tesseract.exe`, DLL, `tessdata/configs`,
`tessdata/tessconfigs`, `tessdata/pdf.ttf`, tài liệu giấy phép, `vie`/`eng` và
`flowly-pack.json`; không cài `osd`, không kèm công cụ phụ).

### Cách cài an toàn

- Tải vào thư mục tạm trong `%APPDATA%\xu\ocr`, kiểm SHA-256/kích thước từng
  file rồi mới dùng.
- **Không chạy bộ cài Tesseract** (nên không cần quyền admin/UAC, không đổi
  registry, không tạo shortcut Start Menu): dùng `7zr.exe` + `7z.exe` chính thức
  đã kiểm hash để giải nén gói NSIS vào thư mục tạm.
- Chỉ chép runtime portable sang `tesseract.new-<pid>`; chạy thử
  `tesseract.exe --list-langs` phải có `vie`; ghi `flowly-pack.json`; sau đó
  mới đổi tên thay thế gói cũ. Lỗi giữa chừng không làm mất gói đang chạy và
  không để sót thư mục tạm.
- Ảnh được chuyển tạm sang PNG (hỗ trợ cả WebP) rồi đưa cho Tesseract qua 6
  lượt tiền xử lý (phóng to 1200/2000 px, tăng tương phản/làm nét, PSM 4 và
  6) rồi gộp trường; không ghi log ảnh, không gửi ảnh lên mạng.

## CLI và cách nâng cao

```powershell
xu ocr --languages        # engine/ngôn ngữ OCR đang có
xu ocr --install          # tự tải + cài Tesseract kèm vie/eng (giống nút trong Cài đặt)
xu ocr --remove-pack      # gỡ gói Flowly quản lý
```

Người dùng nâng cao vẫn có thể tự cài Tesseract 5 + `vie.traineddata` lên máy
(app tự nhận) hoặc cài từ file `.zip` đóng gói sẵn bằng
`xu ocr --install-pack <file.zip>` (gói cần `tesseract.exe` + các DLL +
`tessdata/vie.traineddata`, có thể bọc trong một thư mục con; script tham khảo
`scripts/make-ocr-pack.ps1`). Đây chỉ là đường CLI nâng cao, không hiển thị
trong giao diện; giao diện chỉ có nút cài tự động.

## Giấy phép

Tesseract, `traineddata` và 7-Zip đều là phần mềm mã nguồn mở (Tesseract và
`tessdata_fast`: Apache-2.0; 7-Zip: LGPL/BSD). Chúng **không** nằm trong repo
hay bộ cài Flowly; app chỉ tải từ bản phát hành chính thức ở trên khi người dùng
bấm nút cài, sau khi kiểm hash cố định.

## Kiểm tra nhanh

```powershell
xu ocr --languages
xu ocr <ảnh-hóa-đơn> --text
```

Khi Tesseract `vie` đang hoạt động, dòng `OCR:` trong kết quả là
`vi-VN (Tesseract)` nếu Tesseract cho kết quả tốt nhất (thường giữ dấu tiếng
Việt), hoặc `en-US` kèm cảnh báo "Gói OCR tiếng Việt (Tesseract) đọc ảnh này
chưa tốt bằng Windows OCR..." nếu Windows OCR đọc tốt hơn. Nếu Tesseract lỗi
giữa chừng, Flowly tự quay về Windows OCR kèm cảnh báo.

Đo trên 10 ảnh hóa đơn thật (máy test, đã cài gói): mỗi ảnh mất khoảng 5–7
giây (chạy cả 6 lượt Tesseract và 5 lượt Windows OCR) so với khoảng 1–2 giây
khi chỉ dùng Windows OCR. Lần đọc đầu sau khi mở app có thể chậm hơn một chút
do khởi động tiến trình `tesseract.exe`.
