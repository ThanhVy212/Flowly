# Phase 0 — Kết luận khả thi (go / no-go)

Ngày: 2026-12-13 (cập nhật 2026-12-14: khung UI Tauri 2 chạy thật bằng GNU;
2026-12-15: schema v2 phân loại cá nhân/doanh nghiệp, báo cáo kế toán, thanh tiêu
đề tự vẽ; 2026-12-16: OCR hóa đơn bằng Windows.Media.Ocr, bỏ giả định email MB;
2026-12-17: dán nhiều tin nhắn, đọc sao kê Excel `.xlsx`;
2026-12-18: map cột sao kê → profile TOML, đối soát số dư + drift chi tiết trên UI).
Phạm vi: plan-v3, giai đoạn 0 + phần lõi giai đoạn 1.

## 1. Kết luận

| Hạng mục | Kết luận | Căn cứ |
| --- | --- | --- |
| Lõi dữ liệu trên Windows | **GO** | 66 test xanh; CLI chạy end-to-end |
| Phân loại cá nhân / doanh nghiệp + báo cáo kế toán | **GO** | schema v2, CSV UTF-8 BOM, đã kiểm chứng qua CLI và UI |
| OCR hóa đơn | **GO có điều kiện** | engine offline đã chạy trên 10 ảnh thật; Windows không có gói OCR tiếng Việt nên mặc định dùng `en-US`, dấu có thể sai; gói Tesseract `vie` tuỳ chọn cài/gỡ riêng đã hoạt động (tổng 8/10) |
| SQLCipher trên máy này | **GO (GNU)**, **GO sau khi cài MSVC** | đã mở DB mã hóa, `cipher_version = 4.21.0 community` |
| Backup/restore | **GO** | roundtrip test + restore thật vào DB mới, số dư khớp manifest |
| Parser ngân hàng thật | **NO-GO (chưa đủ dữ liệu)** | chưa có mẫu thật; mọi template là giả thuyết |
| Đăng nhập ngân hàng/MoMo trong app | **NO-GO (cố ý)** | không có API cá nhân; lưu mật khẩu/OTP là rủi ro, xem D21 |
| Email/IMAP | **NO-GO (chưa làm, và không còn bắt buộc)** | ngân hàng hiện tại không gửi email giao dịch |
| UI Tauri | **GO cho khung UI (GNU)** | đã chạy thật: DB mã hóa, tạo tài khoản, nhập + duyệt giao dịch qua giao diện |
| Sync / iOS | **NO-GO theo thiết kế** | chỉ một thiết bị; xem ADR 0002 |

Tóm tắt: **phần khó nhất về kỹ thuật (mã hóa, backup, dedup, schema) đã chạy
được trên đúng máy này**, và khung UI Tauri cũng đã chạy được bằng GNU. Phần còn
lại bị chặn bởi **dữ liệu thật** (parser) và **MSVC** (bản phát hành), không phải
bởi kiến trúc.

## 2. Đã chứng minh (có thể kiểm tra lại)

### 2.1 Test tự động — 94 test (93 nếu chưa có ảnh hóa đơn thật)

| Crate | Nội dung | Số test |
| --- | --- | --- |
| `xu-domain` | Money, HLC, dedup rules, parse ngày/giờ | 24 |
| `xu-storage` | schema/migration v1→v2, CRUD, op-log, import, dedup, transfer, merge, checkpoint, scope | 12 |
| `xu-ingest` | số tiền VN, CSV debit/credit/signed + skip_rows + cp1258, Excel `.xlsx` (calamine), template email, dán tin nhắn đơn + nhiều tin, đọc dòng đầu + lưu profile TOML | 30 |
| `xu-categorize` | bỏ dấu, chuẩn hóa merchant, luật ưu tiên | 6 |
| `xu-analytics` | số dư, dòng tiền, top, theo tháng, checkpoint drift theo ngày + chi tiết (chờ duyệt, đứt chuỗi số dư), tách cá nhân/doanh nghiệp + CSV kế toán | 9 |
| `xu-backup` | roundtrip, sai mật khẩu, sửa file, backup cũ | 4 |
| `xu-ocr` | tiền VN, ngày, tổng/VAT, nhãn bị OCR méo, smoke test 10 ảnh thật | 8 + 1 |

Chạy lại:

```powershell
cargo test -p xu-domain
cargo test -p xu-storage --no-default-features --features plain
cargo test -p xu-ingest --features plain
cargo test -p xu-categorize
cargo test -p xu-analytics --features plain
cargo test -p xu-backup --features plain
cargo test -p xu-ocr
```

`xu-ocr` chạy thêm `tests/ocr_local.rs` khi có ảnh thật; không có ảnh thì bỏ qua.

### 2.2 CLI end-to-end (đã chạy thật, DB tạm)

- `init` → sinh khóa + DB + danh mục tiếng Việt.
- `account add` (bank/ewallet), `txn add` (pending + confirmed), `txn transfer`,
  `txn set-category`, `txn delete`.
- `pending` / `confirm` — duyệt theo id.
- `import statement` — dry-run, nhập 3 dòng, nhập lại **0 trùng**, undo batch.
- `categorize` — GRAB → `Grab/Taxi`, WINMART → `Đi chợ`.
- `balance`, `report top`, `report monthly`, `report drift`, `checkpoint add/list`.
- `import message` với template MB (dữ liệu synthetic).
- `backup create/info/verify/restore` — restore vào DB mới, `doctor` báo DB hợp lệ.
- `txn add --scope personal|business --party ... --invoice ... --vat ...
  --reimbursable`, `txn scope <id>`, `report scope --year 2026`,
  `report business --month 2026-12 --csv <path> --mark-reported` — đã chạy trên
  DB tạm: tách đúng cá nhân/doanh nghiệp/chưa phân loại, so cùng kỳ năm trước,
  CSV có BOM `EF BB BF`, VAT tính từ tổng, `--mark-reported` bấm lại = 0 dòng.
- `ocr <ảnh> [--json] [--text]`, `ocr --languages` — chạy trên 10 ảnh thật;
  xem §2.6.
- `parse-notification --text "..." [--json]` — đã chạy với tin MB ghi nợ
  (−45.000 ₫, 12/12/2026, …1234, `GRAB* RIDE`, số dư 1.234.567 ₫) và tin thu
  Techcombank (+2.500.000 ₫, …5678, `NHAN LUONG`); tin chỉ có số dư bị từ chối.

### 2.3 SQLCipher

- Build GNU + MSYS2 Perl + Strawberry DLLs thành công (`openssl-sys`,
  `libsqlite3-sys` bundled SQLCipher).
- Chạy thật: mở DB với `PRAGMA key = "x'<64 hex>'"`, tạo bảng, đọc lại →
  `cipher_version = 4.21.0 community`.
- CLI `xu` bản mặc định (`sqlcipher`) đã chạy end-to-end trên DB mã hóa: `init`,
  `account add`, `txn add/pending/confirm`, `checkpoint add` (upsert cùng ngày),
  `txn transfer`, `txn set-category`, `txn delete`, `backup create/verify` và
  `restore` sang DB mới. `doctor` trên cả hai DB đều báo SQLCipher 4.21.0,
  `integrity: ok`, số dư khớp manifest.
- Đây là **xác nhận runtime**, không chỉ "compile được".

### 2.4 UI Tauri 2 + SvelteKit (đã chạy thật bằng GNU)

- `apps/windows`: SvelteKit 2 + Svelte 5, `adapter-static`; 5 màn hình (Tổng
  quan, Nhập tay, Chờ duyệt, Báo cáo, Nhập sao kê) + panel backup. Backend
  `apps/windows/src-tauri` gọi thẳng `xu-storage`/`xu-ingest`/`xu-analytics`/
  `xu-backup`, không viết lại logic.
- `npm run check` = 0 lỗi / 0 cảnh báo; `npm run build` ghi `build/` thành công.
- Build bằng toolchain GNU: `cargo build -p xu-windows` (debug, dùng `devUrl`)
  và `cargo build -p xu-windows --features custom-protocol` (nhúng asset, chạy
  độc lập không cần Vite). Phải dùng `crate-type = ["rlib"]` thay vì `cdylib`,
  nếu không MinGW báo `export ordinal too large` (giới hạn 65.535 export/DLL).
  Lưu ý: `rustup` vẫn để MSVC làm default, nên phải đặt
  `RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-gnu` (hoặc dùng `cargo +...gnu`)
  cho cả `cargo` và Tauri CLI.
- Đã kiểm chứng chuỗi thật trên DB mới: app tạo DB + khóa, hiển thị
  `SQLCipher 4.21.0 community`; tạo tài khoản "Vietcombank" (số dư đầu kỳ
  5.000.000 ₫); nhập giao dịch −45.000 ₫ ở trạng thái chờ duyệt; duyệt qua UI →
  "Đã duyệt 1 giao dịch". Sau đó CLI đọc cùng DB: số dư 4.955.000 ₫, chi
  45.000 ₫, 0 chờ duyệt, `doctor` = `integrity: ok`.
- Header DB tạo bởi UI không có magic `SQLite format 3` (đã mã hóa thật).
- Nhập sao kê qua UI với CSV mẫu 4 dòng + `packs/vn/statements/acb-csv.toml`:
  xem trước báo "4 dòng đọc được, 0 lỗi, encoding utf-8"; nhập thật báo "4 mới,
  0 trùng, 0 lỗi", số chờ duyệt từ 0 → 4.
- Tạo backup qua UI (mật khẩu 12+ ký tự): báo "Đã tạo backup: 5 giao dịch"; CLI
  `backup verify` xác nhận `.xubk` hợp lệ (Argon2id, XChaCha20, 5 giao dịch).
- Giao diện theo phong cách macOS, 3 chế độ Tự động/Sáng/Tối: đã chụp cửa sổ
  thật ở cả 5 màn hình × 2 theme; theme lưu qua lần khởi động lại.
- **Thanh tiêu đề tự vẽ** (`decorations: false`): nút đóng/thu nhỏ/phóng to kiểu
  macOS, kéo cửa sổ bằng vùng tiêu đề. Lý do: Windows 10 tô chữ caption xám gần
  như không đọc được khi cửa sổ mất focus ở theme tối. Đã bấm thử cả ba nút và
  kéo cửa sổ trên cửa sổ thật.
- **Ô ngày dd/mm/yyyy**: `DateField.svelte` phủ một `<input type="date">` trong
  suốt lên trên phần hiển thị `dd/mm/yyyy`, nên vẫn dùng lịch native của Windows
  nhưng không còn hiện `MM/DD/YYYY`. Ngày trong bảng cũng đổi sang `dd/mm/yyyy`.
- **Hộp thoại file**: đã bấm thử hộp thoại **chọn ảnh** native (OCR) trên cửa sổ
  thật — chọn file xong app nhận đúng đường dẫn. Hộp thoại **lưu** file (backup,
  CSV) và hộp thoại **chọn CSV** sao kê vẫn chưa bấm thử bằng tay (đã test bằng
  cách nhập đường dẫn thẳng vào ô).
- **Giới hạn đã biết**: hộp thoại file là của Windows/WebView2 nên theo theme hệ
  điều hành, **không** theo theme app; không sửa được từ phía app.
- **Chưa làm**: build release/NSIS, icon thật, DPAPI cho khóa.

### 2.5 Phân loại cá nhân / doanh nghiệp (đã kiểm chứng qua UI)

- Trang **Nhập tay**: chọn Chưa phân loại / Cá nhân / Doanh nghiệp; chọn Doanh
  nghiệp thì hiện thêm nhà cung cấp, số hóa đơn, VAT và "Cần hoàn ứng". Đã nhập
  thật một giao dịch doanh nghiệp −1.250.000 ₫ qua UI, CLI đọc lại thấy
  `scope: Business`, `vat_minor: 145455`, `reimbursable: true`, `business_party`.
- Trang **Chờ duyệt**: đổi loại từng dòng bằng combobox → báo "Đã chuyển sang
  chi tiêu cá nhân", CLI xác nhận `scope: Personal`.
- Trang **Tổng quan**: panel "Cá nhân & doanh nghiệp" hiện ba số (cá nhân, doanh
  nghiệp, chưa phân loại) chỉ từ giao dịch đã duyệt.
- Trang **Báo cáo**: bảng 12 tháng so cùng kỳ năm trước (tháng chưa có dữ liệu
  năm trước hiện `—` thay vì số ảo) + bảng chi phí doanh nghiệp theo tháng + nút
  xuất CSV cho kế toán.
- Duyệt 4 giao dịch qua UI → báo cáo doanh nghiệp tháng 12 có 5 dòng, tổng
  7.650.000 ₫, VAT 436.364 ₫, hoàn ứng 2.750.000 ₫; khớp với CLI.

### 2.6 OCR hóa đơn (đã chạy trên 10 ảnh thật)

- `xu ocr <ảnh>` gọi `Windows.Media.Ocr` với `vi-VN`, lùi về `en-US` nếu máy
  chưa có gói tiếng Việt (máy này đang là `en-US`) và in cảnh báo.
- Dựng lại hàng thị giác từ bounding box: nhãn `Tổng cộng` và số tiền ở cột bên
  phải được ghép về cùng một dòng trước khi parse, nên tổng tiền đọc đúng ở
  GÒ COFFEE (334.000 ₫, VAT 167.000 ₫), KOREA MINI MART (40.000 ₫), NANA SHOP
  (700.000 ₫), KEKO (6.479.000 ₫), BÁCH HÓA XANH (187.954 ₫).
- Kết quả 10 ảnh: **ngày 5/10, tổng tiền 5/10, người bán 10/10, VAT 1/10**.
  Ảnh mờ/cắt mất dòng tổng hoặc nghiêng nhiều bị bỏ trống thay vì đoán bừa; UI
  luôn cho sửa và hiện văn bản thô.
- UI: nút **Đọc hóa đơn từ ảnh** trong màn Nhập tay (chọn ảnh → điền người bán,
  ngày, số tiền âm, số hóa đơn, VAT → xem lại → lưu). Đã bấm thử bằng tay trên
  cửa sổ thật: chọn ảnh GÒ COFFEE qua hộp thoại native → form điền −334.000 ₫,
  01/02/2022, nội dung `GO coeec`, hiện cảnh báo `en-US` + văn bản OCR thô. Hộp
  thoại **lưu** file (backup/CSV) vẫn chưa bấm thử.
- Dữ liệu: ảnh ở `packs/vn/tests/real/ocr_bill/` (gitignore); nhãn ở
  `docs/data-samples/ocr-labels.template.csv`; test `tests/ocr_local.rs` tự bỏ
  qua khi không có ảnh.

### 2.7 Dán tin nhắn ngân hàng (đã chạy CLI + UI)

- Parser heuristic không cần template: số tiền có dấu/đơn vị/nhóm nghìn, ngày
  `dd/mm/yyyy`, `TK ...1234`, nội dung sau `ND:`/`Nội dung:` hoặc `tại ...`, số dư
  sau `Số dư`. Bỏ qua số dư khi chọn số tiền, bỏ số 4 chữ số trơn (năm/giờ/thẻ).
- 7 unit test: MB ghi nợ có số dư, thu không dấu, thông báo app nhiều dòng, số
  tiền không phân cách, chỉ có số dư (từ chối), không có số tiền (từ chối), tin
  chỉ có ngày.
- UI Nhập tay: mục **Dán tin nhắn / thông báo ngân hàng** → **Phân tích tin
  nhắn** điền số tiền/ngày/nội dung và hiện cảnh báo; nhớ tài khoản lần trước.
  Đã bấm thử trên cửa sổ thật với tin MB: form điền `-45.000`, `12/12/2026`,
  `GRAB* RIDE` + 2 cảnh báo (gợi ý và nhắc …1234).
- Giới hạn: tin nhắn quá khác chuẩn (nhiều số tiền, viết tắt lạ) có thể chọn sai
  số đầu tiên — vì vậy luôn cảnh báo và không tự lưu.

### 2.8 Nhập tay: trùng, gợi ý danh mục, hoàn tác (đã chạy UI thật)

- Lưu `-123.000` / `M1 TEST` lần 1 → "Đã lưu -123.000 ₫ — chờ duyệt" + dòng
  "Vừa lưu … [Hoàn tác giao dịch vừa lưu]".
- Nhập lại đúng y hệt, bấm Lưu → **chưa lưu**, hiện "Có thể trùng giao dịch đã
  có: -123.000 ₫ ngày 17/12/2026 — M1 TEST (chờ duyệt). Bấm Lưu giao dịch lần
  nữa nếu vẫn muốn lưu."; bấm lần 2 → lưu bình thường.
- Bấm **Hoàn tác** → "Đã hoàn tác giao dịch … — form đã điền lại để sửa." và
  form điền lại đủ trường.
- Gõ nội dung `SUGGEST ME` (đã có giao dịch cũ cùng nội dung, danh mục
  `Grab/Taxi`), rời ô → hiện "Gợi ý danh mục theo lịch sử: Grab/Taxi" dạng nút;
  chưa chọn danh mục thì ô danh mục vẫn trống.
- Sửa lỗi: `addTransaction` gửi `reimbursable: false` khi không phải doanh
  nghiệp (trước đây Tauri từ chối "missing required key `reimbursable`").
- OCR: ngôn ngữ `vi-VN` có trong danh sách ngôn ngữ Windows nhưng **Windows không
  phát hành gói OCR tiếng Việt** (`C:\Windows\OCR` chỉ có `en-us`, `zh-cn`;
  `xu ocr --languages` chỉ trả `en-US`, `zh-Hans-CN`; Settings không có mục OCR
  cho Tiếng Việt). Đây là giới hạn của Windows, không phải lỗi cài đặt; engine
  mặc định dùng `en-US` và cảnh báo dấu có thể sai.
- OCR tiếng Việt tuỳ chọn (D26): thêm backend Tesseract + màn **Cài đặt** cài/gỡ
  gói `.zip` riêng; đã chạy thật với Tesseract 5.4 + `vie` (`tessdata_fast`):
  `xu ocr --install-pack` → `vi-VN (Tesseract)` → `--remove-pack` sạch; 10 ảnh
  thật tổng tiền 8/10 (Windows `en-US`: 5/10), ngày 5/10. Không kèm trong bộ cài.

### 2.9 Dán nhiều tin nhắn & sao kê Excel (đã chạy CLI + UI thật)

- **Dán nhiều tin**: tin cách nhau dòng trống; nếu mọi dòng không trống trong
  một khối đều tự phân tích được thì mỗi dòng là một tin, ngược lại cả khối là
  một thông báo nhiều dòng. 5 unit test mới (tách khối, tách dòng, giữ khối
  nhiều dòng, dòng bị từ chối giữ kèm lỗi, khối nhiều dòng có dòng gợi ý).
- CLI `xu parse-notification --batch --text "..." [--json]`: 3 tin (2 phân tích
  được, 1 bỏ qua) in đúng số tiền/ngày/nội dung/4 số cuối và lý do bỏ qua.
- UI Nhập tay: dán 2 tin + 1 tin rác → "Đã tách 3 tin: 2 phân tích được, 1 bỏ
  qua"; bảng xem trước có checkbox, dòng rác giữ lại kèm lỗi; bấm
  **Nhập 2 giao dịch vào MB Bank (chờ duyệt)** → "Đã nhập 2 giao dịch từ tin
  nhắn vào MB Bank (chờ duyệt)".
- **Sao kê Excel**: `xu-ingest` dùng `calamine` (feature `dates`), nhận diện
  file theo magic bytes (ZIP/OLE) nên không phụ thuộc đuôi file; đọc sheet đầu
  tiên, ô kiểu ngày Excel → `yyyy-mm-dd`, số → chuỗi; dùng lại profile TOML
  (`skip_rows`, cột ngày/số tiền/nội dung/số dư/mã GD) và fingerprint chống
  trùng. 2 unit test mới dựng file `.xlsx` tổng hợp trong bộ nhớ (có dòng tiêu
  đề phía trên, dòng lỗi ngày, ô ngày kiểu Excel).
- **Chống trùng khi nhập hàng loạt** (chạy UI thật): dán lại 2 tin đã nhập → bảng
  tô vàng cả 2 dòng + ghi chú "Có dòng có thể trùng… — bỏ chọn dòng tô vàng rồi
  bấm nhập lại", không nhập gì; dán 3 tin trong đó 2 tin giống nhau → chỉ dòng
  trùng trong cùng lần dán bị tô vàng; bỏ chọn đúng dòng đó → nút đổi thành
  "Nhập 2 giao dịch…" → "Đã nhập 2 giao dịch từ tin nhắn vào MB Bank (chờ duyệt)".
- CLI trên file `.xlsx` tổng hợp (`skip_rows = 1`): dry-run "2 dòng đọc được,
  1 lỗi, encoding excel"; nhập batch "2 mới, 0 trùng bỏ qua"; nhập lại "0 mới,
  2 trùng bỏ qua". UI Nhập sao kê nhận `.csv,.txt,.xlsx,.xls,.xlsb,.ods`; xem
  trước và nhập thật cho cùng kết quả "2 mới, 0 trùng, 0 lỗi".

### 2.10 Map cột sao kê → profile TOML (đã chạy UI + CLI thật)

- `xu-ingest::statement` thêm `StatementProfile::validate()/to_toml()`,
  `peek_statement()`/`peek_statement_file()` trả 12 dòng đầu + định dạng
  (`csv`/`excel`) + dấu phân cách; dò dấu phân cách CSV (`;`, tab, `|`, `,`)
  theo độ rộng cột ổn định trên 5 dòng đầu, bỏ qua dòng mở đầu một ô.
- Tauri: `statement_head(file, maxRows, delimiter)` đọc lại file khi người dùng
  đổi dấu phân cách; `save_statement_profile` kiểm tra cột bắt buộc theo kiểu
  số tiền, ghi TOML (mặc định `%APPDATA%\Flowly\statements\<bank>.toml`) và trả
  đường dẫn. 3 unit test mới: roundtrip TOML + lỗi validate, dò dấu phân cách
  CSV, đọc dòng đầu Excel.
- UI Nhập sao kê: mục **Tạo profile từ file (map cột)** — đọc 12 dòng đầu, hiện
  chữ cột, tự chọn dòng tiêu đề (dòng đầu có ≥ 2 ô) và tự đoán cột theo tên;
  chọn lại cột Ngày/Số tiền (hoặc Ghi nợ + Ghi có)/Nội dung/Số dư/Mã GD; lưu
  profile rồi **xem trước ngay**; nhớ profile lần trước trong `localStorage`.
- Đã bấm thử UI thật với file `.xlsx` tổng hợp (tự chọn dòng 2, lưu
  `...\Flowly\statements\synthetic-acb.toml`, xem trước "2 dòng đọc được, 1
  lỗi") và file `.csv` tổng hợp (tự nhận `;`, lưu `mapped-acb.toml` không cần
  đuôi, xem trước "2 dòng đọc được, 1 lỗi, định dạng csv"). CLI đọc lại cả hai
  profile: đúng 2 dòng (12/12 −45.000 ₫, 11/12 +10.000.000 ₫) + lỗi ngày.

### 2.11 Đối soát số dư + drift trên UI (đã chạy UI + CLI thật)

- Lệnh Tauri mới: `checkpoints` (đọc `checkpoint_drift`) và `add_checkpoint(accountId,
  balance, date?)` (parse số dư theo tiền tệ tài khoản, kiểm tra ngày, ghi
  `balance_checkpoints` nguồn `manual`; cùng ngày thì cập nhật đè).
- `checkpoint_drift` sửa ngữ nghĩa: số dư app tính **tại ngày checkpoint**
  (mở đầu + giao dịch đã duyệt có `occurred_date <= as_of`), không còn cộng
  giao dịch tương lai vào checkpoint cũ; thêm `currency` vào kết quả. Test mới
  `checkpoint_drift_uses_balance_as_of_checkpoint_date` (checkpoint 03/12 bỏ qua
  khoản lương 05/12 và giao dịch 10/12).
- Panel **Đối soát số dư** ở Tổng quan: chọn tài khoản, ngày (DateField
  dd/mm/yyyy), nhập số dư thực tế; bảng Sao kê / Sổ app / Lệch / Khớp hoặc
  "Lệch — kiểm tra". Chạy thật trên DB demo: nhập 129.302.000 ₫ → Khớp (0 ₫);
  sửa thành 129.000.000 ₫ → Lệch +302.000 ₫ ("Lệch — kiểm tra"); nhập lại
  129.302.000 ₫ → Khớp. `xu report drift` đọc cùng DB: `129.302.000 ₫ …
  lệch 0 ₫ [khớp]`.

### 2.12 Drift chi tiết: giao dịch chờ duyệt + nghi thiếu dòng sao kê (đã chạy UI + CLI thật)

- `CheckpointDrift` có thêm `pending_rows` / `pending_sum_minor` (giao dịch
  `pending` có ngày ≤ ngày checkpoint) và `gaps` (đứt chuỗi số dư sau giao dịch
  của các dòng đã import có `balance_after_minor`). Test mới
  `checkpoint_drift_lists_statement_chain_gaps`: chuỗi 01/12 +10.000.000 →
  02/12 −45.000 (9.955.000) → 04/12 −100.000 (9.800.000, đáng lẽ 9.855.000) →
  05/12 +200.000 (10.000.000) sinh đúng 1 gap `missing_minor = -55.000`; giao
  dịch chờ duyệt sau ngày checkpoint không lọt vào; test cũ kiểm thêm pending
  −999.000 được gợi ý.
- Panel **Đối soát số dư** hiện khối chi tiết dưới bảng cho từng tài khoản lệch:
  danh sách khoản chờ duyệt kèm tổng, câu "Nếu duyệt hết sẽ khớp" (có link Duyệt
  ngay) hoặc "lệch còn … — vẫn cần kiểm tra thêm"; cảnh báo "Nghi thiếu dòng sao
  kê" kèm khoảng ngày, số tiền thiếu và số dư trước/sau.
- Chạy thật UI: **Ví thử** lệch +50.000 ₫, 1 khoản chờ duyệt −50.000 ₫ →
  "Nếu duyệt hết sẽ khớp"; **Thẻ Visa** lệch +55.000 ₫, không có khoản chờ duyệt,
  cảnh báo thiếu −55.000 ₫ giữa 02/12 và 04/12 (9.955.000 → 9.800.000 ₫).
  `xu report drift` in cùng chi tiết; tài khoản khớp (MB Bank) không in chi tiết.

## 3. Chưa chứng minh (và vì sao)

| Việc | Thiếu gì | Ảnh hưởng |
| --- | --- | --- |
| Parser sao kê MB/Techcombank/ACB đúng | 1–2 file sao kê thật đã che mỗi ngân hàng (email chỉ khi ngân hàng có gửi) | có thể nhập sai/không nhập được |
| MoMo | 1 file export thật + định dạng | chưa có parser |
| Excel/PDF sao kê | mẫu thật; PDF chưa có thư viện/mẫu | Excel `.xlsx/.xls/.xlsb/.ods` đã đọc được (sheet đầu, `skip_rows`, kiểm chứng bằng file tổng hợp); PDF chưa |
| IMAP/OAuth (tuỳ chọn) | tài khoản email + quyết định lưu token | không còn bắt buộc cho MVP |
| UI: hộp thoại lưu/chọn file | thao tác tay trên hộp thoại Windows | chọn ảnh OCR đã bấm thử; lưu backup/CSV/profile và chọn sao kê (CSV/Excel) còn dùng đường dẫn nhập tay |
| OCR tiếng Việt chính xác cao | đã có gói Tesseract `vie` tuỳ chọn + nhãn đã duyệt | Windows không có gói OCR `vi-VN`; mặc định `en-US` được 5/10 tổng tiền; gói Tesseract `vie` (cài/gỡ riêng) được 8/10, còn 2 ảnh sai chữ số |
| Build phát hành | MSVC + ký số (tùy chọn) | bản GNU chỉ để dev; NSIS chưa chạy |
| Crash safety | test giả lập kill -9 | mới dựa trên transaction/WAL |
| `cargo audit`/CI | cấu hình CI | chưa quét lỗ hổng định kỳ |

## 4. Điều kiện để chuyển giai đoạn 2

### Bắt buộc (chặn tiến độ)

1. **Mẫu dữ liệu thật đã che** — hướng dẫn chi tiết và mẫu điền:
   [`docs/data-samples/README.md`](data-samples/README.md). Cần:
   - 1–2 file sao kê gốc `.csv`/`.xlsx`/`.pdf` mỗi ngân hàng (tải từ Internet
     Banking, không chia sẻ mật khẩu),
   - 20–30 file `.eml` **chỉ khi** ngân hàng thực sự gửi email giao dịch,
   - MoMo: sao kê PDF/Excel, export từ MoMo Business, hoặc email biên lai/ảnh
     chụp toàn bộ lịch sử,
   - bảng map thẻ ↔ tài khoản theo
     [`docs/data-samples/card-map.template.csv`](data-samples/card-map.template.csv).
2. **Cài Visual Studio Build Tools 2022** + workload "Desktop development with
   C++" + WebView2 Runtime (cần quyền admin) để build phát hành bằng MSVC.

   Không còn chặn việc phát triển UI: frontend đã chốt SvelteKit và khung UI đã
   chạy bằng GNU (xem §2.4).
3. **OCR (không còn chặn code)**: duyệt lại
   `docs/data-samples/ocr-labels.template.csv` để đo với `en-US` và với gói
   Tesseract `vie` tuỳ chọn (đã có trong màn Cài đặt, xem
   [`docs/ocr-pack.md`](ocr-pack.md)); engine không gửi ảnh lên cloud.

### Nên có

3. Tên ứng dụng/namespace nếu muốn publish (`xu` đã bị chiếm trên crates.io).
4. Quyết định recovery key cho backup (hiện chỉ mật khẩu).
5. Có ổ/USB hoặc thư mục cloud để đặt backup định kỳ.

## 5. Rủi ro còn lại

| Rủi ro | Mức | Giảm thiểu |
| --- | --- | --- |
| Ngân hàng không gửi email/SMS miễn phí, sao kê trễ | cao | nhập từ file sao kê tự tải + OCR ảnh thông báo + nhập tay; đo thời gian nhập/tháng so với ngưỡng 30 phút |
| Định dạng email/sao kê thật khác giả thuyết | cao | template TOML sửa được không cần build lại; dry-run trước |
| OCR tiếng Việt sai dấu/số tiền | trung bình | không tự lưu, luôn hiện văn bản thô; gói Tesseract `vie` tuỳ chọn (8/10) hoặc Windows `en-US` (5/10) |
| Khóa DB nằm cạnh DB | trung bình | DPAPI/Credential Manager ở giai đoạn 2 (đã ghi threat model) |
| Quên mật khẩu backup | trung bình | cảnh báo rõ; cân nhắc recovery key |
| Dedup bỏ sót/gộp sai | trung bình | pending + flag + unmerge; không tự xóa |
| Giao dịch chưa phân loại bị bỏ quên | trung bình | luôn hiện riêng ở Tổng quan và Báo cáo; không tự gán mặc định |
| Build MSVC lỗi môi trường | thấp | đã có đường GNU dự phòng để dev |
| UI làm chậm lõi | thấp | CLI và lõi tách rời, UI chỉ gọi crate |

## 6. Đề xuất thứ tự tiếp theo

1. Nhận sao kê + bảng map thẻ → chỉnh `packs/vn/*` → dry-run trên mẫu thật →
   đánh dấu `verified` cho từng nguồn.
2. Hoàn thiện UI trên khung đã có: bấm thử hộp thoại **lưu** backup/CSV và chọn
   CSV sao kê (chọn ảnh OCR đã bấm thử), hiển thị danh mục/ngân sách. Thêm luật
   tự gợi ý cá nhân/doanh nghiệp theo merchant (chỉ gợi ý, không tự gán).
3. Cài MSVC + WebView2 → build `xu-cli` và `xu-windows` bản release, đóng gói NSIS.
4. Duyệt nhãn 10 ảnh, đo lại độ chính xác với `en-US` và gói Tesseract `vie`
   (cài/gỡ riêng trong Cài đặt); nếu vẫn cần tốt hơn mới cân nhắc PaddleOCR.
5. Cầu nối thông báo điện thoại (Android notification / iOS Shortcut) chỉ khi có
   thiết bị thứ hai; không lưu credentials ngân hàng.
6. PDF sao kê, MoMo, ngân sách, định kỳ (giai đoạn 3); bảng map thẻ khi có mẫu
   thật.

## Phụ lục — môi trường đã kiểm chứng

```
Windows (win32 x64)
Rust 1.100.1 — stable-x86_64-pc-windows-gnu
Node 24.18.0 / npm 12.0.2
WebView2 Runtime 158.0.4370.61
mingw-w64 gcc 13.1.0
MSYS2 tại C:\msys64 (perl có ExtUtils::MakeMaker)
Strawberry Perl (gmake + DLL)
SQLCipher 4.21.0 community (qua rusqlite bundled-sqlcipher-vendored-openssl)
Tauri 2.13.1 / SvelteKit 2.70 / Svelte 5.61 / Vite 6.4
```

Lệnh build đã dùng:

```powershell
$env:PERL5LIB=""
$env:Path="C:\msys64\usr\bin;C:\Strawberry\c\bin;$env:USERPROFILE\.cargo\bin;C:\mingw64\bin;$env:TEMP\xubin;$env:Path"
cargo +stable-x86_64-pc-windows-gnu build -p xu-cli
# UI: chạy `npm run build` trong apps\windows trước, rồi
cargo +stable-x86_64-pc-windows-gnu build -p xu-windows --features custom-protocol
```

Đây là đường **tạm** cho máy chưa có MSVC. Đường chuẩn vẫn là MSVC; xem
[ADR 0001](adr/0001-windows-first.md).
