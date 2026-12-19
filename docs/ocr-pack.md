# OCR tiếng Việt tuỳ chọn (Tesseract)

Windows 11 **không phát hành gói OCR `vi-VN`** (xem
[`phase-0-decision-log.md`](phase-0-decision-log.md) D25), nên engine
`Windows.Media.Ocr` có sẵn chỉ đọc được với `en-US`: số tiền/ngày thường đúng
nhưng **mất dấu tiếng Việt**. Flowly vẫn chạy tốt nếu không cài gì thêm; phần
dưới là gói **tuỳ chọn**, cài và gỡ riêng, không kèm trong bộ cài chính thức
và không tự tải gì từ mạng.

## Thứ tự ưu tiên engine

1. Biến môi trường `XU_TESSERACT_DIR` (trỏ tới thư mục có `tesseract.exe`).
2. Gói Flowly quản lý: `%APPDATA%\xu\ocr\tesseract` (cài/gỡ trong **Cài đặt**).
3. Tesseract cài trên máy: `%ProgramFiles%\Tesseract-OCR`,
   `%ProgramFiles(x86)%\Tesseract-OCR`, `%LOCALAPPDATA%\Programs\Tesseract-OCR`.
4. `tesseract.exe` trên `PATH`.

Ứng dụng dùng Tesseract khi nó có `vie` (`--list-langs`); nếu thiếu hoặc lỗi
khi chạy thì quay về Windows OCR và ghi cảnh báo trong kết quả đọc hóa đơn.
Lệnh `xu ocr --languages` in đúng engine đang dùng.

## Cách A — cài Tesseract lên máy (không qua Flowly)

1. Cài Tesseract 5 cho Windows (ví dụ `winget install UB-Mannheim.TesseractOCR`
   hoặc bản cài trên GitHub `UB-Mannheim/tesseract`).
2. Chép `vie.traineddata` (bộ
   [`tessdata_fast`](https://github.com/tesseract-ocr/tessdata_fast) hoặc
   `tessdata_best`) vào `<thư mục Tesseract>\tessdata\`.
3. Mở **Cài đặt** trong Flowly → mục *OCR tiếng Việt (tuỳ chọn)* báo đang dùng
   `vi-VN (Tesseract)`. Gỡ bằng trình gỡ cài đặt của Tesseract.

## Cách B — gói `.zip` riêng cho Flowly

Gói là một file zip chứa:

```
tesseract.exe
*.dll                  (các DLL nằm cùng thư mục tesseract.exe)
tessdata/vie.traineddata
tessdata/eng.traineddata   (tuỳ chọn)
tessdata/osd.traineddata   (tuỳ chọn)
```

Các file có thể bọc trong một thư mục con (ví dụ `Tesseract-OCR/`) — Flowly tự
nhận. Nếu đã có Tesseract cài trên máy, tạo gói bằng script (PowerShell 5+):

```powershell
.\scripts\make-ocr-pack.ps1 `
  -TesseractDir "C:\Program Files\Tesseract-OCR" `
  -Out "$env:USERPROFILE\Downloads\flowly-ocr-vi.zip"
```

Cài trong app: **Cài đặt → Cài gói OCR từ file .zip…** (chọn file vừa tạo).
Hoặc CLI: `xu ocr --install-pack flowly-ocr-vi.zip`.

Gỡ trong app: **Cài đặt → Gỡ gói OCR của Flowly** (xoá
`%APPDATA%\xu\ocr\tesseract`, không đụng Tesseract cài trên máy).
Hoặc CLI: `xu ocr --remove-pack`.

An toàn khi cài:

- chỉ giải nén vào thư mục tạm `%APPDATA%\xu\ocr\tesseract.new-<pid>`, từ chối
  đường dẫn tuyệt đối/`..`, giới hạn 512 MB / 5 000 file, bỏ qua file nằm ngoài
  thư mục chứa `tesseract.exe`;
- chạy thử `tesseract.exe --list-langs` và chỉ thay gói cũ khi bản mới có `vie`;
  gói cũ đang dùng không bị xoá nếu file zip lỗi;
- ảnh được chuyển tạm sang PNG (hỗ trợ cả WebP) rồi đưa cho `tesseract ... -l
  vie+eng --psm 6 stdout`; không ghi log ảnh, không gọi mạng.

## Giấy phép

Tesseract và các file `*.traineddata` dùng giấy phép Apache-2.0. Chúng **không**
nằm trong repo hay bộ cài Flowly; người dùng tự tải và tự chịu trách nhiệm về
bản Tesseract mình cài (nên tải từ bản phát hành chính thức của UB Mannheim /
`tesseract-ocr`).

## Kiểm tra nhanh

```powershell
xu ocr --languages
xu ocr <ảnh-hóa-đơn> --text
```

Khi Tesseract `vie` đang hoạt động, dòng `OCR:` trong kết quả là
`vi-VN (Tesseract)` và cảnh báo "dấu tiếng Việt có thể sai" biến mất. Nếu
Tesseract lỗi giữa chừng, Flowly tự quay về Windows OCR kèm cảnh báo.
