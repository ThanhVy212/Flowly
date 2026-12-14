# Phase 0 — Kết luận khả thi (go / no-go)

Ngày: 2026-12-13 (cập nhật 2026-12-14: thêm khung UI Tauri 2 chạy thật bằng GNU).
Phạm vi: plan-v3, giai đoạn 0 + phần lõi giai đoạn 1.

## 1. Kết luận

| Hạng mục | Kết luận | Căn cứ |
| --- | --- | --- |
| Lõi dữ liệu trên Windows | **GO** | 65 test xanh; CLI chạy end-to-end |
| SQLCipher trên máy này | **GO (GNU)**, **GO sau khi cài MSVC** | đã mở DB mã hóa, `cipher_version = 4.21.0 community` |
| Backup/restore | **GO** | roundtrip test + restore thật vào DB mới, số dư khớp manifest |
| Parser ngân hàng thật | **NO-GO (chưa đủ dữ liệu)** | chưa có mẫu thật; mọi template là giả thuyết |
| Email/IMAP | **NO-GO (chưa làm)** | mới có engine template, chưa có client IMAP/OAuth |
| UI Tauri | **GO cho khung UI (GNU)** | đã chạy thật: DB mã hóa, tạo tài khoản, nhập + duyệt giao dịch qua giao diện |
| Sync / iOS | **NO-GO theo thiết kế** | chỉ một thiết bị; xem ADR 0002 |

Tóm tắt: **phần khó nhất về kỹ thuật (mã hóa, backup, dedup, schema) đã chạy
được trên đúng máy này**, và khung UI Tauri cũng đã chạy được bằng GNU. Phần còn
lại bị chặn bởi **dữ liệu thật** (parser) và **MSVC** (bản phát hành), không phải
bởi kiến trúc.

## 2. Đã chứng minh (có thể kiểm tra lại)

### 2.1 Test tự động — 65 test

| Crate | Nội dung | Số test |
| --- | --- | --- |
| `xu-domain` | Money, HLC, dedup rules, parse ngày/giờ | 24 |
| `xu-storage` | schema/migration, CRUD, op-log, import, dedup, transfer, merge, checkpoint | 12 |
| `xu-ingest` | số tiền VN, CSV debit/credit + signed + skip_rows, cp1258, template email | 13 |
| `xu-categorize` | bỏ dấu, chuẩn hóa merchant, luật ưu tiên | 6 |
| `xu-analytics` | số dư, dòng tiền, top, theo tháng, checkpoint drift | 6 |
| `xu-backup` | roundtrip, sai mật khẩu, sửa file, backup cũ | 4 |

Chạy lại:

```powershell
cargo test -p xu-domain
cargo test -p xu-storage --no-default-features --features plain
cargo test -p xu-ingest --features plain
cargo test -p xu-categorize
cargo test -p xu-analytics --features plain
cargo test -p xu-backup --features plain
```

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

- `apps/windows`: SvelteKit 2 + Svelte 5, `adapter-static`; 4 màn hình (Tổng
  quan, Nhập tay, Chờ duyệt, Nhập sao kê) + panel backup. Backend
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
  thật ở cả 4 màn hình × 2 theme; theme lưu qua lần khởi động lại; thanh tiêu đề
  native đổi màu theo (quyền `core:window:allow-set-theme`).
- **Chưa test**: hộp thoại chọn file/lưu file của Windows (đã nhập đường dẫn
  thẳng vào ô để test); bấm thử bằng tay sẽ kiểm tra nốt phần này.
- **Chưa làm**: build release/NSIS, icon thật, DPAPI cho khóa.

## 3. Chưa chứng minh (và vì sao)

| Việc | Thiếu gì | Ảnh hưởng |
| --- | --- | --- |
| Parser MB/Techcombank/ACB đúng | 20–30 email + 1–2 file sao kê thật đã che | có thể nhập sai/không nhập được |
| MoMo | 1 file export thật + định dạng | chưa có parser |
| Excel/PDF sao kê | mẫu thật + thư viện | hiện chỉ CSV |
| IMAP/OAuth | tài khoản email + quyết định lưu token | chưa tự động lấy email |
| UI: hộp thoại chọn file | thao tác tay trên hộp thoại Windows | import/backup đã chạy khi nhập đường dẫn trực tiếp |
| Build phát hành | MSVC + ký số (tùy chọn) | bản GNU chỉ để dev; NSIS chưa chạy |
| Crash safety | test giả lập kill -9 | mới dựa trên transaction/WAL |
| `cargo audit`/CI | cấu hình CI | chưa quét lỗ hổng định kỳ |

## 4. Điều kiện để chuyển giai đoạn 2

### Bắt buộc (chặn tiến độ)

1. **Mẫu dữ liệu thật đã che** — theo `docs/phase-0-source-matrix.md` §3:
   - 20–30 email MB Bank (và Techcombank nếu dùng),
   - 1 file sao kê CSV mỗi ngân hàng (hoặc xác nhận chỉ dùng email),
   - 1 file export MoMo nếu muốn nhập ví,
   - bảng map thẻ/tài khoản: thẻ nào trừ vào tài khoản nào.
2. **Cài Visual Studio Build Tools 2022** + workload "Desktop development with
   C++" + WebView2 Runtime (cần quyền admin) để build phát hành bằng MSVC.

   Không còn chặn việc phát triển UI: frontend đã chốt SvelteKit và khung UI đã
   chạy bằng GNU (xem §2.4).

### Nên có

3. Tên ứng dụng/namespace nếu muốn publish (`xu` đã bị chiếm trên crates.io).
4. Quyết định recovery key cho backup (hiện chỉ mật khẩu).
5. Có ổ/USB hoặc thư mục cloud để đặt backup định kỳ.

## 5. Rủi ro còn lại

| Rủi ro | Mức | Giảm thiểu |
| --- | --- | --- |
| Định dạng email thật khác giả thuyết | cao | template TOML sửa được không cần build lại; dry-run trước |
| Khóa DB nằm cạnh DB | trung bình | DPAPI/Credential Manager ở giai đoạn 2 (đã ghi threat model) |
| Quên mật khẩu backup | trung bình | cảnh báo rõ; cân nhắc recovery key |
| Dedup bỏ sót/gộp sai | trung bình | pending + flag + unmerge; không tự xóa |
| Build MSVC lỗi môi trường | thấp | đã có đường GNU dự phòng để dev |
| UI làm chậm lõi | thấp | CLI và lõi tách rời, UI chỉ gọi crate |

## 6. Đề xuất thứ tự tiếp theo

1. Nhận mẫu → chỉnh `packs/vn/*` → đánh dấu `verified` cho từng nguồn.
2. Hoàn thiện UI trên khung đã có: bấm thử import sao kê + backup qua hộp thoại,
   icon thật, hiển thị danh mục/ngân sách.
3. Cài MSVC + WebView2 → build `xu-cli` và `xu-windows` bản release, đóng gói NSIS.
4. IMAP chỉ đọc theo allowlist sender, token trong Credential Manager.
5. Excel/PDF, MoMo, ngân sách, định kỳ (giai đoạn 3).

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
