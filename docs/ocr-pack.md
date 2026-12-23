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

## Thư viện gói OCR tiếng Việt (cục bộ, không tự tải)

Thay vì chỉ chọn file zip đơn lẻ, Flowly có **thư viện gói** trong **Cài đặt →
OCR tiếng Việt (tuỳ chọn) → Thư viện gói OCR tiếng Việt**:

- **Danh mục gói gợi ý** (metadata dựng sẵn trong app, không tải mạng):

  | Mã | Gói | Nguồn | Ngôn ngữ | Giấy phép | Kích thước ước tính |
  | --- | --- | --- | --- | --- | --- |
  | `tesseract-vie-fast` | Tesseract + `vie` (`tessdata_fast`) | `tesseract-ocr/tesseract` + `tesseract-ocr/tessdata_fast` | `vie`, `eng` | Apache-2.0 | ~25–40 MB |
  | `tesseract-vie-best` | Tesseract + `vie` (`tessdata_best`) | `tesseract-ocr/tesseract` + `tesseract-ocr/tessdata_best` | `vie`, `eng` | Apache-2.0 | ~50–70 MB |

  Mỗi mục hiển thị nguồn, giấy phép, ngôn ngữ, kích thước và trạng thái:
  **Đang dùng** / **Có sẵn trong thư viện** / **File trong thư viện không hợp lệ**
  / **Chưa có file trong thư viện**. App **không có nút tải tự động**; nguồn chỉ
  để tham khảo.

- **Thư mục thư viện:** `%APPDATA%\xu\ocr\library`. App quét các file `.zip` ở
  đây (tối đa 100 file) và kiểm tra cấu trúc zip mà không giải nén:
  `tesseract.exe` + `tessdata/vie.traineddata` (có thể kèm `eng`/`osd`, bọc
  trong một thư mục con cũng được). File hợp lệ có nút **Cài gói này**.
- **Gói tự tạo/khác:** đặt file `.zip` bất kỳ vào thư mục thư viện, hoặc bấm
  **Cài gói OCR từ file .zip…** để chọn ở bất kỳ đâu. Gói không khớp danh mục
  vẫn cài được (hiển thị ở danh sách *File trong thư viện*).
- **Metadata gói đã cài:** sau khi cài thành công, Flowly ghi
  `%APPDATA%\xu\ocr\tesseract\flowly-pack.json` (tên zip gốc, mã danh mục,
  giấy phép, nguồn) để hiển thị *Gói đã cài* và đánh dấu **Đang dùng**. Gỡ gói
  sẽ xoá cả thư mục này.
- **CLI:** `xu ocr --languages` in thêm gói đã cài, thư mục thư viện, trạng thái
  từng mục danh mục và từng file `.zip` trong thư viện; `xu ocr --install-pack
  <file.zip>` nhận cả đường dẫn trong thư viện; `xu ocr --remove-pack` gỡ gói
  Flowly quản lý.

## Cách A — cài Tesseract lên máy (không qua Flowly)

1. Cài Tesseract 5 cho Windows (ví dụ `winget install UB-Mannheim.TesseractOCR`
   hoặc bản cài trên GitHub `UB-Mannheim/tesseract`).
2. Chép `vie.traineddata` (bộ
   [`tessdata_fast`](https://github.com/tesseract-ocr/tessdata_fast) hoặc
   `tessdata_best`) vào `<thư mục Tesseract>\tessdata\`.
3. Mở **Cài đặt** trong Flowly → mục *OCR tiếng Việt (tuỳ chọn)* báo đang dùng
   `vi-VN (Tesseract)`. Gỡ bằng trình gỡ cài đặt của Tesseract.

## Cách B — gói `.zip` riêng cho Flowly / thư viện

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
# Tạo thẳng vào thư viện để app nhận diện gói tessdata_fast:
.\scripts\make-ocr-pack.ps1 `
  -TesseractDir "C:\Program Files\Tesseract-OCR" `
  -Out "$env:APPDATA\xu\ocr\library\flowly-ocr-vi-fast.zip"

# Hoặc bản tessdata_best:
.\scripts\make-ocr-pack.ps1 `
  -TesseractDir "C:\Program Files\Tesseract-OCR" `
  -TrainedDataDir "C:\tessdata_best" `
  -Out "$env:APPDATA\xu\ocr\library\flowly-ocr-vi-best.zip"
```

Tên file `flowly-ocr-vi-fast.zip` / `flowly-ocr-vi-best.zip` (hoặc
`flowly-ocr-vi.zip`) khớp danh mục gợi ý; tên khác vẫn cài được như **gói tự
tạo**. Mở lại **Cài đặt** để thấy trạng thái mới, bấm **Cài gói này từ thư
viện** hoặc **Cài gói OCR từ file .zip…** (chọn file vừa tạo). Hoặc CLI:
`xu ocr --install-pack flowly-ocr-vi-fast.zip`.

Gỡ trong app: **Cài đặt → Gỡ gói OCR của Flowly** (xoá
`%APPDATA%\xu\ocr\tesseract`, không đụng Tesseract cài trên máy; file zip
trong thư viện vẫn giữ nguyên để cài lại).
Hoặc CLI: `xu ocr --remove-pack`.

An toàn khi cài:

- chỉ giải nén vào thư mục tạm `%APPDATA%\xu\ocr\tesseract.new-<pid>`, từ chối
  đường dẫn tuyệt đối/`..`, giới hạn 512 MB / 5 000 file, bỏ qua file nằm ngoài
  thư mục chứa `tesseract.exe`;
- chạy thử `tesseract.exe --list-langs` và chỉ thay gói cũ khi bản mới có `vie`;
  gói cũ đang dùng không bị xoá nếu file zip lỗi; lỗi không để sót thư mục tạm;
- quét thư viện chỉ đọc central directory của zip, không giải nén, không thực
  thi file nào cho tới khi người dùng bấm cài;
- ảnh được chuyển tạm sang PNG (hỗ trợ cả WebP) rồi đưa cho `tesseract ... -l
  vie+eng --psm 6 stdout`; không ghi log ảnh, không gọi mạng.

## Giấy phép

Tesseract và các file `*.traineddata` dùng giấy phép Apache-2.0. Chúng **không**
nằm trong repo hay bộ cài Flowly; người dùng tự tải và tự chịu trách nhiệm về
bản Tesseract mình cài (nên tải từ bản phát hành chính thức của UB Mannheim /
`tesseract-ocr`). Ứng dụng không tải thay bất kỳ gói/dữ liệu nào.

## Kiểm tra nhanh

```powershell
xu ocr --languages
xu ocr <ảnh-hóa-đơn> --text
```

Khi Tesseract `vie` đang hoạt động, dòng `OCR:` trong kết quả là
`vi-VN (Tesseract)` và cảnh báo "dấu tiếng Việt có thể sai" biến mất. Nếu
Tesseract lỗi giữa chừng, Flowly tự quay về Windows OCR kèm cảnh báo.
