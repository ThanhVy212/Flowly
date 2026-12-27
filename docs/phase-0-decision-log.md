# Phase 0 — Decision log

Ngày: 2026-12-12. Mỗi mục ghi **quyết định**, **lý do**, **hệ quả**. Các quyết
định kiến trúc lớn có ADR riêng.

## D1. Windows-first, không sync cho tới khi có thiết bị thứ hai

- Lý do: hiện chỉ có một PC Windows, không có Mac/iPhone. Sync là 10–16 tuần và
  là nguồn lỗi dữ liệu lớn nhất.
- Hệ quả: schema vẫn có `device_id`, HLC, `op_log` để không phải migrate lại;
  nhưng không viết `xu-sync` ở giai đoạn này.
- ADR: [0001](adr/0001-windows-first.md), [0002](adr/0002-no-sync-until-second-device.md).

## D2. Workspace Cargo, crate `xu-*`

`crates/xu-domain`, `xu-storage`, `xu-ingest`, `xu-categorize`, `xu-analytics`,
`xu-backup`; `apps/cli`. Tên package là `xu-cli`, binary là `xu`.

- Lý do: tách domain khỏi storage để test nhanh; CLI dùng chung crate với UI sau.
- Hệ quả: **`xu` đã tồn tại trên crates.io** → nếu publish phải đổi tên
  (ví dụ `xu-ledger`, `xumoney`). Chưa publish nên chưa chặn.

## D3. SQLCipher + khóa 32 byte; khóa tạm ở `<db>.key` / `XU_DB_KEY`

- Lý do: cần mã hóa file DB ngay từ đầu; Credential Manager/DPAPI cần UI hoặc
  crate `windows`, để giai đoạn 2.
- Hệ quả: `xu keygen` sinh khóa hex 64 ký tự; `init` tự tạo `<db>.key`. **Mất
  khóa là mất dữ liệu.** Không log khóa. Backup dùng mật khẩu riêng, không phụ
  thuộc khóa này.
- Tương lai: bọc khóa bằng DPAPI + Credential Manager, hoặc Argon2id từ mật
  khẩu người dùng; giữ nguyên `Db::open(key_hex)`.

## D4. Schema P0 freeze; thêm `transactions.import_fingerprint`

- Lý do: plan-v3 §3.6 yêu cầu chống trùng khi nhập lại cùng file; fingerprint
  theo nội dung dòng ổn định hơn `external_ref` (sao kê có thể thiếu mã GD).
- Hệ quả: `docs/schema.sql` có thêm cột + unique partial index
  `ux_transactions_import_fingerprint`. Đã ghi chú trong file schema.
- Không đổi: mọi bảng nghiệp vụ có `created_at/updated_at/device_id/deleted_at`;
  `op_log` và `fx_rates` bất biến.

## D5. Mọi ghi đều đi kèm `op_log` trong cùng transaction

- Lý do: nền cho sync sau này; nếu thiếu op-log thì không thể merge.
- Hệ quả: repository không được `UPDATE` trực tiếp mà không `append_op`. HLC
  tăng đơn điệu theo `(timestamp, counter, device_id)`.

## D6. Giao dịch mới mặc định `pending`

- Lý do: nguyên tắc "thà trùng còn hơn sót" chỉ an toàn nếu người dùng duyệt;
  pending không tính vào số dư.
- Hệ quả: `balance`, `cashflow`, `top_categories` chỉ tính `confirmed` và bỏ
  `merged_into_id`.

## D7. Dedup: merge 1-1, ambiguous thì flag, không tự quyết

- Lý do: gộp sai gây sai số dư; im lặng bỏ qua gây sót.
- Hệ quả: cùng nguồn → chỉ flag `suspected_duplicate_of`; khác nguồn → merge
  nếu đúng 1 ứng viên trong cửa sổ ±90 giây, cùng tài khoản, cùng số tiền;
  nhiều ứng viên → flag cả hai chiều. Có `unmerge`.
- Trùng `external_ref` (cùng mã GD ngân hàng) bị từ chối như "exact duplicate",
  không tạo bản ghi thứ hai. Không tự merge vì bản ghi gốc có thể là import.

## D8. Backup `.xubk` v1: JSONL + zstd + Argon2id + XChaCha20-Poly1305

- Lý do: phải restore được trên máy mới, không phụ thuộc khóa SQLCipher; verify
  được mà không cần DB.
- Tham số: Argon2id m=64 MiB, t=3, p=1, salt 16 byte; nonce 24 byte; header
  plaintext có manifest, nhưng header được xác thực bằng AEAD associated data.
- Hệ quả: đổi tham số KDF vẫn restore được bản cũ (tham số nằm trong header).
  Chi tiết: [`backup-format.md`](backup-format.md).

## D9. Fingerprint import = SHA-256(account, ngày, số tiền, diễn giải, số dư)

- Lý do: ổn định khi nhập lại cùng file; không phụ thuộc mã GD (có ngân hàng
  không xuất mã).
- Hệ quả: sửa diễn giải trong file → fingerprint đổi → có thể nhập trùng. Chấp
  nhận: undo theo batch là lối thoát.

## D10. Phân loại bằng luật deterministic, không ML

- Lý do: giải thích được, test được, không cần dữ liệu huấn luyện.
- Hệ quả: `xu-categorize` chuẩn hóa merchant (bỏ dấu, bỏ từ nhiễu, bỏ mã tham
  chiếu) + luật ưu tiên. `xu categorize` áp dụng bộ luật mặc định; sửa tay sau.

## D11. Feature `sqlcipher` (mặc định) và `plain` (chỉ dev)

- Lý do: máy chưa có MSVC/Perl vẫn phải chạy test được.
- Hệ quả: `xu-storage` không bật feature mặc định; `xu-cli` mặc định bật
  `sqlcipher`, có `--features plain`. Build `plain` in cảnh báo trong `doctor`
  và `init`. **Không phát hành build `plain`.**

## D12. Tiền là số nguyên minor units; thời gian là text UTC

- Lý do: không dùng float cho tiền; SQLite không có kiểu thời gian.
- Hệ quả: VND minor = đồng; USD minor = cent. `occurred_at` dạng
  `YYYY-MM-DDTHH:MM:SS.ffffffZ`, `occurred_date` dạng `YYYY-MM-DD`.

## D13. Parser số tiền tiếng Việt chặt

- Chấp nhận `1.234.567`, `1.234.567,89`, `-45.000`, `(45.000)`, `45.000-`,
  `+50.000 VND`, `45.000 đ`, `$12.50`.
- Từ chối chuỗi có chữ khác ngoài mã tiền tệ (tránh template bắt nhầm cả câu).
- Hệ quả: VND không có phần thập phân; USD/EUR dùng dấu `.`/`,` linh hoạt.

## D14. Chưa làm: Tauri UI, IMAP, Excel, PDF, MoMo, DPAPI, sync, iOS

- Lý do: cần mẫu thật/toolchain (MSVC, WebView2) và đúng thứ tự plan-v3.
- Hệ quả: README và go/no-go ghi rõ; không thêm feature giữa giai đoạn.

## D15. Ba chi tiết an toàn dữ liệu phát sinh khi làm CLI

- **Checkpoint cùng ngày là upsert** theo `(account_id, as_of, source)`: nhập lại
  số dư đã sửa không làm unique index nổ; op-log ghi `patch`, không có hai dòng
  mâu thuẫn cho cùng ngày.
- **Allowlist sender khớp theo domain/subdomain hoặc email đầy đủ**, không khớp
  substring: `mbbank.com.vn` chấp nhận `notice@mail.mbbank.com.vn` nhưng từ chối
  `mb@evil-mbbank.com` và `mbbank.com.vn.evil.com`. Nguồn lạ không vào DB.
- **Restore từ chối backup có `schema_version` mới hơn app** và giữ nguyên
  `device_id` của máy đích; xóa theo allowlist bảng thay vì `DELETE` toàn bộ.

## D16. Khung UI Tauri 2 + SvelteKit (chốt frontend, backend mỏng)

- **Frontend chốt SvelteKit 2 + Svelte 5** (`adapter-static`, `ssr = false`,
  fallback `index.html`) trong `apps/windows`, build ra `build/` cho Tauri nhúng.
  Không dùng Tailwind/shadcn ở bước này để giảm phụ thuộc; CSS viết tay.
- **Backend Tauri là lớp mỏng**: mọi command gọi crate lõi (`xu-storage`,
  `xu-ingest`, `xu-analytics`, `xu-backup`), không lặp lại quy tắc nghiệp vụ.
  State giữ `Mutex<Option<(Db, Ledger, PathBuf)>>` + lỗi khởi động; DB mở lúc
  app start với khóa `XU_DB_KEY` hoặc `xu.key` (cùng quy tắc CLI), không tự tạo
  khóa mới nếu đã có DB.
- **Feature `custom-protocol`**: debug build mặc định trỏ `devUrl` (localhost:1420);
  thêm feature này để nhúng asset và chạy độc lập. `npm run tauri dev|build` tự bật.
- **GNU build**: `crate-type = ["rlib"]` (bỏ `cdylib`/`staticlib` của template
  mobile) vì MinGW giới hạn 65.535 export → `export ordinal too large`. Đây là
  đường dev hợp lệ; MSVC vẫn cần cho bản phát hành/ký số.
- **Chế độ xem trước khi không có Tauri** (`__TAURI_INTERNALS__` vắng mặt) trả dữ
  liệu mẫu và chặn lệnh ghi — dùng để chỉnh giao diện bằng trình duyệt.

## D17. Giao diện theo phong cách macOS + ba chế độ sáng/tối

- **Tham chiếu macOS Sonoma/Sequoia**, làm hoàn toàn bằng CSS viết tay (không
  Tailwind, không thư viện component): sidebar trong mờ (`backdrop-filter`),
  hairline `rgba(...0.12)`, bo góc 14 px, bảng inset, chữ hệ thống ưu tiên SF /
  Segoe UI Variable, công tắc + checkbox tuỳ biến, scrollbar mảnh.
- **Ba chế độ**: Tự động (theo `prefers-color-scheme`) / Sáng / Tối, chọn bằng
  segmented control cuối sidebar, lưu ở `localStorage['xu-theme']`.
- **Không nháy màu khi khởi động**: script nhỏ trong `app.html` đọc lựa chọn và
  đặt `data-theme` trước lần paint đầu; CSS dùng `:root[data-theme='dark']`
  thay vì chỉ `@media`, nên lựa chọn tay thắng hệ điều hành.
- **Thanh tiêu đề tự vẽ** (từ 2026-12-15): tắt `decorations`, dùng
  `data-tauri-drag-region` + ba nút kiểu macOS. Lý do: Windows 10 tô chữ caption
  xám gần như không đọc được khi cửa sổ mất focus ở theme tối; title bar native
  không cho đặt màu chữ theo app. Đổi lại phải tự cấp quyền
  `allow-start-dragging/minimize/toggle-maximize/close`.
- Native file dialog vẫn do Windows/WebView2 vẽ → theo theme hệ điều hành, không
  theo theme app. Đây là giới hạn của dialog native, ghi ở README/go-no-go.
- Đã kiểm chứng bằng ảnh chụp cửa sổ thật ở cả 5 màn hình, cả Sáng và Tối; lựa
  chọn theme còn nguyên sau khi tắt/mở lại app.

## D18. Schema v2: phân loại cá nhân / doanh nghiệp

- **`scope` trên `categories` và `transactions`** (`personal` | `business` |
  `NULL`). `NULL` ở giao dịch = *chưa phân loại*, luôn hiện riêng trong báo cáo
  để không âm thầm giấu chi tiêu. `NULL` ở danh mục = dùng chung cho cả hai.
- **Trường cho kế toán** trên giao dịch doanh nghiệp: `business_party` (nhà cung
  cấp/nhân viên), `invoice_number`, `vat_minor`, `reimbursable`, `reported_at`.
  `amount_minor` là tổng đã trả; `vat_minor` là VAT **đã gồm trong** tổng, nên
  báo cáo xuất "tiền hàng = tổng − VAT". Không cộng thêm VAT.
- **Migration 2** (`docs/schema-v2.sql`) chỉ `ALTER TABLE` + index, chạy tự động;
  backup v1 restore vào schema v2 với `scope = NULL`, `reimbursable = 0` (dump
  theo tên cột), nên không mất dữ liệu cũ.
- **Danh mục doanh nghiệp** (`Thiết bị, dụng cụ`, `Ứng lương nhân viên`,
  `Công tác phí`, ...) seed một lần cho mỗi ledger ở schema v2, tách khỏi danh
  mục cá nhân. Cờ `app_meta.seed.business_categories.<ledger>` chống seed lặp.

## D19. Báo cáo cá nhân và báo cáo kế toán

- **Cá nhân**: chuỗi tháng trong năm, so cùng kỳ năm trước; dòng *chưa phân
  loại* hiện riêng. Chuyển khoản nội bộ, giao dịch chờ duyệt, đã xoá và đã gộp
  không bao giờ vào báo cáo.
- **Doanh nghiệp**: chỉ giao dịch `confirmed`, `scope='business'`, số tiền âm,
  không phải chuyển khoản. Xuất CSV UTF-8 **có BOM** (Excel mở đúng tiếng Việt),
  ngày `dd/mm/yyyy`, số nguyên VND; có dòng `TỔNG CỘNG`.
- **Đánh dấu đã gửi kế toán**: `reported_at` chỉ set cho các dòng chưa set, nhờ
  vậy bấm lại không đổi dấu thời gian cũ; báo cáo vẫn hiện cả dòng đã gửi để
  đối chiếu.
- CLI: `xu report scope --year`, `xu report business --month YYYY-MM --csv ...`
  `--mark-reported`, `xu txn add --scope/--party/--invoice/--vat/--reimbursable`,
  `xu txn scope <id>`. UI: chọn loại khi nhập, đổi ở trang Chờ duyệt, trang
  **Báo cáo** có bảng năm + bảng tháng + nút xuất CSV.

## D20. Tên hiển thị **Flowly**, mã nguồn vẫn `xu`

- Logo gốc: [`docs/brand/flowly-logo.svg`](brand/flowly-logo.svg); bản app dùng ở
  `apps/windows/static/flowly.svg`; icon Windows sinh lại bằng `tauri icon` vào
  `apps/windows/src-tauri/icons/` (đã bỏ thư mục `android/`, `ios/` vì
  Windows-first).
- Tên hiển thị: `productName`, tiêu đề cửa sổ, sidebar, `<title>` đều là Flowly.
- **Không đổi** tên crate `xu-*`, binary `xu`, identifier `app.xu.expense`,
  `xu-theme` trong `localStorage`: đổi chỉ để đẹp sẽ phá CLI, đường dẫn DB và
  migration hiện có, không đem lại lợi ích. Khi publish mới cân nhắc đổi.

## D21. Không đăng nhập ngân hàng/MoMo trong app; nhập liệu bằng sao kê + OCR + nhập tay

- Ngân hàng Việt Nam **không có API cá nhân** kiểu Open Banking; không có OAuth
  cho khách hàng cá nhân. Mọi cách "đăng nhập hộ" đều phải lưu mật khẩu, vượt
  OTP/2FA và vi phạm điều khoản ngân hàng — rủi ro khóa tài khoản, mất tiền, và
  app phải chịu trách nhiệm cho thông tin đăng nhập.
- **Không** scrape web/app ngân hàng, **không** lưu mật khẩu/OTP, **không** giả
  lập thiết bị. Giữ nguyên nguyên tắc cũ: "không thu thập mật khẩu internet
  banking, không scrape ngân hàng".
- Nguồn nhập thay thế, theo thứ tự ưu tiên:
  1. **Sao kê tải từ Internet Banking** (CSV/XLSX/PDF) — người dùng tự đăng nhập
     trên trình duyệt của họ, tải file, app chỉ đọc file. Không chia sẻ credentials.
  2. **Ảnh thông báo/lịch sử trong app ngân hàng** — OCR (D22) hoặc nhập tay.
  3. **Email giao dịch** — chỉ khi ngân hàng thực sự gửi; không còn là giả định
     bắt buộc cho MB.
  4. **Cầu nối thông báo điện thoại** (chỉ khi có thiết bị thứ hai): app Android
     đọc notification với quyền người dùng, hoặc iOS Shortcut đọc SMS, gửi vào
     endpoint nội bộ. Không lưu credentials ngân hàng.
- Hệ quả: MVP không còn hứa "tự động realtime". Độ phủ thực tế đo bằng số dòng
  sao kê khớp; nếu < 80%/tháng hoặc > 30 phút nhập tay/tháng thì cắt phạm vi.

## D22. OCR hóa đơn: `Windows.Media.Ocr` (offline), không gửi ảnh lên mạng

- Engine: [`crates/xu-ocr`](crates/xu-ocr) gọi `Windows.Media.Ocr` — có sẵn trong
  Windows 10/11, không tải model, không cần admin, không gửi ảnh đi đâu.
- Ưu tiên `vi-VN`, tự lùi về `en-US` và **cảnh báo** nếu không có engine tiếng Việt.
- Dựng lại **hàng thị giác** từ bounding box của từ (cột nhãn + cột số tiền trên
  cùng một dòng giấy) trước khi parse, vì OCR hay trả nhãn và số thành hai dòng
  rời nhau. Parser chịu được biến dạng thường gặp: `Tổng` → `T6nq`/`T6ng tibn`,
  `Số :` tách khỏi số hóa đơn.
- Đo trên 10 ảnh thật (gói `en-US`): ngày 5/10, tổng tiền 5/10, người bán 10/10,
  VAT 1/10. Không tự lưu: UI luôn hiện văn bản OCR thô và cảnh báo để người dùng
  sửa. Đã bấm thử trên cửa sổ thật: hộp thoại chọn ảnh native → ảnh GÒ COFFEE
  điền −334.000 ₫, 01/02/2022. Windows không có gói OCR tiếng Việt (xem D25);
  nếu cần dấu chính xác, cân nhắc Tesseract/PaddleOCR sau (đổi backend, giữ
  nguyên parser).
- Ảnh thật nằm ở `packs/vn/tests/real/ocr_bill/` và **đã gitignore**; nhãn đối
  chiếu ở `docs/data-samples/ocr-labels.template.csv` (cũng không chứa ảnh).

## D23. Thủ công trước: dán thông báo + OCR + sao kê; tự động chỉ khi có thiết bị 2

- Vì ngân hàng không có API/email (D21), ưu tiên hoàn thiện **luồng thủ công**
  trước khi bàn tới tự động: [`docs/manual-ingest-plan.md`](manual-ingest-plan.md).
- Đã thêm parser **dán tin nhắn/thông báo** (`xu-ingest::notification`) — không
  phụ thuộc template từng ngân hàng: nhận diện số tiền có dấu/đơn vị/nhóm nghìn,
  ngày `dd/mm/yyyy`, `TK ...1234`, nội dung sau `ND:`/`Nội dung:` hoặc `tại ...`,
  số dư sau `Số dư`; **không** lấy số dư làm số tiền, bỏ qua số 4 chữ số trơn
  (năm/thẻ/giờ). Không chắc thì cảnh báo, mặc định chi.
- UI Nhập tay: mục **Dán tin nhắn / thông báo ngân hàng** + nút **Phân tích tin
  nhắn**; nhớ tài khoản dùng lần trước. CLI: `xu parse-notification --text ...`.
- OCR: `xu ocr --languages` liệt kê engine OCR đã cài. Windows **không có gói
  OCR tiếng Việt** (xem D25), nên không cần đổi ngôn ngữ hiển thị; máy này có
  `en-US`, `zh-Hans-CN` và engine tự dùng `en-US`.
- Chưa làm (theo kế hoạch M1–M4): PDF sao kê, bảng map thẻ ↔ tài khoản,
  checklist đầu tháng, độ phủ tháng, hàng đợi chưa phân loại, OCR lịch sử MoMo.
- Đã bổ sung tiếp trong M1 (đã bấm thử UI thật): **cảnh báo trùng mềm** (cùng
  tài khoản/số tiền/ngày ±1/nội dung; lần bấm đầu chỉ cảnh báo, lần sau mới lưu),
  **gợi ý danh mục** theo lịch sử khi rời ô Nội dung (bấm để điền, không tự gán),
  **hoàn tác giao dịch vừa lưu** (xoá mềm + điền lại form). Sửa thêm lỗi
  `addTransaction` không gửi `reimbursable` khi lưu giao dịch không phải doanh
  nghiệp (Tauri báo thiếu key).
- **Dán nhiều tin** (M1): tách theo dòng trống; nếu mọi dòng trong khối tự phân
  tích được thì mỗi dòng là một tin; bảng xem trước có checkbox, dòng lỗi giữ
  kèm lý do, dòng trùng (đã có trong DB hoặc trùng tin khác cùng lần dán) bị
  đánh dấu và bỏ chọn; nhập hàng loạt tạo `pending`. CLI thêm `--batch`.
- **Sao kê Excel** (M2 bước 1): dùng `calamine` (feature `dates`), nhận diện
  file theo magic bytes (ZIP/OLE), đọc **sheet đầu tiên**, `skip_rows` như CSV;
  ô ngày Excel → `yyyy-mm-dd`; dùng lại profile TOML + fingerprint. PDF vẫn
  chưa làm (chờ mẫu thật).
- **UI map cột** (M2 bước 2): màn Nhập sao kê có mục **Tạo profile từ file (map
  cột)** — đọc 12 dòng đầu của CSV/Excel, tự chọn dòng tiêu đề (dòng đầu có ≥ 2
  ô), tự đoán cột theo tên; người dùng chọn cột Ngày, Số tiền (hoặc Ghi nợ +
  Ghi có), Nội dung, Số dư, Mã GD và dấu phân cách CSV; lưu TOML (mặc định
  `%APPDATA%\Flowly\statements\<bank>.toml`) rồi xem trước ngay. CLI đọc lại
  profile vừa lưu được.
- **Đối soát số dư trên UI** (M3): Tổng quan có panel **Đối soát số dư** (ghi
  số dư thực tế theo ngày, bảng Sao kê / Sổ app / Lệch / Khớp). `checkpoint_drift`
  giờ chỉ tính giao dịch đã duyệt có ngày ≤ ngày checkpoint (checkpoint cuối kỳ
  không bị lệch khi nhập tháng sau). Đã bấm thử UI thật + đối chiếu CLI.
- **Drift chi tiết** (M3): khối chi tiết dưới bảng đối soát cho tài khoản lệch —
  giao dịch chờ duyệt ≤ ngày checkpoint (tổng, "nếu duyệt hết sẽ khớp" / còn
  lệch bao nhiêu, link Duyệt ngay) và cảnh báo nghi thiếu dòng sao kê khi chuỗi
  số dư sau giao dịch của các dòng import bị đứt (kèm số tiền thiếu). `xu report
  drift` in cùng chi tiết. Chạy thật UI: Ví thử +50.000 ₫ khớp sau khi duyệt
  khoản chờ −50.000 ₫; Thẻ Visa +55.000 ₫ cảnh báo thiếu −55.000 ₫ giữa 02/12 và
  04/12.

## D24. Đa tiền tệ: số gốc + quy đổi VND + snapshot tỷ giá

- Quyết định: `transactions.amount_minor` + `currency` giữ **số gốc** trên hóa
  đơn/thẻ; `base_amount_minor` là giá trị VND đã ký dùng cho mọi tổng/báo cáo/số
  dư tài khoản VND. `fx_rate_num / fx_rate_den` lưu tỷ giá tại ngày giao dịch
  (1 ngoại tệ = num/den VND), không đổi khi sửa tỷ giá sau này.
- VND: `base_amount_minor = amount_minor`, tỷ giá NULL. Ngoại tệ: bắt buộc tỷ giá
  dương; không bao giờ ngầm coi 1 USD/CNY = 1 VND.
- Tài khoản ngoại tệ giữ số dư/sao kê theo nguyên tệ; chỉ tài khoản VND mới nhập
  được giao dịch ngoại tệ khác (thẻ Visa VND thanh toán USD/CNY). Báo cáo và CSV
  kế toán tổng hợp VND; CSV thêm cột loại tiền gốc, tiền gốc, tỷ giá.
- UI hiển thị đồng thời `ngoại tệ: ... · quy đổi: ...`; form nhập có chọn tiền tệ,
  ô tỷ giá, xem trước quy đổi và gợi ý tỷ giá gần nhất trong ngày từ `fx_rates`
  (nguồn `manual`). Không lấy tỷ giá từ internet.
- Giới hạn: parser tin nhắn/thông báo từ chối dấu hiệu ngoại tệ; nhập sao kê tự
  động cho tài khoản ngoại tệ chưa có tỷ giá từng dòng. OCR nhận diện VND/USD/CNY.
- Còn mở: có cần nhập tỷ giá theo ngày một lần cho cả loạt giao dịch/import không,
  và có thêm nguồn tỷ giá tham khảo (vẫn lưu snapshot) hay chỉ nhập tay.

## D25. Windows OCR không có gói tiếng Việt

- Kiểm tra ngày 19/12/2026 trên Windows 11 Home Single Language build 26300:
  `C:\Windows\OCR` chỉ có `en-us`, `zh-cn`; `xu ocr --languages` trả `en-US`,
  `zh-Hans-CN`; Settings → Tiếng Việt → Language options **không có mục OCR**
  (chỉ Basic typing, Handwriting, Text-to-speech, Speech recognition).
- Bảng FOD chính thức của Microsoft có `Microsoft-Windows-LanguageFeatures-OCR-*`
  cho nhiều ngôn ngữ nhưng **không có `OCR-vi-vn`**; vì vậy
  `Language.OCR~~~vi-VN~0.0.1.0` không cài được trên bản Windows này. Đây không
  phải lỗi thiếu workload hay lỗi cài đặt.
- Quyết định: giữ `Windows.Media.Ocr` + fallback `en-US` cho số/ngày; luôn hiện
  văn bản thô và cảnh báo dấu tiếng Việt có thể sai. Không hướng dẫn người dùng
  cài gói `vi-VN` nữa. OCR dấu chính xác do gói Tesseract tuỳ chọn đảm nhiệm —
  xem D26.

## D26. OCR tiếng Việt tuỳ chọn: gói Tesseract cài/gỡ riêng

- Yêu cầu người dùng: thêm backend offline Tesseract/PaddleOCR (`vie`) cho dấu
  chính xác, nhưng phải là gói **tuỳ chọn cài riêng, gỡ riêng**, không nằm
  trong bộ cài chính thức.
- Quyết định: thêm backend gọi `tesseract.exe` (tiến trình ngoài, không link
  thư viện, không kèm binary/model trong bộ cài) trong `crates/xu-ocr/src/
  tesseract.rs`. Tự nhận Tesseract theo thứ tự: `XU_TESSERACT_DIR`, gói Flowly
  quản lý `%APPDATA%\xu\ocr\tesseract`, `Program Files(\x86)\Tesseract-OCR`,
  `%LOCALAPPDATA%\Programs\Tesseract-OCR`, `PATH`. Chỉ dùng engine Tesseract
  khi `--list-langs` có `vie`; thiếu `vie`/chạy lỗi thì quay về
  `Windows.Media.Ocr` kèm cảnh báo.
- Màn **Cài đặt** mới (nav thứ 6): xem engine đang dùng; cài gói từ file `.zip`
  (phải có `tesseract.exe` + `tessdata/vie.traineddata`) vào thư mục dữ liệu;
  gỡ gói Flowly khỏi thư mục dữ liệu. Giải nén an toàn: từ chối đường dẫn tuyệt
  đối/`..`, chỉ lấy file dưới thư mục chứa `tesseract.exe`, giới hạn 512 MB /
  5 000 file, giải nén vào thư mục staging, chạy thử `--list-langs` rồi mới thay
  gói cũ (zip lỗi không làm mất gói đang chạy). Tesseract cài hệ thống thì gỡ
  bằng uninstaller của Tesseract.
- CLI: `xu ocr --languages` (in cả Tesseract), `xu ocr --install-pack <zip>`,
  `xu ocr --remove-pack`. Không tự tải gói từ mạng; Tesseract và
  `*.traineddata` (Apache-2.0) do người dùng tự tải — hướng dẫn và script tạo
  gói ở [`docs/ocr-pack.md`](ocr-pack.md), `scripts/make-ocr-pack.ps1`.
- Parser sửa kèm cho output Tesseract `vie`: nhận `Téng` (Tổng) và nhãn
  `Tiền khách trả`; `$` chỉ tính USD khi có số từ 2 chữ số (`$10`, `$10.00`) để
  `Số` bị OCR thành `$0`/`$6` không biến bill VND thành USD.
- Kiểm chứng ngày 19/12/2026 (gỡ sạch Tesseract khỏi máy sau khi thử): Tesseract
  5.4.0 UB Mannheim + `vie.traineddata` (`tessdata_fast`, 531 KB), 10 ảnh thật —
  Windows `en-US` ngày 5/10, tổng 5/10, người bán 10/10, VAT 1/10; Tesseract
  `vie` ngày 5/10, tổng 8/10 (2 ảnh còn sai chữ số), người bán giữ dấu tốt hơn.
  Tạo gói bằng `scripts/make-ocr-pack.ps1` (59,8 MB), `xu ocr --install-pack`
  cài vào `%APPDATA%\xu\ocr\tesseract` → `xu ocr` dùng `vi-VN (Tesseract)` →
  `--remove-pack` xoá sạch, về lại Windows OCR. Zip lỗi bị từ chối, không để
  sót thư mục staging.
- Chưa làm: PaddleOCR; chưa duyệt nhãn 10 ảnh để chốt % chính xác; bản build
  chính thức không kèm gói (đúng yêu cầu). (Cài bằng 1 nút tự tải: xem D29;
  thư viện zip/hướng dẫn tải thủ công đã bỏ khỏi UI.)

## D27. Hóa đơn điện tử + chi tiết giao dịch (schema v4)

- Schema v4 (`SCHEMA_VERSION = 4`): thêm cột JSON `transactions.details_json`
  lưu `TransactionDetails { kind, items, fields, raw_text, source }`. Hóa đơn
  lưu đủ từng dòng hàng (tên, SL, đơn giá, thành tiền, VAT/dòng, giảm giá) và
  các mục chi tiết, không chỉ tổng tiền; áp dụng tương tự cho tin nhắn ngân
  hàng và nhập sao kê. DB cũ tự migrate khi mở (có backup trước khi nâng).
- OCR ảnh nhỏ (hóa đơn điện tử VNA/HT/MISA ~436–521 px rộng, chữ bảng 5–7 px):
  `win::recognize_passes` chạy 5 lượt tiền xử lý (2 cỡ màu, xám tăng tương
  phản có/không xóa đường kẻ bảng, kênh tối nhất `prepare_min`) rồi
  `fuse_receipt_texts` gộp **từng trường** theo chất lượng + đối chiếu số học
  (items, cộng tiền hàng, VAT, tổng tiền). Tổng tiền in quá nhỏ không đọc được
  thì chỉ suy ra từ dòng hàng/cộng tiền hàng + VAT khi là hóa đơn điện tử
  (có `X %` miễn thuế hoặc khớp số học) và luôn kèm cảnh báo để người dùng kiểm
  tra. Không đoán bừa tổng tiền cho hóa đơn bán lẻ thường.
- Nhập tay: thay nút "Đọc hóa đơn từ ảnh" bằng khung kéo-thả ảnh
  (`getCurrentWebview().onDragDropEvent`, tọa độ vật lý chia `devicePixelRatio`
  để so khung); bấm vào khung vẫn mở hộp thoại chọn ảnh. Chỉ nhận
  JPG/PNG/WebP, bỏ qua khi đang đọc ảnh.
- Giới hạn đã biết (máy chưa cài Tesseract tiếng Việt): ảnh mẫu VNA đọc đúng
  số hóa đơn, tổng tiền, VAT, dòng hàng; MISA đúng người bán, ngày, số hóa
  đơn, dòng hàng, VAT miễn thuế, tổng tiền đối chiếu; HT đúng tổng tiền + VAT,
  dòng hàng tạo từ cộng tiền hàng (không đọc được tên hàng/số hóa đơn/ngày do
  chữ quá nhỏ), có cảnh báo. Muốn dấu tiếng Việt chính xác hơn: gửi ảnh/PDF gốc
  chất lượng cao hơn hoặc cài gói Tesseract tiếng Việt tuỳ chọn.

## D28. Giao dịch đã duyệt chưa phân loại, ảnh hóa đơn nén, thư viện gói OCR, OCR không dấu

- **Đã duyệt nhưng chưa phân loại (#1)**: bucket "Chưa phân loại" của báo
  cáo/Tổng quan vẫn là `scope IS NULL` (expense, confirmed) để không đổi số
  liệu cũ. Thêm `Db::list_confirmed_unclassified`: giao dịch `confirmed`,
  expense, chưa xoá, có `scope IS NULL` **hoặc** `category_id IS NULL`, xếp
  scope-null trước; command `list_unclassified`, panel `#unclassified` trong
  Chờ duyệt (chọn được cả loại lẫn danh mục sau khi duyệt, gỡ gán được); link
  `/pending#unclassified` từ Tổng quan/Báo cáo; test storage 16.
- **OCR không có gói tiếng Việt (#4)**: Windows OCR `en-US` không đọc được dấu;
  khi engine không phải `vi*`, `fuse_windows_passes` bỏ dấu toàn bộ pass OCR
  (`deaccent_vietnamese`: NFD + bỏ combining mark + `đ/Đ/ð/Ð`→`d/D`, bỏ U+FFFD)
  để ra chữ ASCII sạch (`"Kem đánh răng"` → `"kem danh rang"`, `"hành lá ngò
  gai"` → `"hanh la ngo gai"`) thay vì ký tự rác làm lỗi form; vẫn cảnh báo
  "đã bỏ dấu tiếng Việt". `plausible_number_token`/`parse_item_line` chấp nhận
  hậu tố đơn vị/tiền tệ (`D` cho `đ`, `KG`, `G`, `ML`, `L`, `CHAI`, `GOI`,
  `HOP`, `X`…) và không coi token số có đơn vị khối lượng/SL (trước/sau, dính
  liền/cách) là tiền dù rơi vào range VND — sửa `1,500 kg` bị đọc thành
  1.500đ. Có test riêng.
- **Ảnh hóa đơn nén (#2)**: schema v5 (`docs/schema-v5.sql`,
  `SCHEMA_VERSION = 5`): bảng `receipt_images` (BLOB WebP, mime, width, height,
  byte_size, transaction_id, ledger_id, created_at/updated_at/device_id/
  deleted_at, FK + index transaction_id). `xu-ocr::receipt_image::
  compress_receipt_image` dùng `image-webp` lossy: cạnh dài tối đa 1600 px,
  quality 78; fallback q62/1280/1024/800; cap 300 KB; nền trắng cho alpha;
  vượt cap thì không lưu ảnh, giao dịch vẫn lưu và UI báo rõ. Đo 10 ảnh thật
  (gốc 23–295 KB, 293–717 px): WebP còn 10–51 KB/ảnh. Đã thêm `receipt_images`
  vào allowlist backup (`TABLES`, sau `transactions`) để `$blob` hex tự động
  dump/restore; test backup 5 (có round-trip BLOB). UI: sau khi tạo giao dịch
  từ ảnh, `saveReceiptImage` lưu ảnh; lỗi lưu ảnh không làm mất giao dịch
  (notice ghi lý do); `TxnDto`/`BusinessRowDto` có `hasReceiptImage`;
  `TxnDetails` lazy-load `readReceiptImage` trả data URL base64 (tự viết
  encoder, không thêm crate) và hiện nút "Xem ảnh hóa đơn gốc" ở Tổng
  quan/Chờ duyệt/Báo cáo. Ảnh gốc trên đĩa không bị sửa/xoá.
- **Thư viện gói OCR (#3, đã được D29 thay thế giao diện)**: `xu-ocr::tesseract`
  quét thư viện cục bộ
  `%APPDATA%\xu\ocr\library` (tối đa 100 zip) + danh mục gợi ý
  `tesseract-vie-fast` / `tesseract-vie-best` (nguồn `tesseract-ocr`,
  Apache-2.0, kích thước, tên file `flowly-ocr-vi-fast.zip` /
  `flowly-ocr-vi-best.zip` / `flowly-ocr-vi.zip`; chỉ metadata, **không tự
  tải mạng**). `inspect_zip` đọc central directory, kiểm `tesseract.exe` +
  `tessdata/vie.traineddata` + ngôn ngữ; cài thành công ghi
  `flowly-pack.json` trong `%APPDATA%\xu\ocr\tesseract`; `OcrStatus` thêm
  `libraryDir`, `library`, `catalog`, `installedPack`; màn Cài đặt hiện danh
  mục/nguồn/giấy phép/trạng thái, file thư viện, nút cài từ thư viện hoặc chọn
  `.zip` bất kỳ, gỡ gói; CLI `xu ocr --languages` in thêm thư viện/danh mục.
  Gói Tesseract/`traineddata` **không** nằm trong repo/bộ cài; script
  `scripts/make-ocr-pack.ps1` và `docs/ocr-pack.md` cập nhật cách đặt tên
  khớp thư viện. Có test quét thư viện, zip lỗi, manifest, cài lỗi giữ gói cũ,
  gỡ gói.
- Kiểm chứng test: `xu-ocr` 37 unit + 1 `tests/ocr_local.rs`; `xu-storage`
  16; `xu-backup` 5; `xu-domain` 26; `xu-analytics` 10; `xu-ingest` 32;
  `svelte-check` 0 lỗi/0 cảnh báo. (Build/smoke exe ghi ở báo cáo bàn giao.)

## D29. OCR tiếng Việt: bỏ thư viện/hướng dẫn zip, chỉ còn 1 nút tự tải và cài

- Yêu cầu người dùng thay đổi D28 #3: bỏ phần hướng dẫn “thư viện gói OCR”
  (tải về, tạo zip, chép `.zip` vào thư mục); màn Cài đặt chỉ hiện **1 nút
  cài**, người dùng bấm là app **tự cài luôn**. Quyết định cũ “không tự tải”
  được thay thế có kiểm soát: chỉ tải khi người dùng bấm nút (hoặc chạy
  `xu ocr --install`), luôn HTTPS, kiểm kích thước + SHA-256 cố định, báo tiến
  độ/lỗi rõ ràng.
- **Cách làm**: `xu-ocr::tesseract::auto_install_with(progress)` tải (bằng
  `curl.exe` có sẵn Windows, ẩn cửa sổ, có timeout) các file pinned:
  Tesseract 5.5.6 official installer
  `tesseract-ocr-w64-setup-5.5.6.20261219.exe` (20 531 742 B, SHA-256
  `094084a2…1d7e8`), 7-Zip 26.06 `7zr.exe` (600 064 B) + `7z2606-x64.exe`
  (1 659 704 B), `vie.traineddata` (531 275 B) + `eng.traineddata` (4 113 088 B)
  từ `tessdata_fast` commit `87416418657359cb625c412a48b6e1d6d41c29bd`. Mỗi
  file sai kích thước/SHA-256 bị xoá và báo lỗi; gói cũ giữ nguyên.
- **Không chạy bộ cài NSIS**: thử nghiệm cho thấy installer xin quyền admin
  (`requestedExecutionLevel highestAvailable`, lỗi 740 khi không nâng quyền)
  và silent install/uninstall còn đụng registry/shortcut. Thay vào đó dùng
  `7zr.exe`/`7z.exe` chính thức (đã kiểm hash) giải nén installer vào thư mục
  tạm, chỉ chép runtime portable (`tesseract.exe`, DLL, configs, tài liệu) sang
  `tesseract.new-<pid>` + `vie`/`eng`, chạy thử `--list-langs` phải có `vie`,
  ghi `flowly-pack.json`, rồi đổi tên thay thế `%APPDATA%\xu\ocr\tesseract`.
  Không cần quyền admin, không registry, không Start Menu, không sót thư mục
  tạm. Gỡ bằng nút *Gỡ OCR tiếng Việt* (`remove_pack`) hoặc CLI `--remove-pack`.
- **UI**: `settings/+page.svelte` chỉ còn trạng thái engine gọn và 1 nút *Cài
  OCR tiếng Việt* (khi đã cài: *Gỡ OCR tiếng Việt*); bỏ hẳn thư viện/danh
  mục/hướng dẫn zip/chọn file. Tauri command async `install_ocr_pack_auto`
  (`spawn_blocking`) phát event `ocr-install-progress`; `backend.ts` có
  `installOcrAuto(onProgress)`. `OcrStatus` thêm `installInfo`; bỏ
  `libraryDir/library/catalog` khỏi DTO. CLI `xu ocr --install`; đường nâng
  cao `--install-pack <zip>` vẫn giữ trong core/CLI nhưng không hiện UI.
- **Kiểm chứng trên máy này (23–24/12/2026)**: `xu ocr --install` từ
  `%APPDATA%\xu\ocr` sạch → 13,2 giây, cài đủ ~77,8 MB, `xu ocr --languages`
  báo `Tesseract v5.5.6.20261219` + `eng, vie`, `vi-VN (Tesseract)`; không có
  registry `HKCU\Software\Tesseract-OCR` / Uninstall / Start Menu; đọc thử ảnh
  hóa đơn thật bằng Tesseract `vie` chạy được (2 s). Test `xu-ocr` 37 pass
  (metadata/hash, zip lỗi giữ gói cũ, manifest, gỡ gói); `svelte-check` 0 lỗi.
  (Smoke UI/installer build ghi ở báo cáo bàn giao.)
- Chưa làm: ký số kiểm tra nhà phát hành (dựa pinned SHA-256); cache tải lại
  để cài offline; mirror nội bộ.

## D30. OCR hóa đơn: lọc số điện thoại/liên hệ và đối chiếu tổng tiền

- **Yêu cầu người dùng**: OCR trên ảnh thật đang đọc số điện thoại
  `ĐT: 0909.7979.01 - 0933.216.246` thành dòng hàng `OT` với giá
  `909.797.901 đ` / `933.216.246 đ`; cần bộ lọc thông minh cho parser, đọc
  đúng tổng/dòng hàng cho `.cafe PHƯƠNG` và `MOTA CAFE`. Ứng dụng vẫn hoàn
  toàn offline (không gọi mạng lúc đọc ảnh).
- **Tham khảo ngoài**: xem cách tiếp cận heuristic dòng + khóa nhãn của các
  parser receipt phổ biến trên GitHub (ví dụ `ReceiptManager/receipt-parser-legacy`
  — Python fuzzy/regex trên từng dòng OCR) chỉ để thiết kế thuật toán offline;
  không thêm dependency, không gọi API/mạng từ ứng dụng.
- **Lọc liên hệ/số điện thoại**: `looks_like_contact_line` +
  `is_bare_phone_line` + `looks_like_phone_number` nhận nhãn `ĐT`/`DT` (kể cả
  OCR `OT`), `SĐT`, `Điện thoại`, `Tel`, `Phone`, `Hotline`, `Fax`, `Wifi`,
  `Pass Wifi`, `Mật khẩu`, `Địa chỉ`, `DC`, `Email`, `Website`, `Fanpage`, và
  chuỗi số bắt đầu `0`/`+84`/`1900`/`1800` hoặc nhiều đoạn `-`/`/`/`,` đều là
  số điện thoại. Nhãn ngắn `OT`/`DT` chỉ bị loại khi có dấu `:`/`-`/`/` hoặc
  chuỗi số điện thoại để không nhầm từ sản phẩm sau khi bỏ dấu. Các hàm tách
  tổng, VAT, số hóa đơn, ngày, người bán, giảm giá, làm tròn và dòng hàng đều
  bỏ qua dòng liên hệ.
- **Bộ lọc số tiền**: `is_plausible_money_token` loại token bắt đầu bằng `0`
  (`0909.7979.01`, `0933.216.246`), nhóm sai định dạng (`60,0001` được sửa
  thành `60,000` khi số lạ dính sau nhóm 3 số), số không phân cách dài >8 chữ số
  (`111800005`) và số điện thoại; nhóm đầu 1–4 chữ số (`1286,000` từ `Khách
  đưa`) vẫn hợp lệ. `numbers_in`/`parse_item_line` dùng bộ lọc này nên số điện
  thoại không thể thành tiền/hàng.
- **Tổng tiền**: thêm đối chiếu ngoài hóa đơn điện tử
  (`infer_total_from_evidence`): khi dòng `Tổng:` bị mất số, chỉ suy ra tổng
  nếu tổng các dòng hàng (hoặc tổng − giảm giá) khớp dòng `Khách đưa`/
  `Khách thanh toán`/`Tiền mặt`, hoặc `Khách đưa − Thối lại`; luôn kèm cảnh báo
  “Tổng tiền chưa đọc trực tiếp — đã đối chiếu số học…”. Nhận `Tdng:` (OCR của
  `Tổng`) và suy luận tương tự ở cả `parse_receipt_text_in` và
  `fuse_receipt_texts`.
- **Dòng hàng**: `find_items` nhận số lượng in riêng dòng dưới dòng giá
  (`2`, `1`) khi `đơn giá × SL = thành tiền`; nhận giá trị thành tiền in tách
  dòng dưới dòng đơn giá (`Green Tea 1 35.000` + `3S.ooo` → 35.000); nhận
  header `Mặt hàng`/`Giá`/`SL` rời và bỏ dòng header cột (`SL`, `DVT`, `Giá`);
  gộp tên pending sạch dấu (`{`, `}`, `_`, `:`, `|`). Nhận diện `Tian 95.000`
  và `TÆn hang: 95.000` là **tiền hàng** (không thành item), nhận `Giảm 10%:
  10.000` là chiết khấu (không thành item), regex giảm giá bỏ qua tỷ lệ `%`.
  `normalize_ocr_zeros` sửa `3S.ooo` → `35.000` và `60,0001` → `60,000`.
  Khi điểm chất lượng dòng hàng bằng nhau, `fuse_receipt_texts` chọn pass xử
  lý sau (xử lý ảnh kỹ hơn) để lấy tên sạch (`cafe PHƯƠNG HOÀNG LỬA`).
- **Kết quả ảnh thật (máy này, en-US)**: `.cafe PHƯƠNG` → người bán
  `cafe PHUONG`, ngày `2022-04-11`, số HĐ `042200273`, tổng `1.286.000`
  (đối chiếu 230.000 + 60.000 + 996.000 = Khách đưa), 3 dòng hàng đúng
  SL/đơn giá/thành tiền, không còn số điện thoại/Pass Wifi trong hàng/tiền.
  `MOTA CAFE` → người bán `MOTA CAFE`, ngày `2018-11-17`, số HĐ `111800005`,
  tổng `85.000` trực tiếp từ `Tdng: 85.000`, giảm giá `10.000`, 3 dòng hàng
  35.000 + 30.000 + 30.000 = 95.000, điện thoại `0911586768` bị bỏ, `Tian
  95.000` không thành item.
- **Kiểm chứng**: thêm 4 unit test hồi quy (lọc liên hệ/số tiền; `.cafe
  PHƯƠNG` một pass; fuse 2 pass; `MOTA CAFE`); `xu-ocr` 42 unit pass (1 test
  debug ignored) + integration 10 ảnh thật; build lại `xu-cli`, `xu-windows`,
  installer NSIS. Cập nhật nhãn in `docs/data-samples/ocr-labels.template.csv`.

## D31. OCR hóa đơn: gói Tesseract tiếng Việt không làm giảm chất lượng ảnh khó

- **Yêu cầu người dùng**: sau khi cài gói OCR tiếng Việt (Tesseract), hóa đơn
  thật bị đọc kém/không đọc được trong khi lúc chưa cài thì Windows OCR vẫn
  đọc được (bỏ dấu). Phải giữ ưu tiên đọc đúng có dấu khi gói đã cài nhưng
  **không được hồi quy chất lượng** so với Windows OCR trên bất kỳ ảnh thật nào.
- **Nguyên nhân**: trước đây `read_receipt` chỉ dùng Tesseract khi gói có
  `vie`, với 1 pass PSM 6 duy nhất nên ảnh chụp nghiêng/mờ/nền rối mất dòng
  tổng, mất item hoặc đọc số sai; Windows OCR lại gộp nhiều pass tiền xử lý.
- **Thay đổi**:
  - Tách `crates/xu-ocr/src/preprocess.rs` dùng chung cho cả hai engine
    (`prepare_image`, `prepare_enhanced`, `prepare_min`, khử đường kẻ bảng,
    tăng tương phản/làm nét).
  - `tesseract::recognize_passes`: Tesseract chạy **6 pass** tiền xử lý
    (`p1200-psm4`, `p1200-psm6`, `p2000-psm4`, `enhanced-psm4`,
    `enhanced-clean-psm4`, `min-psm4`), gộp bằng `fuse_receipt_texts`.
    Giữ `tessdata_fast` (không tăng gói tải +27,8 MB của `tessdata_best`;
    `best` không giải quyết các bill khó).
  - `read_receipt` khi gói đang bật chạy **cả Tesseract và Windows OCR**,
    `prefer_receipt`/`receipt_quality` chọn kết quả tốt hơn: Tesseract thắng
    khi hoà/hơn điểm để giữ dấu tiếng Việt; Windows thắng kèm cảnh báo
    "Gói OCR tiếng Việt (Tesseract) đọc ảnh này chưa tốt bằng Windows OCR…"
    khi Tesseract kém hơn (ví dụ `MOTA CAFE` 4 item rác tổng 125.000 so với
    in 95.000, `.cafe PHƯƠNG` mất tổng, `272797314…` chỉ 2 item).
    Khi chưa cài gói, hành vi Windows OCR giữ nguyên.
  - `receipt_quality` cộng/trừ mạnh theo `items_total_is_consistent`:
    tổng các dòng hàng phải khớp tổng tiền (hoặc tổng + giảm giá, tổng + VAT,
    tổng + giảm − VAT, tổng − làm tròn, sai số ±2).
  - `detect_fused_currency`: chọn tiền tệ theo **đa số pass** thay vì gộp
    toàn bộ văn bản — một pass Tesseract đọc `870,000` thành `$70,000` trên
    `images (4).jpg` không còn biến cả hóa đơn VND thành USD (647.900.000).
  - `find_items`/`is_item_end`: thêm `TIEN CA THE` vào danh sách kết thúc
    bảng hàng (`Tiền cà thẻ` là dòng thanh toán, không phải hàng).
  - `fuse_receipt_texts`: chọn pass có dòng hàng khớp tổng/subtotal; nếu một
    dòng tổng ở cuối bị OCR thành hàng (Bách Hóa Xanh đọc `Tổng tiền hàng`
    thành `Eng ttn; — 181854`) thì cắt dòng cuối **chỉ khi** phần còn lại
    khớp tổng và dòng bị cắt chiếm hơn nửa tổng (không cắt nhầm hàng thật
    như một ly 30.000 trên `MOTA CAFE`).
  - `find_seller`: bỏ dòng `Khách hàng:`, `Thu ngân`, `Nhân viên`, `In lúc`,
    `Giờ vào/ra`, tiêu đề `Bán hàng`, dòng bảng có `|`, và dừng quét tên
    người bán khi gặp header bảng hàng; fallback cuối không nhận dòng
    <5 chữ cái hoặc chỉ có từ 1 ký tự (tránh `eee`, `r h Nẵng`).
  - Xoá toàn bộ instrumentation/debug tạm (`XU_OCR_DEBUG`, `XU_OCR_PASS`,
    2 test ignored, import thừa).
- **Kết quả 10 ảnh thật (đã cài gói)** — `xu ocr <ảnh> --json`:
  - `272797314…n.jpg`: chọn Windows OCR (cảnh báo) — `en-US`, 5 item, tổng
    167.000, VAT 167.000, người bán/ngày/SĐ đúng như khi chưa cài gói.
  - `5C42b1371ee6d0b889f7.jpg` (`.cafe PHƯƠNG`): chọn Windows OCR (cảnh báo)
    — 3 item, tổng 1.286.000 suy luận có cảnh báo, ngày/SĐ đúng; Tesseract
    thiếu tổng và item.
  - `664282a…png`: chọn Tesseract — người bán `KOREA MINI MART ĐỨC ANH`,
    ngày 2019-03-08, SĐ 19000003, tổng 40.000, giảm 10.000 (Windows thiếu
    ngày/SĐ/giảm).
  - `_119484119_bhx.jpg.webp`: chọn Tesseract — người bán/ngày/SĐ đúng, tổng
    187.954, **8/8 dòng hàng sạch** khớp tổng (Windows 0 item, thiếu ngày/SĐ).
  - `a3e5381a…png`: chọn Tesseract — người bán `NANA SHOP HÀNG XÁCH TAY`,
    ngày 2018-09-05, SĐ 18000007, tổng 700.000, 1 item (Windows thiếu SĐ,
    tên item kém).
  - `images (1).jpg` (`MOTA CAFE`): chọn Windows OCR (cảnh báo) — 3 item sạch
    (35k+30k+30k), tổng 85.000, giảm 10.000, ngày/SĐ/người bán đúng.
  - `images (2).jpg`: chọn Tesseract — tổng 1.710.000, SĐ, 6 item (Windows
    không có tổng/item); không đọc được ngày, tên người bán để trống + cảnh
    báo thay vì đoán dòng khách hàng/tên hàng.
  - `images (3).jpg`: chọn Tesseract — ngày 2019-08-14, 6 item (Windows
    không có item); thiếu tổng + cảnh báo, tên người bán để trống.
  - `images (4).jpg`: chọn Tesseract — ngày 2022-11-07, SĐ 22000007, tổng
    **6.479.000 VND**, 3 item (Windows sai SĐ 0767808777, 2 item rác, thiếu
    ngày; trước khi sửa tiền tệ đa số bị đọc thành 647.900.000).
  - `images.jpg`: chọn Tesseract — SĐ, tổng 307.802, giảm 5.359, VAT 150, 8
    item (Windows không có tổng/SĐ); thiếu ngày + cảnh báo.
  - Thời gian: ~4,6–7,6 giây/ảnh khi có gói (chạy cả 11 lượt); Windows-only
    ~1–2 giây/ảnh.
- **Kiểm chứng**: `xu-ocr` 49 unit test pass + integration 10 ảnh thật pass
  (có gói và không có gói); thêm test hồi quy cho `prefer_receipt`/
  `receipt_quality` (MOTA), hòa điểm giữ Tesseract, đa số tiền tệ, cắt dòng
  tổng cuối, không cắt hàng thật, bỏ dòng khách hàng/header bảng, `Tiền cà
  thẻ`. Build lại `xu-cli`, app Tauri/NSIS; cập nhật `docs/ocr-pack.md` và
  `README.md`. Artifact: `xu.exe` 19 247 609 B SHA-256
  `DC1F5A0B66AE6A559172E8AA533DA597D67E6D7ECA4568A0C483A5F14CE4B171`;
  `Flowly_0.1.0_x64-setup.exe` 5 834 321 B SHA-256
  `7BC36286D2491AF495BED45C9F258B7DC376BA1C9C97C44B0A184C7D07115B6A`.

## D32. Sửa loading OCR ở theme tối + chống tên rác Tesseract thắng Windows OCR

- **Yêu cầu**: màn tải gói OCR khi ở theme tối bị một khung nền sáng; ảnh
  `images (1).jpg` (`MOTA CAFE`) lúc đã cài gói Tesseract lại bị đọc tên/dòng
  hàng rác (`MOTA CAFE` tách thành các item vô nghĩa) trong khi lúc chưa cài
  Windows OCR đọc sạch. Gói OCR đã cài phải đọc tiếng Việt có dấu và **không
  kém hơn lúc chưa cài**.
- **Theme tối**: `.progress-wrap` trong `apps/windows/src/routes/settings/+page.svelte`
  đổi nền từ `var(--surface-2, #f6f7f6)` sang `var(--panel-2)` và thêm
  `color: var(--ink)` để khung tiến độ tải gói theo đúng theme sáng/tối.
- **Chống hồi quy OCR**: thêm `name_gibberish_penalty(name)` trong
  `crates/xu-ocr/src/lib.rs`, trừ vào `items_quality` (tối đa 80) và
  `seller_quality` (tối đa 80); phạt ký tự lạ (`| ; " ~ ^ \` \ ¦`, `+`),
  token không có nguyên âm (≥2 ký tự), token quá dài (≥12), cụm phụ âm dài
  (≥4/≥5), ký tự lặp 3 lần, quá nhiều token (>10/>14) hoặc chữ cái (>48/>70),
  ≥2 token chứa số trong tên, tỷ lệ nguyên âm thấp. Tên tiếng Việt/Anh bình
  thường (`Trà sữa trân châu`, `Cà phê sữa đá`, `Highlands`, `Starbucks`)
  không bị trừ. Nhờ vậy khi hoà điểm (hoặc Tesseract chỉ "nhiều chữ" hơn nhờ
  chuỗi rác) thì Windows OCR sạch vẫn thắng; khi Tesseract sạch và hoà/điểm
  cao hơn vẫn thắng để giữ dấu tiếng Việt.
- **Kiểm chứng**: thêm
  `gibberish_names_are_penalized_but_clean_vietnamese_names_are_not` và
  `prefers_clean_windows_parse_over_tesseract_with_gibberish_items` (mô phỏng
  đúng ca `MOTA CAFE` với 3 item rác của Tesseract); `xu-ocr` **51** unit test
  pass. Integration 10 ảnh thật pass cả hai trạng thái (release có gói:
  1 passed, 188,55 s; debug không gói: 1 passed, 877,92 s). Smoke CLI
  `xu.exe ocr <ảnh> --json` trên 10 ảnh:
  - Có gói: `images (1).jpg` chọn Windows OCR kèm cảnh báo, `MOTA CAFE` /
    ngày 2018-11-17 / SĐ 111800005 / tổng 85.000 / giảm 10.000 / 3 item sạch
    `Got-a-kiwi Green Tea (Tra Kiwi)`, `Fra vi`, `hot de fra vi`; tổng hợp
    10 ảnh giữ nguyên mức D31: ngày 8/10, tổng 9/10, người bán 8/10, VAT
    2/10, item 9/10.
  - Không gói: ngày 5/10, tổng 7/10, người bán 10/10, VAT 2/10, item 6/10
    (Windows OCR như trước; `images (1).jpg` vẫn đủ ngày/tổng/SĐ/3 item).
  - Không có ảnh nào lỗi/không đọc được; gói được trả lại nguyên trạng sau
    khi test không gói.

## D33. Nguồn tiền theo tuần/tháng + báo cáo/nhắc cuối tuần thứ 7

- **Yêu cầu**: theo dõi **nguồn tiền** theo tuần và tháng, có thông báo/báo
  cáo vào **cuối tuần (thứ 7)**; không dịch vụ ngoài, không gửi dữ liệu đi.
- **Định nghĩa**:
  - *Nguồn tiền* gồm **tài khoản** (ví/ngân hàng/thẻ/tiết kiệm đang dùng) và
    **danh mục thu nhập**. Báo cáo mỗi kỳ gồm: tiền vào, tiền ra, ròng, số
    giao dịch (không tính chuyển khoản nội bộ); từng tài khoản: số dư đầu kỳ,
    tiền vào, tiền ra, ròng, số dư cuối kỳ (đã gồm chuyển khoản nội bộ để số
    dư khớp thực tế), kèm quy đổi VND nếu là ngoại tệ; thu nhập theo danh
    mục; lịch sử các kỳ trước.
  - Kỳ **tuần**: thứ 2 → chủ nhật (`Tuần DD/MM – DD/MM/YYYY`, khoá
    `week-YYYY-MM-DD` của thứ 2). Kỳ **tháng**: tháng dương lịch (khoá
    `month-YYYY-MM`). Lịch sử tối đa 60 kỳ; UI mặc định 8 tuần / 12 tháng.
  - Chỉ tính giao dịch `confirmed`, chưa xoá mềm, chưa gộp, neo theo
    `occurred_date`; bỏ qua `transfer_group_id` khi tính thu/chi/ròng, thu
    nhập theo nguồn nhưng vẫn tính vào biến động số dư tài khoản. Số dư đầu
    kỳ = `opening_balance_minor` + mọi giao dịch confirmed trước kỳ (cùng quy
    tắc `account_balances`: tài khoản VND dùng `base_amount_minor`, tài khoản
    ngoại tệ dùng `amount_minor`).
- **Engine**: `crates/xu-analytics/src/lib.rs` thêm `FlowPeriodKind`,
  `SourceAccountFlow`, `IncomeSource`, `SourceFlowPoint`, `SourceFlowReport`,
  `source_flow_report(conn, ledger_id, kind, anchor, history_periods)`; dùng
  `time` (đã có trong workspace) để tính tuần/tháng, không thêm crate ngoài.
- **Tauri**: thêm lệnh `source_flow(period, anchor?, history?)`,
  `weekly_report_reminder(today?)`, `ack_weekly_report(today?)`. Nhắc tuần
  tính theo **thứ 7 gần nhất** (nếu mở app sau thứ 7 vẫn nhắc kỳ tuần vừa
  đóng), lưu trạng thái đã xem trong `app_meta` khoá `weekly_report_ack` (giá
  trị là khoá tuần, ví dụ `week-2026-12-21`) — chỉ trong DB mã hoá, không gửi
  đi đâu. `xu_storage::meta_get/meta_set` được mở `pub` để dùng.
- **UI**:
  - `report/+page.svelte` thêm mục **Nguồn tiền theo tuần / tháng**
    (`#nguon-tien`): chọn Tuần/Tháng, ngày trong kỳ, nút kỳ trước / Hôm nay
    / kỳ sau; thẻ tiền vào/ra/ròng/giao dịch; bảng theo tài khoản; bảng thu
    nhập theo nguồn; bảng lịch sử các kỳ (bấm *Xem* để nhảy kỳ). Có nút *Đã
    xem báo cáo* khi tuần đang xem là tuần chưa đánh dấu.
  - `+layout.svelte`: banner **“Báo cáo cuối tuần đã sẵn sàng”** toàn cục khi
    `app.reminder.pending` (kèm số liệu vào/ra/ròng, nút *Xem báo cáo* tới
    `#nguon-tien` và *Đã xem*); `requestUserAttention(Critical)` nháy taskbar
    1 lần/tuần (thêm quyền `core:window:allow-request-user-attention` trong
    capabilities); kiểm tra lại mỗi 60 giây và khi cửa sổ hiện lại để báo cáo
    đến hạn lúc thứ 7 xuất hiện dù app mở liên tục. Không thêm crate
    notification/tray mới; hoạt động hoàn toàn offline.
  - `state.svelte.ts` giữ `reminder`, `refreshReminder()`,
    `acknowledgeReminder()`; `backend.ts`/`types.ts` thêm DTO + wrapper Tauri;
    `mock.ts` có demo cho chế độ xem trước trình duyệt.
- **Kiểm chứng**: `xu-analytics` **11** unit test pass (thêm
  `source_flow_report_tracks_accounts_transfers_and_income_sources`: chuyển
  khoản nội bộ không tính thu/chi nhưng đổi số dư hai tài khoản; đầu/cuối kỳ
  tháng; lịch sử tuần/tháng; thu nhập theo danh mục); `xu-storage` **16**
  test pass; `xu-ocr` **51** test pass; `npm run check` 0 lỗi/0 cảnh báo;
  `npm run test:format` 5/5; `npm run build` thành công; `npm run tauri build`
  thành công.
- **Artifact build mới**: `target\release\xu.exe` 13 756 928 B SHA-256
  `7E40161D2DD85100E3D33EC3944CA05F3758872C2C2CAF51CD4F30682C0F7D64`;
  `target\release\xu-windows.exe` 20 945 920 B SHA-256
  `3FEF5EA7888AF0A08D349C4E6D4FD8E728CF1DAEAFC3F057239F3BD42DF2D8E5`;
  `target\release\bundle\nsis\Flowly_0.1.0_x64-setup.exe` 5 853 670 B SHA-256
  `B96517233A805CE3653FE9AD0771E1DBCB08227150E49B6BC5C058AAE8170EB5`.

## D34. Sửa switch Tuần/Tháng + chi tiết từng hóa đơn trong báo cáo nguồn tiền

- **Yêu cầu**: nút chuyển (switch) trong UI bị lỗi (ảnh `image.png`); báo cáo
  theo tuần phải **liệt kê chi tiết từng hóa đơn / giao dịch** chứ không chỉ
  tổng số tiền đã tiêu.
- **Switch button**: `.segmented` trong `apps/windows/src/app.css` trước đây
  dùng `display: grid; grid-template-columns: repeat(3, 1fr)` nên switch 2 nút
  (Tuần/Tháng) chỉ chiếm 2/3 chiều rộng, chừa một cột trống, và cao 21px lệch
  với ô ngày 32px. Sửa thành `inline-grid` + `grid-auto-flow: column` +
  `grid-auto-columns: minmax(0, 1fr)` (kích thước theo nội dung), nút có
  `padding 0 10px`, `min-width 44px`, hover/focus rõ; `.appearance .segmented`
  vẫn full-width cho 3 nút Sáng/Tự động/Tối. Trong `.report-toolbar`,
  switch cao 32px, nút cao 28px, `min-width 64px`, `padding 0 14px`, chữ
  12.5px; theme tối nút active `#636366` + chữ trắng.
- **Chi tiết hóa đơn**:
  - `xu-analytics`: thêm `SourceFlowTransaction` và trường
    `SourceFlowReport.transactions`; `period_transactions` lấy đúng tập đã
    duyệt như `cashflow` (`confirmed`, chưa xoá mềm, chưa gộp,
    `transfer_group_id IS NULL`, trong `[from, to]`), join tài khoản + danh mục,
    kèm `details_json` đã parse thành `TransactionDetails`, `vat_minor`,
    `business_party`, `invoice_number`, `scope`, `base_amount_minor` và cờ
    `has_receipt_image` qua `EXISTS` bảng `receipt_images`; sắp xếp theo ngày
    tăng dần. Chuyển khoản nội bộ không nằm trong danh sách chi tiết.
  - `types.ts`: thêm `SourceFlowTransactionDto` + `transactions` trong
    `SourceFlowReportDto`; `mock.ts`: dữ liệu mẫu khớp tổng demo (lương
    10.000.000 ₫; Grab 45.000 ₫; MOTA CAFE 85.000 ₫ kèm 3 món; cơm trưa
    145.000 ₫; Bách Hóa Xanh 1.070.000 ₫ kèm 4 món).
  - `report/+page.svelte`: mục **Chi tiết hóa đơn & giao dịch trong kỳ** ngay
    dưới các thẻ tổng hợp: ngày, tên cửa hàng/nội dung, badge *Hóa đơn* + số
    hóa đơn, danh mục + phân loại cá nhân/doanh nghiệp, tài khoản, số tiền
    gốc/quy đổi VND (`formatDualSigned`); mỗi giao dịch có `TxnDetails` mở sẵn
    (các món, VAT/giảm giá, trường hóa đơn, nội dung gốc, nút xem ảnh hóa đơn
    gốc đã lưu nếu có). Sửa lỗi CSS để `min-width: 760px` chỉ áp cho bảng
    ngoài (`.flow-txns > table`), không ép bảng món bên trong.
  - Header mục nguồn tiền đổi sang `.flow-head` flex wrap; `.shell` dùng
    `minmax(0, 1fr)`, `.main` thêm `min-width: 0`, `.panel` thêm
    `overflow-x: auto` để bảng chi tiết rộng không đẩy tràn ngang cả trang.
  - Banner nhắc thứ 7 thêm số giao dịch trong kỳ.
- **Kiểm chứng**: `xu-analytics` **12** test pass (thêm
  `source_flow_report_includes_invoice_details_and_receipt_image_flag` kiểm
  tra danh sách khớp `transaction_count`, có/không gồm chuyển khoản nội bộ,
  chi tiết món + cờ ảnh hóa đơn + thứ tự ngày; test cũ kiểm tra danh sách tuần
  khớp số giao dịch); `xu-storage` **16** test pass; `cargo fmt -p xu-analytics
  -p xu-windows -- --check` sạch; `cargo check -p xu-windows --offline` pass;
  `npm run check` 0 lỗi/0 cảnh báo; `npm run test:format` 5/5; `npm run build`
  thành công; `npm run tauri build` thành công. Xem trước trình duyệt (sáng +
  tối, rộng 800/1000px): nút Tuần/Tháng bằng nhau 64×28px trong khung 32px,
  không tràn trang ngang, bảng chi tiết và bảng món hiển thị đúng.
- **Artifact build mới**: `target\release\xu.exe` 13 756 928 B SHA-256
  `F0ABBEF96836C7FCE986E1FA21EF0AC36FA2A9B04CFD741B8E92E7E6F109B7B1`;
  `target\release\xu-windows.exe` 20 966 400 B SHA-256
  `2CE7D23BFD6B63099A4CDF5C701BE6BB88D29347E479BE58C362F9D2C077475C`;
  `target\release\bundle\nsis\Flowly_0.1.0_x64-setup.exe` 5 860 711 B SHA-256
  `0ED41BC557518F4837B75EB7DA893FB7795F8D7E93205F0BC3AA2ED7B390DA41`.

## D35. Lấp các khoảng trống quản lý chi tiêu (giao dịch, chuyển khoản, danh mục/tài khoản, ngân sách, định kỳ, backup/import)

- **Bối cảnh**: rà lại code sau D34 thấy nhiều phần lõi đã có trong storage/CLI
  nhưng UI chưa dùng được, hoặc thiếu command Tauri: chưa sửa giao dịch đầy đủ,
  chưa tìm/lọc/gộp trên UI, chưa tạo chuyển khoản nội bộ, chưa quản lý danh mục
  /tài khoản, chưa có ngân sách/định kỳ, chưa xem lịch sử nhập & hoàn tác, chưa
  kiểm tra/khôi phục backup trong app, chưa xuất CSV giao dịch cá nhân theo kỳ.
  Dùng sẵn schema v5 (bảng `budgets`, `recurring`, `transfer_groups`,
  `receipt_images`), **không đổi schema**.
- **Nhóm 1 — Giao dịch**:
  - Storage: mở rộng `TxnQuery` (`text`, `uncategorized`, `has_image`, `merged`,
    `offset`), thêm `count_transactions`; `update_transaction` sửa đủ trường
    (kể cả đổi tài khoản/ngoại tệ/tỷ giá, tự tính lại `base_amount_minor`, ghi
    `op_log`); `create_transfer` (2 chân confirmed + `transfer_groups`,
    VND↔VND và VND↔ngoại tệ, rollback nếu lỗi); `unlink_transfer` (hủy liên kết,
    đánh dấu nhóm `broken`).
  - Tauri: `search_transactions`, `get_transaction`, `update_transaction`,
    `merge_transactions`, `unmerge_transaction`, `create_transfer`,
    `unlink_transfer`; `TxnDto` thêm `categoryId`, `transferGroupId`,
    `hasReceiptImage` giữ nguyên.
  - UI **`/transactions`**: bộ lọc text/trạng thái/tài khoản/danh mục/phân
    loại/khoảng ngày/chưa phân loại/có ảnh/đã gộp, phân trang 25 dòng, sửa đầy
    đủ (kể cả ngoại tệ + tỷ giá, trường doanh nghiệp), duyệt, xoá mềm, gộp 2
    bước (chọn dòng đích → “Gộp vào đây”), bộ lọc “Đã gộp” + “Hoàn tác gộp”,
    hiện chi tiết + ảnh hóa đơn qua `TxnDetails`. Nút **Sửa** ở Tổng quan và
    Duyệt & phân loại mở `/transactions?edit=<id>`; `TxnDetails` chỉ cần hiện
    khối khi có chi tiết hoặc có ảnh.
- **Nhóm 2 — Chuyển khoản nội bộ**: UI **`/transfer`** chọn tài khoản
  nguồn/đích, số tiền, số tiền nhận nếu khác loại tiền (từ chối cặp 2 ngoại tệ
  khác nhau vì cần một chân VND), ngày, ghi chú; hiển thị các nhóm chuyển khoản
  gần đây (gom theo `transferGroupId`) và nút hủy liên kết.
- **Nhóm 3 — Danh mục & tài khoản**:
  - Storage: `get_category`, validate tên/parent trong `create_category_scoped`,
    `update_category` (giữ tối đa 2 cấp, đổi loại bị chặn khi có con),
    `delete_category` (chặn nếu còn con, giao dịch sống, ngân sách, định kỳ
    hoặc luật phân loại); `update_account` (loại tiền bất biến, tính lại số dư)
    + archive/bỏ lưu trữ.
  - Tauri: `add_category`, `update_category`, `delete_category`,
    `update_account`, `archive_account`; `AccountDto` thêm `openingDate`,
    `institution`, `last4`, `archived`; `CategoryDto` thêm `sortOrder`.
  - UI **`/manage`**: bảng danh mục 2 cấp (thêm/sửa/xoá, chọn cha, loại, phạm
    vi dùng chung/cá nhân/doanh nghiệp; khoá đổi loại/cha khi đang có con);
    bảng tài khoản (sửa tên/loại/số dư đầu kỳ/ngày/ngân hàng/4 số cuối, lưu trữ
    /bỏ lưu trữ, không sửa loại tiền).
- **Nhóm 4 — Ngân sách tháng**:
  - Storage: `repo/budget.rs` (`Budget`, `NewBudget`, CRUD, validate hạn mức
    tháng).
  - Analytics: `budget_progress(conn, ledger_id, month, today)` — ngân sách
    đang áp dụng theo tháng bắt đầu, gộp danh mục con, chỉ tính chi đã duyệt
    không gồm chuyển khoản nội bộ, cộng dự báo các kỳ định kỳ còn lại trong
    tháng, trả `spent/limit/remaining/percent/overBudget/rollover/
    recurringForecast/projected/byCategory`.
  - Tauri + UI **`/budgets`**: chọn tháng, thẻ tiến độ có thanh %, cảnh báo
    vượt hạn mức, chi tiết theo danh mục, form thêm/sửa/xoá (danh mục trống =
    tổng chi tiêu).
- **Nhóm 5 — Định kỳ**:
  - Storage: `repo/recurring.rs` (`Recurring`, `NewRecurring`, CRUD,
    `set_recurring_status`, `post_due_recurring`, `recurring_due_count`,
    `recurring_forecast_minor`, rrule đơn giản
    `FREQ=DAILY|WEEKLY|MONTHLY|YEARLY;INTERVAL=n`); mỗi kỳ đến hạn tạo giao
    dịch **chờ duyệt** (tối đa 24 kỳ/lần), tài khoản ngoại tệ chưa hỗ trợ.
  - Tauri + UI **`/recurring`**: danh sách kèm badge “Đến hạn”, form thêm/sửa/
    xoá, đổi trạng thái active/paused/ended, nút *Ghi nhận kỳ đến hạn*.
- **Nhóm 6 — Backup khôi phục, lịch sử nhập, CSV cá nhân**:
  - Tauri: `import_batches` (kèm `liveCount`), `undo_import` (kiểm tra chủ sở
    hữu batch rồi xoá mềm các giao dịch còn sống), `verify_backup`,
    `restore_backup` (verify trước → tạo backup an toàn
    `%APPDATA%\xu\backups\pre-restore-<timestamp>.xubk` → restore → mở lại
    backend; trả `safetyBackup`, `rowsInserted`, `totalsMatch`, `manifest`),
    `export_source_flow` (CSV UTF-8 BOM, CRLF, dòng từng giao dịch +
    `TỔNG CỘNG`).
  - UI: **`/import`** thêm bảng lịch sử đợt nhập + nút Hoàn tác (có xác nhận);
    **`/settings`** thêm panel kiểm tra/khôi phục backup (chọn `.xubk`, mật
    khẩu, cảnh báo ghi đè, hiện manifest + backup an toàn sau khôi phục);
    **`/report`** thêm nút *Xuất CSV giao dịch trong kỳ*.
- **Sidebar**: thêm 5 link (Giao dịch, Chuyển khoản, Ngân sách, Định kỳ, Quản
  lý); `.sidebar` có `overflow-y: auto` để 11 mục không tràn trên màn thấp.
- **Kiểm chứng**: `cargo fmt -p xu-analytics -p xu-storage -p xu-windows --
  --check` sạch; `cargo +stable-x86_64-pc-windows-gnu check -p xu-windows
  --offline` pass; `xu-storage` **25** test pass; `xu-analytics` **14** test
  pass; `npm run check` 0 lỗi/0 cảnh báo; `npm run test:format` 5/5;
  `npm run build` thành công; `npm run tauri build` (MSVC) thành công. Xem trước
  trình duyệt (1000px, dữ liệu mẫu) qua 11 route: không có lỗi console, không
  tràn ngang trang (`documentElement.scrollWidth <= innerWidth`; các bảng rộng
  cuộn trong panel), sidebar cuộn dọc được, chuyển chủ đề tối hoạt động.
- **Artifact build mới** (từ build MSVC sau D35): `target\release\xu-windows.exe`
  21 975 040 B SHA-256
  `B984E32673F997E9F6CF3209839FF0C21BCEA742C00A44F4062FEAAF98A63F84`;
  `target\release\bundle\nsis\Flowly_0.1.0_x64-setup.exe` 6 147 260 B SHA-256
  `ABB42F99E731343096EE4A3B00C83067A3A813A01FB9393A110DE0D9B0D37D01`;
  `target\release\xu.exe` (CLI, không đổi trong D35) 13 756 928 B SHA-256
  `F0ABBEF96836C7FCE986E1FA21EF0AC36FA2A9B04CFD741B8E92E7E6F109B7B1`.
- **Chưa làm / hoãn có chủ ý** (không tuyên bố đã xử lý hết mọi khoảng trống):
  DPAPI / app lock, biểu đồ, PDF/MoMo, OCR batch, mục tiêu & công nợ UI,
  tag & luật phân loại UI, sync/iOS (chờ thiết bị thứ hai/Mac).

## Đợt “hoàn thiện các khoảng trống” - Phase 0 (schema v6 + pre-migration snapshot)

- **D36 - Schema v6** (`docs/schema-v6.sql`, `SCHEMA_VERSION = 6`, `migrations::latest_version()` = 6):
  - `categories.is_hidden INTEGER NOT NULL DEFAULT 0 CHECK (...)` - ẩn khỏi picker,
    lịch sử/báo cáo vẫn giữ tên; `Category`/`CategoryDto` có `isHidden`.
  - `budgets.scope TEXT NOT NULL DEFAULT 'all' CHECK ('all','personal','business')`
    - dữ liệu cũ mặc định `all`; `Budget.scope` đọc/ghi, `NewBudget` giữ nguyên 6
    field và tạo mới với `all` (UI chọn scope ở Phase 4).
  - `transfer_groups.kind` (mặc định `internal`, 6 giá trị:
    `internal`, `credit_card_payment`, `wallet_topup`, `wallet_withdraw`,
    `savings_deposit`, `savings_withdraw`) và `transfer_groups.count_in_report`
    (mặc định `0`); chưa có struct Rust, dùng ở Phase 2.
  - Không ghi đè dữ liệu cũ, không đổi hành vi báo cáo hiện tại.
- **Snapshot trước migration**: trong `Db::init` (sau kiểm tra key/PRAGMA/WAL,
  trước `migrations::apply`), khi `0 < user_version < latest_version` và mở file
  (không áp dụng in-memory): backup bằng `rusqlite::backup::Backup` sang file tạm
  trong `<thư mục DB>/backups/`, đặt cùng `PRAGMA key`, chuyển `journal_mode=DELETE`
  để bản snapshot tự đứng một mình, verify mở lại + `user_version == from`
  (và `cipher_version` khi bật `sqlcipher`), `sync_all`, rồi đổi tên thành
  `pre-migrate-v{from}-to-v{to}-{stamp}.db` (thêm `-1`, `-2`... nếu trùng).
  Bất kỳ lỗi nào (kể cả không tạo được thư mục `backups`) thì xoá file tạm và
  trả lỗi, **không chạy migration**; DB giữ nguyên `user_version`.
- **Rusqlite**: bật feature `backup` ở workspace (`Cargo.toml`).
- **Kiểm chứng**: thêm test `migration_v5_to_v6_snapshots_and_applies_defaults`
  (tạo DB v5 bằng `migrations::apply_until(_, 5)`, mở qua `Db::open`, kiểm tra
  default cột mới, snapshot tồn tại và vẫn `user_version = 5`) và
  `failed_pre_migration_snapshot_keeps_schema_untouched` (chặn thư mục `backups`
  bằng file thường -> `Db::open` lỗi, schema vẫn v5, không có `is_hidden`).
  `xu-storage` **27/27**, `xu-analytics` **14/14**, `cargo check -p xu-windows
  --offline` pass, `npm run check` 0 lỗi/0 cảnh báo.

## Đợt “hoàn thiện các khoảng trống” - Phase 1 (vòng đời giao dịch)

- **D37 - Sắp xếp, Thùng rác, khôi phục, ảnh hóa đơn, nhân bản**:
  - **Storage sắp xếp**: `TxnSort { Date, Amount }` (mặc định `Date`) và
    `TxnOrder { Desc, Asc }` (mặc định `Desc`) thêm vào `TxnQuery`; ORDER BY
    allowlist cố định trong `txn_order_sql`, tie-break theo `occurred_at` + `id`.
    Sắp theo số tiền dùng `ABS(t.base_amount_minor)` (số VND quy đổi) nên giao
    dịch ngoại tệ đứng đúng theo giá trị quy đổi, không theo số tiền gốc.
    `count_transactions` vẫn bind 11 tham số lọc như trước.
  - **Storage Thùng rác + khôi phục**: `TxnQuery.trashed`; `?2` có 3 trạng thái
    `0` sống (`deleted_at IS NULL AND merged_into_id IS NULL`), `1` đã gộp
    (`merged_into_id IS NOT NULL`), `2` thùng rác (`deleted_at IS NOT NULL AND
    merged_into_id IS NULL`, `merged` được ưu tiên nếu cả hai bật).
    `restore_transaction(id)`: idempotent trên dòng sống (không ghi op), từ chối
    dòng đã gộp (“dùng hoàn tác gộp”), không có id -> `NotFound`; khi khôi phục
    thật thì set `deleted_at = NULL` + log op `transaction/restore`; xoá mềm vẫn
    chặn chân chuyển khoản và log `transaction/delete`. `undo_import_batch` dùng
    chung vòng đời xoá mềm nên các dòng bị hoàn tác nhập nằm trong Thùng rác và
    khôi phục lẻ được mà không đổi trạng thái batch (`undone`).
  - **Storage ảnh hóa đơn**: `replace_receipt_image` thay ảnh nguyên tử (xoá mềm
    ảnh cũ + tạo ảnh mới trong cùng transaction, log metadata `delete` cũ +
    `create` mới); nếu ảnh mới lỗi validate/ghi thì ảnh cũ vẫn là ảnh đang dùng.
    `delete_receipt_images(ledger, txn)` xoá mềm toàn bộ ảnh đang sống, trả số
    lượng (0 thì không ghi op), mỗi ảnh log `receipt_image/delete`.
    `get_receipt_image` / `receipt_image_transaction_ids` vẫn chỉ thấy ảnh sống.
  - **Tauri**: thêm `MAX_LIST_ROWS = 100_000` cho `list_transactions`,
    `list_pending`, `list_unclassified`, `search_transactions` (bỏ trần 500/200);
    `SearchTxnInput` nhận `trashed`, `sort` (`date|amount`), `order`
    (`desc|asc`), từ chối `merged` + `trashed` cùng lúc; thêm command
    `restore_transaction` (kiểm tra giao dịch thuộc sổ hiện tại) và
    `delete_receipt_image`; `save_receipt_image` nhận thêm `replace?: bool`.
  - **TS/mock**: `SearchTxnInput` thêm 3 trường trên; `backend.ts` thêm
    `restoreTransaction`, `deleteReceiptImage`, cờ `replace` cho
    `saveReceiptImage`; `demoSearchTransactions` lọc theo `trashed` (có 1 dòng
    mẫu trong Thùng rác), sort theo `|baseAmountMinor|` hoặc ngày với chiều
    `asc/desc`, tie-break id.
  - **UI `/transactions`**: tab *Giao dịch / Thùng rác*; chọn *Sắp xếp* (ngày /
    số tiền) + *Thứ tự* (giảm/tăng dần); Thùng rác chỉ có nút *Khôi phục* (ẩn
    gộp/nhân bản/sửa); nút *Nhân bản* mở `/add?from=<id>`; form sửa có mục *Ảnh
    hóa đơn* (xem ẩn, thêm, đổi, xoá — có xác nhận, báo lỗi riêng, ảnh xem trước)
    và ghi chú “Chi tiết hóa đơn được giữ nguyên”; xoá chuyển vào Thùng rác.
  - **UI `/add` nhân bản**: đọc `?from=<id>` -> `getTransaction` ->
    `duplicateDraft` (helper thuần `src/lib/txn-prefill.ts`, có test Node):
    điền tài khoản, loại tiền, tỷ giá, số tiền, danh mục (chỉ nếu hợp lệ với
    phân loại), ghi chú, phân loại, trường doanh nghiệp, details; ngày = hôm
    nay, trạng thái = chờ duyệt, **không sao chép ảnh**; nếu tài khoản đích
    không dùng được loại tiền gốc thì để trống số tiền; banner “Đang nhân bản
    giao dịch” + link *Nhập mới từ đầu*; giao dịch nguồn được bỏ qua khi kiểm
    tra trùng mềm. Các chỗ `listTransactions(200)` (kiểm tra trùng, gợi ý danh
    mục, nhập nhiều tin) và `/pending` (500), `/transfer` (200) chuyển sang
    `100_000`.
  - **Kiểm chứng**: `xu-storage` **29/29** (thêm
    `receipt_image_replacement_and_delete_keep_latest_live` — thay ảnh thất bại
    giữ ảnh cũ, thay thành công đọc ảnh mới, xoá log 1 lần rồi idempotent;
    `transaction_sort_trash_and_restore` — 4 tổ hợp sort/order với USD quy đổi,
    xoá mềm -> Thùng rác -> khôi phục -> op log `create/delete/restore`, gộp
    không vào Thùng rác, restore từ chối dòng đã gộp, `NotFound`; mở rộng
    `import_fingerprint_dedup_and_undo` kiểm tra hoàn tác nhập + khôi phục lẻ),
    `xu-analytics` **14/14**, `cargo check -p xu-windows --offline` và
    `-p xu-cli --offline` pass, `cargo fmt -p xu-storage -p xu-windows -- --check`
    sạch, `npm run check` 0 lỗi/0 cảnh báo, `npm run test:format` **9/9** (thêm
    `tests/txn-prefill.test.mjs`), `npm run build` thành công. Xem trước
    `vite preview` (mock, 1000px): `/transactions` có 2 tab, tab Thùng rác hiện
    đúng 1 dòng mẫu + nút Khôi phục; sort số tiền giảm dần đưa NETFLIX USD
    (-508.000 ₫ quy đổi) lên đầu, tăng dần đảo đúng thứ tự; `?edit=` hiện form
    sửa có mục Ảnh hóa đơn; `/add?from=demo-txn-1` và `from=demo-txn-5` điền
    đúng VND/USD + tỷ giá + danh mục + banner; `/pending` tải 2 dòng; không lỗi
    console, không tràn ngang ở 1000px.
  - **Artifact**: chưa build lại bản MSVC sau Phase 1 (artifact trong D35/D36
    vẫn là bản `55548dd`; sẽ build + ghi hash ở Phase 7).
  - **Chưa làm / còn hoãn (không tuyên bố hết khoảng trống)**: Phase 2–7
    (chuyển khoản nâng cao, danh mục ẩn/màu/icon + rules, ngân sách scope,
    backup gần đây/auto + DPAPI, app lock PIN/Windows Hello, build cuối) chưa
    làm; sync/iOS hoãn tới khi có thiết bị thứ hai/Mac.

## Quyết định còn mở


1. ~~**Frontend**~~: đã chốt SvelteKit (D16).
2. **Tên publish**: `xu` đã có trên crates.io; cần tên khác nếu publish crate.
3. **Recovery key cho backup**: chỉ mật khẩu, hay thêm recovery key 24 từ?
   Hiện tại: chỉ mật khẩu, đã cảnh báo mất mật khẩu = mất backup.
4. **Windows Hello**: dùng cho mở khóa UI hay chỉ xác nhận thao tác nhạy cảm?
5. **Icon + bản phát hành**: icon hiện là placeholder; NSIS/release build chờ MSVC.
