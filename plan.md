# Kế hoạch xây dựng app quản lý chi tiêu bằng Rust (v2)

Dec 12, 2026 · Bản sửa đổi sau đánh giá

## 0. Thay đổi so với bản đầu

| Vấn đề ở bản đầu | Sửa đổi trong bản này |
| --- | --- |
| Phạm vi quá rộng (4 sản phẩm trong 1) | Giai đoạn đầu chỉ dùng cá nhân. Hóa đơn và công nợ chuyển thành phụ lục "dự án tiếp theo" |
| Sync làm trước ingest, ingest iOS chưa được chứng minh | Thêm Giai đoạn 0 (spike) kiểm chứng ingest trên iPhone thật; lộ trình đảo thành lõi, Windows, sync, rồi iOS |
| Sync tự viết quá nặng | Một kênh duy nhất (S3/WebDAV), bỏ LAN và relay, có spike đánh giá thư viện sync, có versioning |
| Hai UI stack và chưa có Mac | Có Mac là cổng quyết định cuối Giai đoạn 0; lộ trình chạy được không cần iOS |
| Schema thiếu cột đồng bộ, định nghĩa số dư và đa tiền tệ chưa rõ | Sửa ở mục 4 |
| Dedup dễ gộp nhầm, parser thất bại hoàn toàn | Dedup ưu tiên không mất giao dịch; parser có trạng thái parse một phần |
| Không có lộ trình, mốc, tiêu chí xong | Mục 10 |

## 1. Tổng quan và quyết định nền tảng

Mục tiêu: một app thu chi local-first chạy trên Windows và iPhone, dùng một lõi Rust chung, tự động bắt giao dịch từ ngân hàng/ví thay cho nhập tay.

### Nguyên tắc thiết kế

1. Tài khoản ngân hàng là nguồn sự thật. MoMo, VNPay, Apple Pay là kênh thanh toán, gắn vào giao dịch bằng trường `channel`.
2. Tiền luôn là số nguyên đơn vị nhỏ nhất kèm mã tiền tệ, không dùng số thực.
3. Mọi dữ liệu thô nhận vào đều được lưu nguyên bản để phân tích lại khi parser được sửa.
4. Giao dịch tự động vào hàng chờ duyệt trước, người dùng xác nhận nhanh thay vì nhập.
5. Thiết kế sync ngay từ schema đầu tiên, không vá thêm về sau.
6. Không thu thập mật khẩu internet banking của người dùng.
7. Kiểm chứng giả thuyết rủi ro nhất trước khi đầu tư xây dựng.
8. Thà trùng giao dịch (người dùng duyệt) còn hơn mất giao dịch.

| Hạng mục | Quyết định |
| --- | --- |
| Mô hình dữ liệu | Local-first: SQLite mã hóa trên từng thiết bị, đồng bộ bằng op-log mã hóa đầu cuối, không bắt buộc có server |
| Nền tảng | Windows trước; iOS chỉ bắt đầu khi có Mac (hiện chưa có, xem mục 10) |
| Đối tượng | Dùng cá nhân. Chừa sẵn `ledger_id` để mở rộng sang gia đình hoặc kinh doanh về sau |
| Mở rộng chừa sẵn | Nhiều sổ (ledger), đa tiền tệ, gói parser theo quốc gia, i18n |
| Nguồn tiền | MB, Techcombank, ACB, MoMo, Apple Pay, VNPay |
| Ngôn ngữ | Rust cho lõi; Tauri 2 cho Windows; Swift (SwiftUI) cho iOS |

## 2. Phạm vi tính năng

| Mức | Nhóm | Tính năng |
| --- | --- | --- |
| MVP | Tài khoản | Nhiều ví: tiền mặt, ngân hàng, ví điện tử, thẻ tín dụng, tiết kiệm |
| MVP | Giao dịch | Thu, chi, chuyển khoản nội bộ (không tính vào thu/chi); ghi chú, tag |
| MVP | Danh mục | Phân cấp, mặc định theo locale Việt Nam (lì xì, tiền nhà trọ…), tự thêm |
| MVP | Nhập dữ liệu | Nhập tay, import sao kê CSV/Excel |
| MVP | Hàng chờ duyệt | Xác nhận hàng loạt, sửa danh mục, cờ "nghi trùng" |
| MVP | Truy vấn | Tìm kiếm, lọc, sửa hàng loạt |
| MVP | Tổng quan | Số dư, thu/chi tháng, top danh mục |
| MVP | Bảo mật | Khóa app bằng Windows Hello; mã hóa DB; xuất CSV/Excel |
| V1 | Sync | Đồng bộ Windows và iPhone một kênh (mục 6) |
| V1 | Tự động | App Intent trên iOS nhận SMS/Wallet, đối soát số dư |
| V1 | Ngân sách | Theo danh mục và tháng, cảnh báo ở 80% và 100% |
| V1 | Định kỳ | Tiền nhà, subscription, lương; tự phát hiện khoản lặp; nhắc hạn thẻ tín dụng |
| V1 | Mục tiêu | Quỹ tiết kiệm có tiến độ và hạn |
| V1 | Nợ cá nhân | Vay, cho vay, chia tiền nhóm |
| V1 | Đa tiền tệ | Tỷ giá lưu theo ngày giao dịch |
| V1 | Sao lưu | Sao lưu mã hóa ra file hoặc kho do người dùng chọn |
| V2 | Tiện ích iOS | Widget, Share Extension, OCR hóa đơn bằng Vision, ảnh đính kèm giao dịch |
| V2 | Phân tích | Sankey, dự báo dòng tiền, "an toàn để chi", phát hiện bất thường |
| V2 | Tài sản | Net worth, đầu tư cơ bản |
| V2 | Báo cáo | Báo cáo tuần/tháng tự động, xuất PDF/Excel, so sánh kỳ |

**Ngoài phạm vi**: đa người dùng có phân quyền, server trung tâm, hóa đơn và công nợ (xem Phụ lục A), phát hành hóa đơn điện tử hợp lệ với cơ quan thuế, liên kết ngân hàng bằng tài khoản internet banking.

## 3. Kiến trúc

Một workspace Cargo chứa lõi Rust dùng chung: Windows gọi trực tiếp từ Tauri, iPhone gọi qua UniFFI. Mọi nghiệp vụ nằm trong lõi, nên hai app chỉ là lớp giao diện và tích hợp hệ điều hành.

| Quyết định | Chọn | Lý do |
| --- | --- | --- |
| UI Windows | Tauri 2 (UI web, WebView2) | Nhẹ, gọi thẳng crate Rust |
| UI iPhone | SwiftUI + UniFFI | Cần App Intents, Face ID native; lõi dùng lại 100%. Giữ UI tối giản ở bản đầu: nhập nhanh, duyệt hàng chờ, xem số dư |
| Phương án đã loại | Tauri hoặc Dioxus cho cả hai nền tảng | App Intents vẫn phải viết Swift; hệ sinh thái mobile còn non |
| Cấu trúc thư mục | `crates/` (domain, storage, ingest, categorize, analytics, sync), `packs/vn/`, `apps/` (windows, ios, cli) | Tách logic thuần khỏi I/O để test dễ |
| CLI | `apps/cli` | Thử lõi, chạy test tích hợp, và đóng vai "thiết bị thứ hai" khi test sync |
| Lưu trữ | SQLite + SQLCipher | Local-first, mã hóa tại chỗ |
| DB trên iOS | File trong App Group container, bật WAL | App chính và App Intent là hai tiến trình khác nhau |
| Thư viện chính | `serde`, `uuid` (v7), `time`, `regex`, `toml`, `csv`, `calamine` (đọc Excel), `rust_xlsxwriter` (ghi Excel), `reqwest`, `argon2`, `chacha20poly1305`, `tracing`, `thiserror`, `proptest`, `insta` | Thư viện PDF chọn khi tới báo cáo V2 |

### Tên app và cấu trúc workspace

Tên làm việc là **Xu** (cần kiểm tra trùng tên trên App Store và crates.io trước khi cam kết).

```text
xu/
├─ Cargo.toml                 (workspace)
├─ crates/
│  ├─ xu-domain/              kiểu nghiệp vụ, Money, luật thuần
│  ├─ xu-storage/             SQLCipher, migration
│  ├─ xu-ingest/              RawEvent, parser, dedup, hàng chờ
│  ├─ xu-categorize/          luật, chuẩn hóa merchant
│  ├─ xu-analytics/           truy vấn tổng hợp, dự báo
│  ├─ xu-sync/                op-log, HLC, mã hóa, SyncBackend
│  └─ xu-ffi/                 lớp UniFFI (tạo khi có Mac)
├─ packs/vn/                  mbbank.toml, techcombank.toml, acb.toml, momo.toml,
│                             wallet.toml, tests/ (mẫu đã che + snapshot)
├─ apps/
│  ├─ cli/
│  ├─ windows/                Tauri 2
│  └─ ios/                    SwiftUI (tạo khi có Mac)
├─ docs/                      kết quả Giai đoạn 0, quy tắc hòa giải sync
└─ .github/workflows/         CI
```

## 4. Mô hình dữ liệu sync-ready

### Quy ước bắt buộc

- ID là UUIDv7 sinh phía client, không dùng số tự tăng.
- **Mọi bảng nghiệp vụ** có `updated_at` (HLC), `device_id`, `deleted_at` (xóa mềm) và `ledger_id`. Các bảng bất biến (`op_log`, `raw_events`, `fx_rates`) không cần.
- Mọi thay đổi ghi vào `op_log` append-only; trạng thái hiện tại cập nhật song song trong cùng một giao dịch DB.
- Tiền = `amount_minor` (số nguyên) + `currency`; số chữ số thập phân tra theo bảng tiền tệ (VND 0, USD 2).
- Thời gian lưu UTC, hiển thị theo múi giờ người dùng.
- Mỗi đoạn op-log mang `schema_version` và `oplog_format_version`.

```sql
-- Mọi bảng nghiệp vụ còn có: updated_at, device_id, deleted_at (không lặp lại bên dưới)
ledgers(id, name, base_currency, kind)
accounts(id, ledger_id, name, type, currency, opening_balance_minor, is_archived)
categories(id, ledger_id, parent_id, name, kind)        -- income | expense
merchants(id, ledger_id, name, normalized_name, default_category_id)
contacts(id, ledger_id, name)                            -- bản tối giản, phục vụ debts
transactions(
  id, ledger_id, account_id,
  amount_minor,            -- dương = tiền vào, âm = tiền ra
  currency, occurred_at,
  category_id, merchant_id, note,
  status,                  -- pending | confirmed
  source,                  -- manual | sms | wallet | api | email | import | ocr
  sources_json,            -- danh sách nguồn đã gộp vào giao dịch này
  channel,                 -- bank | momo | vnpay | apple_pay | qr | pos | cash
  external_ref, balance_after_minor,
  transfer_group_id,       -- nối 2 vế chuyển khoản nội bộ
  suspected_duplicate_of,  -- cờ nghi trùng, chờ người dùng duyệt
  raw_event_id)
raw_events(id, source, sender, payload, received_at,
           parse_status,   -- full | partial | failed
           parser_id)
rules(id, ledger_id, matcher, category_id, priority)
budgets(id, ledger_id, category_id, period, limit_minor)
recurring(id, ledger_id, template, rrule, next_due)
goals(id, ledger_id, name, target_minor, current_minor, deadline)
debts(id, ledger_id, contact_id, direction, principal_minor, due_date)
fx_rates(date, base, quote, rate)
attachments(id, transaction_id, blob_ref, kind)          -- dùng từ V2
op_log(id, device_id, hlc, schema_version, entity, entity_id, op, payload)
```

### Quy tắc nghiệp vụ đã chốt

- **Số dư** = số dư đầu kỳ + tổng `amount_minor` của giao dịch có `status = confirmed` và `deleted_at IS NULL`. Giao dịch `pending` hiển thị riêng là "đang chờ duyệt", không tính vào số dư.
- **Chuyển khoản khác tiền tệ**: mỗi vế giữ `amount_minor` thực tế của ví đó; tỷ giá thực suy ra và lưu cùng `transfer_group_id`. Bảng `fx_rates` chỉ dùng cho báo cáo quy đổi.
- **Dedup**:
  - Chắc chắn trùng (cùng `external_ref` và tài khoản): tự gộp, ghi nhận mọi nguồn vào `sources_json`.
  - Mơ hồ (không có mã tham chiếu, cùng số tiền, gần thời gian): **không gộp**, chỉ gắn `suspected_duplicate_of` để người dùng duyệt. Hai ly cà phê 45.000đ liên tiếp vẫn là hai giao dịch cho đến khi người dùng xác nhận khác.
  - Dedup chạy cả lúc ingest lẫn lúc merge sau sync.

**Dedup chéo nguồn**: một lần quẹt thẻ có thể sinh hai bản ghi, một từ Wallet (có merchant, không có mã tham chiếu) và một từ email hoặc sao kê ngân hàng (có số dư, mã tham chiếu). Cùng tài khoản, cùng số tiền, cách nhau vài phút và đến từ **hai nguồn khác nhau** thì gộp thành một giao dịch, ghi cả hai nguồn vào `sources_json`. Hai bản ghi cùng một nguồn thì không gộp, chỉ gắn cờ nghi trùng.

### Bất biến cần kiểm thử bằng property test

1. Số dư tài khoản = số dư đầu kỳ + tổng giao dịch confirmed chưa xóa.
2. Hai vế của một chuyển khoản nội bộ cộng lại bằng 0 (cùng tiền tệ) hoặc khớp tỷ giá đã lưu (khác tiền tệ).
3. Áp dụng cùng tập thao tác theo thứ tự bất kỳ trên hai thiết bị cho ra cùng trạng thái.
4. Xóa mềm không làm lệch số dư.

## 5. Tự động theo dõi dòng tiền (auto-ingest)

Trên iOS, app không đọc được SMS hay thông báo của app khác, nên giao dịch được bắt bằng Shortcuts Automation và nhập sao kê ở Windows. Mọi giả định về định dạng tin nhắn và hành vi của Shortcuts **chưa được kiểm chứng**, và được kiểm chứng ở Giai đoạn 0 trước khi xây tiếp.

### Nguồn theo từng ngân hàng và ví

| Nguồn | Cách bắt dữ liệu | Cần kiểm tra trên máy thật |
| --- | --- | --- |
| Apple Pay | Automation "Transaction" của Wallet → App Intent | Thẻ nào đã thêm vào Wallet; automation có chạy không cần xác nhận không |
| MB, Techcombank, ACB | SMS biến động số dư → Automation "Message" lọc theo sender → App Intent. Dự phòng: sao kê, email, dịch vụ trung gian | Mỗi ngân hàng gửi SMS hay chỉ push; tin có kèm số dư sau giao dịch không |
| VNPay | Không có nguồn riêng; lấy từ biến động tài khoản nguồn, gắn `channel = vnpay` theo nội dung | Nội dung giao dịch có dấu hiệu nhận diện VNPay không |
| MoMo | Email biên lai hoặc xuất lịch sử trong app | MoMo có gửi email hoặc xuất lịch sử không |
| Sao kê CSV/Excel/PDF | Nhập ở Windows; đường an toàn cho mọi ngân hàng và để đối soát | Định dạng file xuất của từng ngân hàng |
| Dịch vụ trung gian (Casso, SePay…) | App gọi API bằng khóa của chính bạn khi mở app hoặc từ Windows | Danh sách ngân hàng hỗ trợ, phí, điều khoản, cân nhắc riêng tư |

### Hồ sơ nguồn đã xác nhận và độ phủ

Mỗi tài khoản có một hồ sơ nguồn và hiển thị độ phủ (realtime, trễ theo sao kê, hoặc một phần) để bạn biết số dư tài khoản nào đáng tin tới đâu. Với tài khoản chỉ có sao kê, đối soát số dư dùng số dư cuối kỳ của sao kê thay cho `balance_after`.

| Nguồn | Hiện trạng | Cách bắt dữ liệu | Độ phủ |
| --- | --- | --- | --- |
| MB | Có thông báo giao dịch qua email | Windows quét email (IMAP); iPhone thử trigger Email của Shortcuts khi có Mac | Gần realtime |
| Techcombank, ACB | Chỉ push trong app | Sao kê định kỳ ở Windows; hỏi ngân hàng về email hoặc SMS và phí | Trễ theo sao kê |
| Apple Pay, VNPay | Dùng chung thẻ với ngân hàng, ghi về tài khoản của thẻ chính | Không có tài khoản riêng; `channel` chỉ là nhãn; bảng ánh xạ thẻ Wallet sang `account_id` | Theo tài khoản gốc |
| MoMo | Xuất lịch sử theo yêu cầu, không tự động | Nhập theo lô ở Windows; vế ngân hàng của nạp/rút khớp thành chuyển khoản nội bộ | Trễ, theo lô |
| Shortcuts (Message, Transaction) | Tạo được trigger; chưa xác nhận có chạy không cần hỏi | Chỉ dùng được khi có Mac để viết App Intent | Chưa dùng |

Tuyệt đối không thu thập tài khoản internet banking để scrape dữ liệu.

### Pipeline xử lý

1. **Thu nhận**: mọi nguồn tạo một `RawEvent` lưu nguyên bản.
2. **Parser**: chọn template theo sender hoặc nguồn, trích số tiền, chiều vào/ra, số dư sau giao dịch, thời gian, nội dung, mã tham chiếu, 4 số cuối tài khoản. Có ba kết quả: `full`, `partial` (chỉ lấy được số tiền và chiều, vẫn tạo giao dịch `pending` để người dùng bổ sung), `failed` (giữ trong `raw_events` để chạy lại).
3. **Chuẩn hóa merchant**: làm sạch chuỗi như "THANH TOAN QR GRAB\*" thành tên chuẩn.
4. **Khử trùng lặp** theo quy tắc ở mục 4.
5. **Nhận diện chuyển khoản nội bộ**: khớp hai giao dịch đối ứng giữa các ví của chính bạn, gắn chung `transfer_group_id`, loại khỏi thu/chi.
6. **Gán channel**: Apple Pay, VNPay, MoMo, QR, POS theo dấu hiệu trong nội dung.
7. **Phân loại**: luật người dùng, rồi lịch sử merchant, rồi gợi ý tự học đơn giản.
8. **Hàng chờ duyệt**: giao dịch ở trạng thái `pending`; người dùng xác nhận hàng loạt, sửa danh mục, hoặc bật tự xác nhận cho nguồn đã đủ tin cậy.
9. **Đối soát số dư**: so số dư tính được với `balance_after` trong tin nhắn; lệch nghĩa là thiếu hoặc trùng giao dịch và app cảnh báo.

### Parser dạng template khai báo

Mỗi mẫu tin là một file TOML (regex, ánh xạ trường, ví dụ mẫu), gom theo gói quốc gia như `packs/vn/mbbank.toml`. Sửa mẫu khi ngân hàng đổi định dạng không cần build lại lõi. Mỗi template đi kèm bộ snapshot test bằng tin nhắn mẫu đã che số tài khoản. App ghi nhận tỷ lệ parse thất bại để biết template nào cần sửa.

### Ràng buộc iOS cần nhớ

- App chính và App Intent là hai tiến trình khác nhau: DB nằm trong App Group container, bật WAL, giữ giao dịch ghi ngắn.
- Khóa SQLCipher để trong Keychain access group dùng chung, mức truy cập `AfterFirstUnlock`, nếu không Intent không mở được DB khi máy đang khóa. Đây là mục phải thử ở Giai đoạn 0.
- Không dựa vào chạy nền; ingest chạy khi Shortcuts kích hoạt, đồng bộ khi mở app.
- Windows xử lý phần nặng: nhập sao kê, quét email, đối soát hàng loạt.

## 6. Đồng bộ Windows và iPhone

Sync làm sau Windows MVP và trước iOS: hai "thiết bị" Windows và CLI đủ để test hội tụ mà chưa cần Mac. Không dựa vào iCloud vì iOS không cho app tự do đọc thư mục iCloud Drive và iCloud for Windows kém ổn định với nhiều file nhỏ.

| Thành phần | Thiết kế |
| --- | --- |
| Đơn vị đồng bộ | Op-log append-only, mỗi thao tác có `device_id` và HLC |
| Hòa giải xung đột | Cùng trường: HLC lớn hơn thắng; xóa mềm thắng sửa sau xóa; chuyển khoản nội bộ xử lý theo quy tắc riêng (tài liệu thiết kế ở dưới) |
| Mã hóa E2E | Khóa dữ liệu sinh ngẫu nhiên, bọc bằng khóa dẫn xuất từ cụm mật khẩu (Argon2id); kênh truyền chỉ thấy dữ liệu mã hóa |
| Kênh duy nhất ở bản đầu | Kho tương thích S3 (ví dụ Cloudflare R2) chứa các đoạn op-log mã hóa; WebDAV để sau |
| Trừu tượng | Trait `SyncBackend` để thêm kênh sau (LAN qua QR, relay tự host) mà không đổi lõi |
| Versioning | Mỗi đoạn log mang `schema_version` và `oplog_format_version`. Thiết bị gặp bản cao hơn mình hiểu thì dừng đồng bộ và báo cập nhật, không đoán |
| Nén lịch sử | Định kỳ chụp snapshot mã hóa và cắt op-log cũ |
| Ghép đôi thiết bị mới | Nhập cụm mật khẩu và cấu hình kho; mã QR ghép đôi để sau |

### Việc phải làm trước khi code sync

1. **Spike đánh giá 2 đến 3 ngày** (trong Giai đoạn 1): tự viết op-log + HLC so với cr-sqlite hoặc Loro. Tiêu chí: chạy được trên iOS và Windows, kích thước thư viện, cách xử lý xóa mềm, tích hợp được với SQLCipher.
2. **Tài liệu quy tắc hòa giải** kèm test case, tối thiểu gồm: sửa một vế chuyển khoản nội bộ thì vế kia ra sao; xóa mềm so với sửa đồng thời; dedup sau merge; hai thiết bị cùng ingest một giao dịch.

## 7. Phân tích dòng tiền và báo cáo

Phân tích tính bằng SQL (view và CTE) cho số liệu tổng hợp, bằng Rust cho dự báo và phát hiện bất thường, với bảng tổng hợp theo tháng được cache để màn hình mượt khi có trên 100.000 giao dịch. Đối soát số dư là chỉ báo chất lượng dữ liệu: mỗi tài khoản hiển thị trạng thái khớp hoặc lệch so với số dư trong tin nhắn gần nhất.

| Phân tích | Nội dung | Mức |
| --- | --- | --- |
| Dòng tiền | Thu trừ chi theo ngày, tuần, tháng, năm; so với kỳ trước | MVP |
| Theo danh mục và merchant | Top merchant, xu hướng tăng giảm | MVP |
| Theo nguồn | Thu theo lương, freelance, lãi, hoàn tiền; chi theo ví và kênh | V1 |
| Chi cố định và biến động | Tách khoản định kỳ khỏi khoản phát sinh; tỷ lệ tiết kiệm | V1 |
| Ngân sách | Thực tế so với kế hoạch, tốc độ đốt tiền, số ngày còn lại | V1 |
| Sankey | Nguồn thu → ví → danh mục chi | V2 |
| Dự báo | Từ giao dịch định kỳ và trung bình trượt theo mùa | V2 |
| Bất thường | Khoản chi lớn bất thường, phí tính hai lần, subscription tăng giá (z-score hoặc IQR, chưa cần ML) | V2 |
| Net worth | Tài sản trừ nợ theo thời gian | V2 |
| Báo cáo | Tuần và tháng tự động; xuất PDF, Excel | V2 |

## 8. Bảo mật và quyền riêng tư

Dữ liệu tài chính nằm trên thiết bị của bạn và chỉ rời thiết bị ở dạng mã hóa đầu cuối.

- **Mã hóa tại chỗ**: SQLCipher; khóa dẫn xuất bằng Argon2id từ cụm mật khẩu, lưu trong Keychain (iOS) và Credential Manager/DPAPI (Windows).
- **Mở khóa**: Windows Hello trên Windows, Face ID trên iPhone, tự khóa sau thời gian không dùng.
- **Sync và sao lưu**: mã hóa E2E bằng AEAD (ChaCha20-Poly1305 hoặc AES-GCM); kênh lưu trữ không đọc được nội dung.
- **Quyền tối thiểu**: chỉ xử lý tin từ danh sách sender ngân hàng đã chọn; Shortcuts truyền đúng nội dung tin cần parse.
- **Khóa API bên thứ ba**: lưu trong Keychain/Credential Manager, không lưu trong DB hay log.
- **Log**: không ghi số tiền, số tài khoản, nội dung giao dịch; che số tài khoản trong giao diện.
- **Không scrape**: không bao giờ lưu hay dùng tài khoản internet banking.
- **Chuỗi cung ứng**: `cargo audit` và `cargo deny` trong CI, khóa phiên bản phụ thuộc.
- **Khôi phục**: sao lưu mã hóa định kỳ; mất cụm mật khẩu thì không khôi phục được dữ liệu, app phải nói rõ điều này khi thiết lập.

## 9. Kiểm thử và chất lượng

- Unit test cho `domain`; property test (`proptest`) cho các bất biến ở mục 4.
- Snapshot test (`insta`) cho từng mẫu tin nhắn, email, sao kê của mỗi ngân hàng, xây từ ít nhất 20 đến 30 tin thật đã che thông tin của mỗi nguồn.
- Bộ dữ liệu giả 100.000+ giao dịch để benchmark truy vấn phân tích.
- Test sync: mô phỏng hai thiết bị (Windows và CLI), áp thao tác theo thứ tự ngẫu nhiên, kiểm tra hội tụ; thêm kịch bản mất mạng giữa chừng và phiên bản lệch nhau.
- Test đồng thời app và App Intent cùng ghi DB (từ Giai đoạn 4).
- CI: `cargo fmt`, `clippy -D warnings`, `cargo test`, `cargo audit`, `cargo deny`; build iOS bằng runner macOS.
- Dogfooding: tự dùng sản phẩm hằng ngày ở cuối mỗi giai đoạn.

## 10. Lộ trình

Ước lượng giả định một người làm bán thời gian, khoảng 10 đến 15 giờ mỗi tuần; hãy chỉnh theo thực tế.

| Giai đoạn | Nội dung | Ước lượng | Xong khi |
| --- | --- | --- | --- |
| 0. Spike | Kiểm chứng ingest iOS (Shortcuts với SMS và Wallet); thử App Intent mở SQLCipher khi máy khóa; thu tin mẫu; quyết định có Mac | 1-2 tuần | Có bảng kết quả từng nguồn và quyết định rẽ nhánh bằng văn bản |
| 1. Lõi + CLI | `domain`, `storage`, migration sync-ready, parser TOML, parser email MB, nhập sao kê Techcombank/ACB, dedup, hàng chờ, spike đánh giá thư viện sync, tài liệu quy tắc hòa giải | 4-6 tuần | Import được sao kê thật của bạn; property test và snapshot test xanh; chốt phương án sync |
| 2. Windows MVP | Tauri: tài khoản, giao dịch, danh mục, hàng chờ duyệt, dashboard, CSV/Excel, quét email MB (IMAP), Windows Hello | 4-6 tuần | Bạn dùng hằng ngày thay nhập tay ít nhất 2 tuần |
| 3. Sync một kênh | Op-log, mã hóa E2E, kênh S3/WebDAV, versioning, test hội tụ giữa Windows và CLI | 4-6 tuần | Test hai thiết bị với thứ tự ngẫu nhiên hội tụ; mất mạng giữa chừng không hỏng dữ liệu |
| 4. iOS tối giản (cần Mac) | UniFFI, SwiftUI, App Intent nhận SMS/Wallet, duyệt hàng chờ, Face ID | 6-8 tuần | Giao dịch từ SMS thật xuất hiện trên Windows qua sync, không nhập tay |
| 5. V1 còn lại | Ngân sách, định kỳ, mục tiêu, nợ cá nhân, đa tiền tệ, đối soát số dư, sao lưu | 6-8 tuần | Đối soát số dư báo lệch đúng khi cố tình xóa một giao dịch thử |
| 6. V2 | Phân tích nâng cao, widget, Share Extension, OCR, báo cáo PDF | Tùy chọn | Theo nhu cầu thực tế |
| Ngoài lộ trình | Hóa đơn, công nợ, VietQR (Phụ lục A) | Dự án riêng | Chỉ khi có nhu cầu thật |

### Cổng quyết định cuối Giai đoạn 0

**Kết quả hiện tại: chưa có Mac.** Lộ trình dừng ở Giai đoạn 3 (Windows, CLI, sync). Ingest dựa vào email MB, sao kê Techcombank/ACB và nhập lịch sử MoMo ở Windows. Giai đoạn 4 chỉ bắt đầu khi có Mac, và các thử nghiệm iOS của Giai đoạn 0 (App Intent mở SQLCipher khi máy khóa, Shortcuts không cần xác nhận) hoãn tới lúc đó.

**Về ingest iOS:**

- Automation chạy ổn không cần xác nhận: iOS là kênh ingest chính, đi theo lộ trình trên.
- Không chạy hoặc luôn hỏi xác nhận: ingest chuyển sang Windows (sao kê, email, dịch vụ trung gian); iOS chỉ còn nhập nhanh bằng App Intent. Lõi vẫn dùng được nhưng ưu tiên sản phẩm đổi.

**Về Mac:**

- Có Mac (mượn, thuê hoặc mua): theo lộ trình đầy đủ.
- Chưa có Mac: dừng ở Giai đoạn 3 (Windows + CLI + sync); Giai đoạn 4 chỉ bắt đầu khi có Mac. Build iOS qua CI macOS là được, nhưng debug App Intents bằng CI gần như không khả thi.

### Chi phí và điều kiện cần ghi nhận

- Tài khoản Apple Developer 99 USD mỗi năm để dùng lâu dài; chứng chỉ miễn phí hết hạn sau 7 ngày.
- Kho đồng bộ S3/WebDAV (phần lớn có gói miễn phí đủ cho dữ liệu text mã hóa).

### Nguyên tắc vận hành

Mỗi giai đoạn kết thúc bằng việc bạn tự dùng sản phẩm. Nếu một giai đoạn vượt 1,5 lần ước lượng, dừng lại cắt phạm vi thay vì kéo dài.

## 11. Rủi ro chính

| Rủi ro | Hệ quả | Giảm thiểu |
| --- | --- | --- |
| Giả thuyết ingest iOS sai (Shortcuts không chạy tự động hoặc hỏi xác nhận) | Mất tính năng realtime | Giai đoạn 0 bắt buộc; nhánh B ingest qua Windows; App Intent và nhập nhanh |
| Ngân hàng đổi định dạng tin nhắn | Parse hỏng, thiếu giao dịch | Template khai báo, lưu `raw_events`, parse một phần, theo dõi tỷ lệ lỗi, đối soát số dư |
| Ngân hàng chuyển từ SMS sang push | iOS không bắt được | Sao kê ở Windows, email, dịch vụ trung gian |
| Trùng hoặc mất giao dịch | Số dư sai | Dedup nhiều lớp ưu tiên không mất, cờ nghi trùng, đối soát số dư, hàng chờ duyệt |
| Sync tốn công hơn dự kiến | Trễ lộ trình | Một kênh, đánh giá thư viện có sẵn, test bằng Windows + CLI |
| Phiên bản schema hoặc op-log lệch giữa thiết bị | Hỏng dữ liệu | `schema_version`, `oplog_format_version`, dừng sync khi gặp bản lạ |
| Khóa DB giữa app và App Intent | Hỏng hoặc mất dữ liệu | App Group, WAL, giao dịch ngắn, test đồng thời, thử sớm ở Giai đoạn 0 |
| Không có Mac | Không debug được App Intents | Cổng quyết định cuối Giai đoạn 0; lộ trình chạy được không cần iOS |
| Phạm vi quá rộng | Không bao giờ xong | Đã cắt hóa đơn; tiêu chí xong từng giai đoạn; quy tắc 1,5 lần ước lượng |

## 12. Việc cần làm ngay (Giai đoạn 0)

Các quyết định đã chốt:

| Mục | Quyết định |
| --- | --- |
| Mac | Không có; dừng ở Giai đoạn 3 cho tới khi có |
| Kho đồng bộ | S3-compatible |
| Tên app và workspace | Xu, cấu trúc ở mục 3 |
| Apple Pay, VNPay | Ghi về tài khoản của thẻ chính, không tạo tài khoản riêng |
| MoMo | Nhập lịch sử theo lô ở Windows |

Việc cần làm tiếp:

1. Thu 20-30 email MB đã che thông tin và xem có kèm số dư sau giao dịch không.
2. Xuất sao kê Techcombank và ACB, lưu file mẫu đã che số tài khoản.
3. Hỏi Techcombank và ACB có bật được thông báo qua email hoặc SMS không, và phí bao nhiêu.
4. Xuất thử lịch sử MoMo, lưu file mẫu.
5. Lập bảng ánh xạ thẻ trong Wallet và VNPay sang tài khoản ngân hàng gốc.
6. Kiểm tra trùng tên Xu trên App Store và crates.io, rồi tạo workspace Cargo.
7. Tạo bucket S3-compatible để thử ở Giai đoạn 3.
8. Ghi lại các kết quả trên vào `docs/` và xem lại quyết định về Mac khi có điều kiện.

## Phụ lục A. Dự án tiếp theo: hóa đơn và công nợ

Không nằm trong lộ trình hiện tại. Chỉ bắt đầu khi lõi đã ổn định và có nhu cầu thật từ người dùng. Vì mọi bảng đã có `ledger_id`, module này thêm vào bằng migration mới mà không đổi kiến trúc.

- **Bảng bổ sung**: `invoices`, `invoice_lines`, `payment_allocations`; mở rộng `contacts` với mã số thuế, điện thoại, email, loại (khách, nhà cung cấp, cả hai).
- **Nguyên tắc**: công nợ là sổ dồn tích, tách khỏi sổ tiền mặt. Xuất hóa đơn tạo khoản phải thu chứ chưa phải tiền thu; khi tiền về thì ghi giao dịch thật và phân bổ vào hóa đơn qua `payment_allocations`, nên một khoản thanh toán có thể trả nhiều hóa đơn và một hóa đơn có thể trả nhiều lần.
- **Vòng đời hóa đơn**: nháp → đã gửi → trả một phần → đã thanh toán, hoặc quá hạn, hoặc hủy.
- **Tính năng**: danh bạ, báo giá, phiếu thu/chi, PDF kèm VietQR, tự khớp thanh toán (đề xuất, chờ người dùng xác nhận), báo cáo tuổi nợ 0-30, 31-60, trên 60 ngày, nhắc nợ, đưa khoản phải thu/phải trả vào dự báo.
- **Bất biến thêm**: tổng phân bổ của một hóa đơn không vượt tổng hóa đơn.
- **Lưu ý pháp lý**: hóa đơn điện tử hợp lệ theo quy định thuế Việt Nam phải phát hành qua nhà cung cấp được cấp phép và kết nối cơ quan thuế. Module này chỉ là sổ quản trị nội bộ, phải gắn nhãn "nội bộ". Quy định thay đổi, nên kiểm tra bản hiện hành hoặc hỏi kế toán trước khi dùng cho nghiệp vụ thuế thật.
