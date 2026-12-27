# Flowly — quản lý chi tiêu cá nhân (Windows-first)

<img src="docs/brand/flowly-logo.svg" alt="Flowly" width="72" align="left" />

Flowly (tên kỹ thuật trong mã nguồn: **Xu**) là ứng dụng quản lý chi tiêu cá nhân
cho người dùng Việt Nam: nhập giao dịch thủ công, nhập sao kê ngân hàng (CSV /
Excel), đọc ảnh hóa đơn bằng OCR có sẵn của Windows, dán tin nhắn/thông báo
ngân hàng, đọc email/SMS giao dịch theo template, chống trùng giữa các nguồn,
tách chi tiêu cá nhân/doanh nghiệp, báo cáo thu/chi, **quy đổi ngoại tệ
USD/CNY sang VND** và **backup mã hóa có kiểm thử restore**. Kế hoạch gốc:
[`plan-v3.md`](plan-v3.md).

Trạng thái hiện tại: **Giai đoạn 1 (lõi + CLI) đã chạy được** và **UI Tauri 2
đã chạy thật trên máy này** (11 màn hình, DB SQLCipher, báo cáo cá nhân / doanh
nghiệp, đa tiền tệ USD/CNY → VND, quản lý giao dịch / chuyển khoản / ngân sách
/ định kỳ / danh mục & tài khoản, kiểm tra & khôi phục backup). Giai đoạn 0 mới
xong phần kỹ thuật. IMAP, PDF, MoMo, parser sao kê thật, sync và template email
thật **chưa làm**; OCR hóa đơn đã có engine chạy được nhưng còn phụ thuộc gói
ngôn ngữ Windows (xem [`docs/phase-0-go-no-go.md`](docs/phase-0-go-no-go.md)).
Phần **hoãn có chủ ý**: DPAPI/app lock, biểu đồ, PDF/MoMo, OCR batch, mục tiêu /
công nợ, tag & luật phân loại trong UI (xem D35 trong nhật ký quyết định).

## Đã có gì

| Thành phần | Trạng thái |
| --- | --- |
| Schema P0 + migration + `op_log`/HLC | Xong (`docs/schema.sql`) |
| Schema v2: `scope` cá nhân/doanh nghiệp + trường kế toán | Xong (`docs/schema-v2.sql`, migration tự động) |
| Schema v3: đa tiền tệ — số tiền gốc + quy đổi VND + tỷ giá snapshot | Xong (`docs/schema-v3.sql`, migration tự động) |
| SQLCipher (khóa 32 byte), WAL, foreign keys | Xong; đã mở DB mã hóa thật (`cipher_version = 4.21.0`) trên máy này bằng toolchain GNU |
| Giao dịch: pending → confirm, sửa/xóa mềm, transfer, merge/unmerge | Xong, có test |
| Import sao kê theo profile TOML (CSV/UTF-8/cp1258 + Excel `.xlsx/.xls/.xlsb/.ods`), **map cột từ file trong app** + fingerprint chống trùng + undo batch | Xong, có test |
| Đọc email/SMS theo template TOML (full/partial/failed) | Xong engine, template còn **giả thuyết** |
| Dedup chéo nguồn (merge 1-1, ambiguous → flag) | Xong cho luồng email/SMS |
| Chuẩn hóa merchant + luật phân loại tiếng Việt | Xong, luật mặc định |
| Báo cáo: số dư, dòng tiền, top danh mục, theo tháng, lệch checkpoint + panel **Đối soát số dư** ở Tổng quan | Xong (kèm chi tiết: khoản chờ duyệt & nghi thiếu dòng sao kê) |
| Nguồn tiền theo tuần/tháng + báo cáo cuối tuần thứ 7 | Xong trong màn **Báo cáo** (mục *Nguồn tiền theo tuần / tháng*): tiền vào/ra/ròng, số dư đầu–cuối kỳ và vào/ra của từng tài khoản, thu nhập theo danh mục, **chi tiết từng hóa đơn / giao dịch trong kỳ** (người bán, ngày, số HĐ, các mặt hàng, VAT/giảm giá, ảnh hóa đơn gốc nếu đã lưu, tài khoản, số tiền), lịch sử các kỳ; chuyển khoản nội bộ chỉ đổi số dư tài khoản, không tính thu nhập/chi tiêu và không nằm trong danh sách hóa đơn. **Thứ 7** hàng tuần app hiện banner nhắc xem báo cáo tuần (kèm nháy taskbar 1 lần/tuần) cho tới khi bấm *Đã xem*; trạng thái lưu trong `app_meta` của DB mã hoá, offline hoàn toàn |
| Đa tiền tệ: hóa đơn/thẻ Visa USD, CNY → VND | Xong: nhập số ngoại tệ + tỷ giá, lưu snapshot; UI hiển thị **ngoại tệ + quy đổi VND**; báo cáo/tổng/CSV tính theo VND |
| Tách chi tiêu cá nhân / doanh nghiệp + báo cáo kế toán CSV | Xong; có test và kiểm chứng qua CLI + UI |
| Backup `.xubk`: Argon2id + XChaCha20-Poly1305 + zstd, verify, restore | Xong, roundtrip test xanh |
| CLI `xu` | Xong (các lệnh dưới đây) |
| UI Tauri 2 + SvelteKit | Xong 11 màn hình: Tổng quan, Nhập tay, Giao dịch, Duyệt & phân loại, Chuyển khoản, Ngân sách, Định kỳ, Báo cáo, Nhập sao kê, Quản lý, Cài đặt; đã chạy thật trên máy này bằng toolchain GNU (SQLCipher bật) |
| Giao dịch & chuyển khoản nội bộ trong UI | Xong: màn **Giao dịch** tìm/lọc/phân trang/sửa/xoá mềm/duyệt/gộp & hoàn tác gộp/xem ảnh hóa đơn; màn **Chuyển khoản** tạo 2 chân đã duyệt (VND↔VND hoặc VND↔ngoại tệ) và hủy liên kết |
| Danh mục & tài khoản | Xong màn **Quản lý**: sửa danh mục 2 cấp (chặn xoá nếu còn con/giao dịch/ngân sách/định kỳ/luật), sửa tài khoản (giữ nguyên loại tiền), lưu trữ / bỏ lưu trữ tài khoản |
| Ngân sách tháng | Xong repo + `budget_progress` + màn **Ngân sách**: hạn mức theo danh mục hoặc tổng, tự cộng danh mục con, dự báo giao dịch định kỳ còn lại, cảnh báo vượt hạn mức, lưu cờ chuyển tiếp |
| Giao dịch định kỳ | Xong repo + rrule đơn giản (`FREQ=DAILY|WEEKLY|MONTHLY|YEARLY;INTERVAL=n`) + màn **Định kỳ**: thêm/sửa/xoá/tạm dừng/kết thúc, ghi các kỳ đến hạn thành giao dịch chờ duyệt |
| Lịch sử nhập & hoàn tác | Xong màn **Nhập sao kê**: danh sách đợt nhập kèm số giao dịch còn sống, hoàn tác đợt (xoá mềm, vẫn còn trong backup) |
| Kiểm tra / khôi phục backup trong UI | Xong màn **Cài đặt**: chọn `.xubk`, nhập mật khẩu, xem manifest (số giao dịch, tổng số dư), khôi phục có xác nhận; trước khi thay DB app tự tạo backup an toàn `pre-restore-*.xubk` |
| Xuất CSV giao dịch cá nhân theo kỳ | Xong nút *Xuất CSV giao dịch trong kỳ* ở màn **Báo cáo** (UTF-8 BOM, CRLF, đủ dòng giao dịch + TỔNG CỘNG) |
| OCR hóa đơn (ảnh chụp/scan) | Xong engine `xu-ocr` (Windows.Media.Ocr, offline, nhiều lượt tiền xử lý rồi gộp từng trường) + khu vực **kéo thả ảnh hóa đơn** (hoặc bấm chọn ảnh) trong màn Nhập tay; đọc chi tiết hóa đơn điện tử (người bán, ngày, số hóa đơn, bảng hàng hóa, VAT, tổng tiền) và lưu kèm giao dịch. Lưu **ảnh hóa đơn nén WebP** (≤1600 px, ≤300 KB) trong DB (schema v5, `receipt_images`) để xem lại ở chi tiết giao dịch. Windows không có gói OCR tiếng Việt nên mặc định dùng `en-US`, dấu có thể sai — có **gói Tesseract tiếng Việt tuỳ chọn**, cài/gỡ riêng bằng 1 nút trong Cài đặt (app tự tải bản chính thức đã kiểm hash khi bấm nút; không kèm bộ cài) |
| Dán tin nhắn/thông báo ngân hàng → gợi ý giao dịch (1 tin hoặc nhiều tin) | Xong parser heuristic + nút "Phân tích tin nhắn" trong màn Nhập tay; nhiều tin có bảng xem trước + nhập hàng loạt; CLI `xu parse-notification [--batch]` |
| IMAP/OAuth, PDF, MoMo export, parser sao kê thật | Chưa (xem [`docs/manual-ingest-plan.md`](docs/manual-ingest-plan.md)) |

## Build

Yêu cầu chuẩn (khuyến nghị): **Visual Studio Build Tools 2022 + Desktop
development with C++**, Rust stable (MSVC), Node LTS, WebView2.

```powershell
cargo build --release            # SQLCipher mặc định
cargo test                       # cần toolchain C đầy đủ
```

Máy chưa có MSVC có thể build tạm bằng GNU + MSYS2 Perl (đúng cách đã dùng ở
đây):

```powershell
# Cần: MSYS2 (perl có ExtUtils::MakeMaker) + Strawberry Perl (gmake + DLL).
# Nếu `make` báo thiếu DLL, copy một lần:
#   mkdir $env:TEMP\xubin
#   copy C:\Strawberry\c\bin\gmake.exe $env:TEMP\xubin\make.exe
$env:PERL5LIB = ""
$env:Path = "C:\msys64\usr\bin;C:\Strawberry\c\bin;$env:USERPROFILE\.cargo\bin;C:\mingw64\bin;$env:TEMP\xubin;$env:Path"
cargo +stable-x86_64-pc-windows-gnu build -p xu-cli
```

Lần build đầu rất lâu (OpenSSL + SQLCipher, thực tế trên máy này ~80 phút; các
lần sau tính bằng giây). Đã xác nhận chạy thật: `cipher_version = 4.21.0
community` (xem [`docs/phase-0-go-no-go.md`](docs/phase-0-go-no-go.md)).

Chỉ để dev/test mà không cần SQLCipher (DB **không mã hóa**, tuyệt đối không
phát hành):

```powershell
cargo test --no-default-features --features plain
cargo build -p xu-cli --no-default-features --features plain
```

## UI desktop (Tauri 2 + SvelteKit)

Mã ở `apps/windows/` (SvelteKit 2 + Svelte 5, `adapter-static`) và
`apps/windows/src-tauri/` (backend Rust gọi thẳng các crate lõi, nên chống trùng,
op-log và backup hành xử y như CLI). 11 màn hình: **Tổng quan**, **Nhập tay**,
**Giao dịch**, **Duyệt & phân loại**, **Chuyển khoản**, **Ngân sách**,
**Định kỳ**, **Báo cáo**, **Nhập sao kê**, **Quản lý**, **Cài đặt** (OCR tiếng
Việt tuỳ chọn, kiểm tra/khôi phục backup), kèm panel backup ở sidebar.

Giao diện theo phong cách macOS (Sonoma/Sequoia): sidebar trong mờ, hairline
separator, corner liên tục, bảng dạng inset list, chữ kiểu SF, công tắc và
checkbox tuỳ biến, scrollbar mảnh. Có **ba chế độ giao diện** — Tự động (theo
Windows) / Sáng / Tối — chọn ở cuối sidebar, lưu trong `localStorage` và áp
trước lần vẽ đầu tiên. Toàn bộ bằng CSS, không thêm thư viện UI.

Thanh tiêu đề do **app tự vẽ** (`decorations: false`) với ba nút kiểu macOS và
vùng kéo riêng, vì Windows 10 tô chữ caption xám gần như không đọc được khi cửa
sổ mất focus ở theme tối. Ô nhập ngày hiển thị `dd/mm/yyyy` (lịch native vẫn
dùng được). **Giới hạn**: hộp thoại chọn/lưu file là của Windows/WebView2 nên
theo theme hệ điều hành, không theo theme app.

```powershell
cd apps\windows
npm install
npm run check     # svelte-check: 0 lỗi / 0 cảnh báo
npm run test:format  # test parser tiền/tỷ giá khớp Rust
npm run build     # SvelteKit -> apps\windows\build (Tauri nhúng thư mục này)

# Cách 1 — dev: cần Vite ở cổng 1420
npm run dev        # cửa sổ 1
npm run tauri dev  # cửa sổ 2 (hoặc `cargo run -p xu-windows`)

# Cách 2 — bản nhúng asset, không cần Vite
cargo build -p xu-windows --features custom-protocol
target\debug\xu-windows.exe
```

Trên máy chỉ có toolchain GNU (MSVC là default nhưng chưa cài), phải chỉ định
toolchain cho cả cargo và Tauri CLI — nếu không sẽ lỗi link MSVC:

```powershell
$env:RUSTUP_TOOLCHAIN = "stable-x86_64-pc-windows-gnu"
$env:PERL5LIB = ""
$env:Path = "C:\msys64\usr\bin;C:\Strawberry\c\bin;$env:USERPROFILE\.cargo\bin;C:\mingw64\bin;$env:TEMP\xubin;$env:Path"
npm run tauri dev
# hoặc: cargo run -p xu-windows   (đã có RUSTUP_TOOLCHAIN ở trên)
```

`custom-protocol` là feature của app: nhúng `build/` vào binary thay vì trỏ
`devUrl` (debug build mặc định luôn trỏ Vite). `npm run tauri dev` /
`npm run tauri build` tự bật feature này.

DB mặc định `%APPDATA%\xu\xu.db` (đổi bằng `XU_DB`), khóa `xu.key` nằm cạnh DB.
Đã kiểm chứng trên máy này: mở UI tạo DB mã hóa (SQLCipher 4.21.0), tạo tài
khoản, nhập giao dịch chờ duyệt, duyệt giao dịch; nhập sao kê CSV mẫu qua UI
(4 dòng, 0 trùng) và tạo backup `.xubk` từ UI — CLI `backup verify` xác nhận hợp
lệ. Sau đó CLI đọc đúng cùng DB (số dư 4.955.000 ₫). Hộp thoại **chọn ảnh** đã
bấm thử; hộp thoại **lưu** file (backup/CSV) vẫn chưa bấm thử.

Phân loại cá nhân/doanh nghiệp cũng đã chạy qua UI thật: nhập giao dịch doanh
nghiệp kèm nhà cung cấp/số hóa đơn/VAT/hoàn ứng, đổi loại ở trang Chờ duyệt,
xem panel tách chi tiêu ở Tổng quan và bảng tháng + bảng kế toán ở trang Báo
cáo; CLI đọc lại cùng DB thấy đúng `scope`, `vat_minor`, `reimbursable`.

**Quản lý chi tiêu hằng ngày trong UI**: màn **Giao dịch** gom tìm kiếm (nội
dung, đối tác, số HĐ, danh mục, tài khoản), lọc trạng thái / tài khoản / danh
mục / phân loại / khoảng ngày / chưa phân loại / có ảnh hóa đơn / đã gộp, phân
trang, sửa đầy đủ (kể cả ngoại tệ + tỷ giá, thông tin doanh nghiệp), duyệt,
xoá mềm, gộp trùng 2 bước và hoàn tác gộp; nút **Sửa** ở Tổng quan và Duyệt &
phân loại mở thẳng form sửa. Màn **Chuyển khoản** tạo cặp chân nội bộ đã duyệt
và cho hủy liên kết; màn **Ngân sách** xem tiến độ tháng + dự báo định kỳ; màn
**Định kỳ** quản lý quy tắc lặp và ghi các kỳ đến hạn thành giao dịch **chờ
duyệt**; màn **Quản lý** sửa/xoá danh mục 2 cấp và sửa/lưu trữ tài khoản (loại
tiền cố định). Màn **Nhập sao kê** thêm lịch sử đợt nhập + hoàn tác; màn **Cài
đặt** thêm kiểm tra & khôi phục backup (luôn tạo backup an toàn trước khi thay
DB); màn **Báo cáo** thêm xuất CSV giao dịch cá nhân theo kỳ. Chi tiết quyết
định: D35 trong [`docs/phase-0-decision-log.md`](docs/phase-0-decision-log.md).

**Sao kê chưa có profile**: màn Nhập sao kê có mục **Tạo profile từ file (map
cột)** — đọc 12 dòng đầu của CSV/Excel, hiện chữ cột, tự chọn dòng tiêu đề (dòng
đầu có ≥ 2 ô) và tự đoán cột theo tên; chọn lại cột Ngày, Số tiền (hoặc Ghi nợ +
Ghi có), Nội dung, Số dư, Mã GD và dấu phân cách CSV; lưu thành TOML (mặc định
`%APPDATA%\Flowly\statements\`) rồi xem trước ngay. Đã chạy thật với file `.xlsx`
và `.csv` tổng hợp; CLI đọc lại profile thấy đúng 2 dòng + 1 lỗi ngày.

**Đối soát số dư**: panel cùng tên ở Tổng quan — chọn tài khoản, ngày, nhập số
dư thực tế trên sao kê; bảng so với số dư sổ app (chỉ tính giao dịch đã duyệt có
ngày ≤ ngày đối soát), báo Lệch và Khớp/Lệch — kiểm tra. Ghi lại cùng tài khoản
và ngày là cập nhật đè. Với tài khoản đang lệch, khối chi tiết bên dưới liệt kê
giao dịch **chờ duyệt** đến ngày đối soát ("nếu duyệt hết sẽ khớp" / còn lệch bao
nhiêu) và cảnh báo **nghi thiếu dòng sao kê** khi chuỗi số dư sau giao dịch của
các dòng đã import bị đứt. Lệnh CLI tương ứng: `xu checkpoint add/list`,
`xu report drift` (in cùng chi tiết).

**OCR hóa đơn**: engine [`crates/xu-ocr`](crates/xu-ocr) dùng `Windows.Media.Ocr`
có sẵn trong Windows 10/11 — không tải model, không gửi ảnh lên mạng. Khung
**Kéo thả ảnh hóa đơn vào đây** (hoặc bấm chọn ảnh) ở màn Nhập tay điền người
bán, ngày, tổng tiền, số hóa đơn, VAT và **lưu toàn bộ dòng hàng/chi tiết** kèm
giao dịch; luôn hiện văn bản OCR thô để đối chiếu trước khi lưu. Khi lưu giao
dịch từ ảnh, app nén ảnh sang **WebP lossy ≤1600 px, ≤300 KB** và lưu trong DB
(bảng `receipt_images`, schema v5) để xem lại ở chi tiết giao dịch (nút *Xem ảnh
hóa đơn gốc*); ảnh gốc trên đĩa không bị sửa, nếu ảnh quá lớn không lưu được thì
giao dịch vẫn lưu và có thông báo. Khi Windows OCR không có engine `vi*`, app bỏ
dấu tiếng Việt đúng chuẩn (`Kem đánh răng` → `kem danh rang`) và nhận đúng đơn
vị khối lượng/SL (`kg`, `g`, `ml`, `l`, `chai`, `gói`, `hộp`…) để tránh ký tự rác
và không nhầm số lượng thành tiền. Parser còn lọc số điện thoại/địa chỉ/Wifi/
liên hệ (kể cả `ĐT` bị OCR thành `OT`) khỏi hàng hóa, VAT và tổng tiền; khi
dòng `Tổng:` bị mất số, app chỉ suy ra tổng nếu tổng các dòng hàng (trừ giảm
giá nếu có) khớp số `Khách đưa`/`Khách thanh toán`/`Khách đưa − Thối lại`, và
luôn gắn cảnh báo “Tổng tiền chưa đọc trực tiếp…” để bạn kiểm tra lại.

**Giao dịch đã duyệt nhưng chưa phân loại**: màn **Chờ duyệt** có panel
*Đã duyệt nhưng chưa phân loại* (gồm cả loại cá nhân/doanh nghiệp lẫn danh mục,
kể cả giao dịch đã duyệt từ trước); Tổng quan và Báo cáo có link *Phân loại ngay
→* khi bucket "Chưa phân loại" còn tiền. Có thể gỡ gán loại/danh mục để đưa về
chưa phân loại.

**OCR tiếng Việt (tuỳ chọn)**: Microsoft **không phát hành gói OCR `vi-VN`** cho
Windows (bảng FOD chính thức không có tiếng Việt; Settings → Tiếng Việt →
Language options cũng không hiện mục OCR), nên mặc định engine dùng `en-US`:
đọc số/ngày tốt nhưng **dấu tiếng Việt có thể sai**. Muốn đọc dấu chính xác, cài
**gói Tesseract tuỳ chọn** — không kèm trong bộ cài, gỡ riêng được:

- Màn **Cài đặt** → *OCR tiếng Việt (tuỳ chọn)*: chỉ có **một nút** *Cài OCR
  tiếng Việt* — bấm là app tự tải bản chính thức Tesseract 5.5.6 + `vie`/`eng`
  (`tessdata_fast`) qua HTTPS, kiểm kích thước + SHA-256, giải nén không cần
  quyền admin/không đụng registry rồi cài vào `%APPDATA%\xu\ocr\tesseract` (có
  thanh tiến độ, lỗi rõ ràng; không tải gì khi chưa bấm nút). Nút *Gỡ OCR tiếng
  Việt* xoá gói của Flowly. Hoặc tự cài Tesseract + `vie.traineddata` lên máy —
  app tự nhận (`Program Files`, `LocalAppData`, `PATH`, hoặc `XU_TESSERACT_DIR`).
- CLI: `xu ocr --languages`, `xu ocr --install`, `xu ocr --remove-pack` (nâng
  cao: `xu ocr --install-pack <zip>`).
- Nguồn, hash, giấy phép và chi tiết an toàn: [`docs/ocr-pack.md`](docs/ocr-pack.md).
  Khi gói đang bật, mỗi ảnh được đọc bằng **cả** Tesseract (6 lượt tiền xử lý)
  và Windows OCR (5 lượt); app chọn kết quả có điểm chất lượng cao hơn (đối
  chiếu tổng dòng hàng với tổng tiền, phạt tên/dòng hàng rác kiểu `MOTA CAFE`
  hay ký tự lạ của Tesseract), nên ảnh khó không bị kém đi khi cài gói:
  ảnh Tesseract yếu tự quay về Windows OCR kèm cảnh báo, ảnh Tesseract tốt giữ
  dấu tiếng Việt. Khi Tesseract lỗi hoặc thiếu `vie`, app tự quay về Windows
  OCR kèm cảnh báo. Đọc ảnh có gói mất khoảng 5–7 giây/ảnh (Windows-only 1–2
  giây).

Đo trên 10 ảnh thật (khi đã cài gói, chọn giữa Tesseract và Windows OCR):
ngày 8/10, tổng tiền 9/10, người bán 8/10, VAT 2/10, dòng hàng 9/10 ảnh có ít
nhất 1 dòng; so với chỉ Windows OCR: ngày 5/10, tổng tiền 7/10, dòng hàng
6/10, người bán 10/10 (trong đó có dòng rác như `Thu ngân:`/tên khách). Đã bấm thử hộp
thoại chọn ảnh native trên máy: chọn ảnh GÒ COFFEE → điền −334.000 ₫,
01/02/2022 + văn bản thô (hộp thoại **lưu** file vẫn chưa bấm thử).

**Dán tin nhắn/thông báo**: ngân hàng không gửi email, nên màn Nhập tay có mục
**Dán tin nhắn / thông báo ngân hàng** → dán nguyên văn SMS hoặc thông báo app →
bấm **Phân tích tin nhắn**. Parser gợi ý số tiền (âm/dương), ngày, 4 số cuối tài
khoản, nội dung, số dư và luôn kèm cảnh báo; không tự lưu. Dán **nhiều tin**
(mỗi tin cách nhau dòng trống) → bảng xem trước từng dòng, dòng lỗi giữ kèm lý do,
dòng trùng bị đánh dấu, bấm nhập hàng loạt để tạo `pending`. Cùng logic ở CLI:
`xu parse-notification --text "..." [--batch] [--json]`. Màn Nhập tay còn có
**cảnh báo trùng** (cùng tài khoản/số tiền/ngày ±1/nội dung; bấm Lưu lần nữa mới
lưu), **gợi ý danh mục** theo lịch sử merchant và nút **Hoàn tác giao dịch vừa
lưu**. Kế hoạch hoàn thiện phần thủ công:
[`docs/manual-ingest-plan.md`](docs/manual-ingest-plan.md).

Lưu ý khi build bằng GNU: `src-tauri/Cargo.toml` dùng `crate-type = ["rlib"]`
(không `cdylib`) vì MinGW chặn DLL quá 65.535 export
(`export ordinal too large`); bản desktop không cần `cdylib`. Gói cài NSIS
(`npm run tauri build`) cần tải NSIS lần đầu (cần internet); đã build thử
`target\release\bundle\nsis\Flowly_0.1.0_x64-setup.exe` trên máy này. Icon
đang là placeholder.

Mở `npm run dev` rồi xem bằng trình duyệt sẽ vào **chế độ xem trước**: dữ liệu
mẫu, các nút ghi bị vô hiệu (không có backend Tauri).

## Bắt đầu nhanh

```powershell
# 1. Tạo DB + khóa (khóa lưu tại <db>.key; hãy sao lưu file khóa!)
xu --db D:\xu\xu.db init

# 2. Tài khoản
xu --db D:\xu\xu.db account add "MB Bank" --type bank --opening "1.500.000" --last4 1234
xu --db D:\xu\xu.db account add "MoMo" --type ewallet

# 3. Giao dịch
xu --db D:\xu\xu.db txn add --account "MB Bank" --amount "-45.000" --note "GRAB* RIDE"
xu --db D:\xu\xu.db pending
xu --db D:\xu\xu.db confirm <id>
xu --db D:\xu\xu.db txn transfer --from "MB Bank" --to "MoMo" --amount "200.000" --confirm

# 3d. Giao dịch ngoại tệ (tài khoản VND nhập được USD/CNY; tỷ giá = VND cho 1 ngoại tệ)
xu --db D:\xu\xu.db txn add --account "MB Bank" --currency USD --amount "-12.50" --rate "25.400" `
  --note "NETFLIX (USD)"
xu --db D:\xu\xu.db txn add --account "MB Bank" --currency CNY --amount "-100" --rate "3.512" `
  --note "Hóa đơn Taobao"

# 3b. Đọc hóa đơn từ ảnh (offline, Windows.Media.Ocr; không cần DB)
xu ocr D:\hoadon\bill.jpg
xu ocr D:\hoadon\bill.jpg --json     # để máy khác đọc
xu ocr D:\hoadon\bill.jpg --text     # in văn bản thô để kiểm tra/chỉnh parser
xu ocr --languages                   # xem engine/ngôn ngữ OCR đang có
xu ocr --install                     # tuỳ chọn: tự tải + cài Tesseract tiếng Việt (kiểm SHA-256)

# 3c. Dán tin nhắn/thông báo ngân hàng → gợi ý (không lưu DB)
xu parse-notification --text "MB Bank: TK 1234 vừa ghi nợ -45.000VND lúc 12/12/2026 08:30. ND: GRAB* RIDE. Số dư: 1.234.567VND"
xu parse-notification --file tin-nhan.txt --json
xu parse-notification --batch --text "<dán nhiều tin cách nhau dòng trống>" --json

# 4. Nhập sao kê CSV hoặc Excel (xem trước, rồi nhập thật; Excel lấy sheet đầu tiên)
xu --db D:\xu\xu.db import statement acb.csv --account "MB Bank" `
  --profile packs\vn\statements\acb-csv.toml --dry-run
xu --db D:\xu\xu.db import statement acb.csv --account "MB Bank" `
  --profile packs\vn\statements\acb-csv.toml --confirm --categorize

# 5. Báo cáo
xu --db D:\xu\xu.db balance
xu --db D:\xu\xu.db report top --from 2026-12-01 --to 2026-12-31

# 5a. Cá nhân / doanh nghiệp (chỉ giao dịch đã duyệt mới vào báo cáo)
xu --db D:\xu\xu.db txn add --account "MB Bank" --amount "-2.000.000" --scope business `
  --party "Công ty TNHH ABC" --invoice "HD-001" --vat "181.818" --reimbursable
xu --db D:\xu\xu.db txn scope <id> personal
xu --db D:\xu\xu.db report scope --year 2026
xu --db D:\xu\xu.db report business --month 2026-12 --csv ke-toan.csv --mark-reported

# CSV kế toán: UTF-8 có BOM (Excel), ngày dd/mm/yyyy, VAT đã nằm trong tổng;
# dòng ngoại tệ có thêm cột tiền gốc, tỷ giá và cột VND vẫn là số nguyên.

# 5b. Đối chiếu số dư thực tế (từ sao kê) với sổ
xu --db D:\xu\xu.db checkpoint add --account "MB Bank" --balance "20.175.433"
xu --db D:\xu\xu.db report drift

# 6. Backup (mật khẩu riêng, không lưu ở đâu cả)
$env:XU_BACKUP_PASSWORD = "..."
xu --db D:\xu\xu.db backup create D:\xu\backup-2026-12-12.xubk
xu --db D:\xu\xu.db backup verify D:\xu\backup-2026-12-12.xubk
xu --db D:\xu\xu-new.db backup restore D:\xu\backup-2026-12-12.xubk --yes
```

`XU_DB` thay cho `--db`, `XU_DB_KEY` thay cho file khóa.

## Ngoại tệ & tỷ giá

- Giao dịch lưu **hai lớp**: `amount_minor` + `currency` (số gốc trên hóa đơn/thẻ,
  ví dụ `12,50 $` hoặc `¥100,00`) và `base_amount_minor` (quy đổi VND dùng cho
  tổng, số dư, báo cáo). Tỷ giá được chụp tại giao dịch
  (`fx_rate_num / fx_rate_den`, 1 ngoại tệ = bao nhiêu VND) nên sửa tỷ giá sau
  này không làm đổi lịch sử.
- Giao dịch ngoại tệ **bắt buộc có tỷ giá**; không bao giờ ngầm coi 1 USD = 1 VND.
  App không tự lấy tỷ giá từ internet.
- UI hiển thị cả hai: `ngoại tệ: 10,00 $ · quy đổi: 254.000 ₫`. Ô nhập tay có
  chọn tiền tệ, ô tỷ giá, xem trước quy đổi; tỷ giá gần nhất của cùng ngày được
  gợi ý lại (bảng `fx_rates`, sửa được trước khi lưu).
- Tài khoản ngoại tệ (USD/CNY) giữ số dư theo nguyên tệ; chỉ tài khoản VND mới
  nhập được giao dịch USD/CNY (trường hợp thẻ Visa VND thanh toán ngoại tệ).
- Báo cáo cá nhân/doanh nghiệp và CSV kế toán tổng hợp theo VND; CSV bổ sung cột
  loại tiền gốc, tiền gốc, tỷ giá. OCR hóa đơn nhận diện VND/USD/CNY.
- Giới hạn hiện tại: tin nhắn/thông báo ngân hàng có dấu hiệu ngoại tệ bị từ chối
  (chỉ nhập tay/OCR); nhập sao kê tự động cho tài khoản ngoại tệ chưa hỗ trợ vì
  thiếu tỷ giá từng dòng.

## Dữ liệu mẫu cần cấp (để làm parser thật)

Chi tiết định dạng, cách che dữ liệu và ví dụ:
[`docs/data-samples/README.md`](docs/data-samples/README.md). Tóm tắt:

- **Email ngân hàng**: chỉ cần nếu ngân hàng thực sự gửi email giao dịch. Nếu chỉ
  có SMS/app, bỏ mục này — dùng sao kê tải từ Internet Banking và ảnh thông báo
  trong app. Khi có email: 20–30 file `.eml` gốc mỗi ngân hàng (Gmail: Show
  original → Download Original; Outlook: kéo ra thư mục để lấy `.msg`), còn header
  và body HTML; không forward, không chụp màn hình.
- **Sao kê**: file gốc `.csv`/`.xlsx`/`.pdf` tải từ Internet Banking, 1–2 kỳ mỗi
  ngân hàng; giữ nguyên cột và định dạng số/ngày.
- **MoMo**: sao kê PDF/Excel (nếu app có), yêu cầu sao kê qua CSKH, export Excel
  từ MoMo Business, hoặc email biên lai/ảnh chụp toàn bộ lịch sử.
- **Ảnh hóa đơn**: đã nhận 10 ảnh, chuyển vào `packs/vn/tests/real/ocr_bill/`
  (đã gitignore); nhãn đối chiếu ở `docs/data-samples/ocr-labels.template.csv`.
- **Map thẻ ↔ tài khoản**: điền
  [`docs/data-samples/card-map.template.csv`](docs/data-samples/card-map.template.csv),
  quan trọng nhất là cột `appears_in_bank_statement` để tránh nhập trùng.
- Đặt file vào `docs/data-samples/inbox/` — thư mục này đã bị `.gitignore` chặn,
  không lên git.

## Cấu trúc

```
crates/
  xu-domain/      HLC, Money, transaction/account, dedup rules
  xu-storage/     SQLCipher, migrations, repositories, op_log
  xu-ingest/      template email/SMS, sao kê CSV/Excel, dán tin nhắn, dedup orchestration
  xu-categorize/  merchant normalization + luật phân loại
  xu-analytics/   truy vấn tổng hợp
  xu-backup/      .xubk format, verify, restore
apps/cli/         lệnh `xu`
apps/windows/     UI Tauri 2 + SvelteKit (Svelte 5); src-tauri/ là backend Rust
packs/vn/         template email + profile sao kê (đều ghi rõ "unverified")
docs/             schema, quyết định, threat model, ADR, nguồn dữ liệu
```

## Bảo mật — đọc trước khi dùng dữ liệu thật

- DB mã hóa bằng SQLCipher; khóa 32 byte lưu ở `<db>.key` (tạm thời). **Mất
  khóa = mất dữ liệu.** Tích hợp Windows Credential Manager/DPAPI còn ở backlog.
- Backup dùng **mật khẩu riêng**; không có mật khẩu thì không khôi phục được.
  Backup không phụ thuộc khóa SQLCipher.
- Windows Hello (khi có UI) chỉ là lớp xác thực, không phải khóa mã hóa.
- Build `--features plain` tạo SQLite **không mã hóa**. Không dùng để nhập dữ
  liệu thật.
- Không commit DB, file khóa, backup, mẫu email chưa che. `.gitignore` đã chặn.

Chi tiết: [`docs/threat-model.md`](docs/threat-model.md).

## Tài liệu

- [`docs/schema.sql`](docs/schema.sql) — schema P0 đã freeze
- [`docs/schema-v2.sql`](docs/schema-v2.sql) — migration 2: `scope` + trường kế toán
- [`docs/schema-v3.sql`](docs/schema-v3.sql) — migration 3: đa tiền tệ, quy đổi VND, tỷ giá snapshot
- [`docs/schema-v4.sql`](docs/schema-v4.sql) — migration 4: `transactions.details_json` (chi tiết hóa đơn/tin nhắn)
- [`docs/schema-v5.sql`](docs/schema-v5.sql) — migration 5: `receipt_images` (ảnh hóa đơn WebP nén, lưu trong DB)
- [`docs/phase-0-source-matrix.md`](docs/phase-0-source-matrix.md) — nguồn dữ liệu & mẫu cần
- [`docs/data-samples/README.md`](docs/data-samples/README.md) — cách cấp email/sao kê/MoMo và map thẻ
- [`docs/phase-0-decision-log.md`](docs/phase-0-decision-log.md) — quyết định kỹ thuật
- [`docs/threat-model.md`](docs/threat-model.md)
- [`docs/backup-format.md`](docs/backup-format.md) — đặc tả `.xubk`
- [`packs/vn/README.md`](packs/vn/README.md) — cách viết template email/sao kê
- [`docs/adr/0001-windows-first.md`](docs/adr/0001-windows-first.md)
- [`docs/adr/0002-no-sync-until-second-device.md`](docs/adr/0002-no-sync-until-second-device.md)
- [`docs/phase-0-go-no-go.md`](docs/phase-0-go-no-go.md) — kết luận khả thi
