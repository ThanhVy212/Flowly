# Phase 0 — Kết luận khả thi (go / no-go)

Ngày: 2026-12-13. Phạm vi: plan-v3, giai đoạn 0 + phần lõi giai đoạn 1.

## 1. Kết luận

| Hạng mục | Kết luận | Căn cứ |
| --- | --- | --- |
| Lõi dữ liệu trên Windows | **GO** | 65 test xanh; CLI chạy end-to-end |
| SQLCipher trên máy này | **GO (GNU)**, **GO sau khi cài MSVC** | đã mở DB mã hóa, `cipher_version = 4.21.0 community` |
| Backup/restore | **GO** | roundtrip test + restore thật vào DB mới, số dư khớp manifest |
| Parser ngân hàng thật | **NO-GO (chưa đủ dữ liệu)** | chưa có mẫu thật; mọi template là giả thuyết |
| Email/IMAP | **NO-GO (chưa làm)** | mới có engine template, chưa có client IMAP/OAuth |
| UI Tauri | **NO-GO (chưa làm)** | chưa chọn frontend, chưa cài WebView2/MSVC |
| Sync / iOS | **NO-GO theo thiết kế** | chỉ một thiết bị; xem ADR 0002 |

Tóm tắt: **phần khó nhất về kỹ thuật (mã hóa, backup, dedup, schema) đã chạy
được trên đúng máy này.** Phần còn lại bị chặn bởi **dữ liệu thật** và **toolchain
UI**, không phải bởi kiến trúc.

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

## 3. Chưa chứng minh (và vì sao)

| Việc | Thiếu gì | Ảnh hưởng |
| --- | --- | --- |
| Parser MB/Techcombank/ACB đúng | 20–30 email + 1–2 file sao kê thật đã che | có thể nhập sai/không nhập được |
| MoMo | 1 file export thật + định dạng | chưa có parser |
| Excel/PDF sao kê | mẫu thật + thư viện | hiện chỉ CSV |
| IMAP/OAuth | tài khoản email + quyết định lưu token | chưa tự động lấy email |
| UI Tauri | MSVC Build Tools, WebView2, chọn frontend | chưa có giao diện |
| Build phát hành | MSVC + ký số (tùy chọn) | bản GNU chỉ để dev |
| Crash safety | test giả lập kill -9 | mới dựa trên transaction/WAL |
| `cargo audit`/CI | cấu hình CI | chưa quét lỗ hổng định kỳ |

## 4. Điều kiện để chuyển giai đoạn 2

### Bắt buộc (chặn tiến độ)

1. **Mẫu dữ liệu thật đã che** — theo `docs/phase-0-source-matrix.md` §3:
   - 20–30 email MB Bank (và Techcombank nếu dùng),
   - 1 file sao kê CSV mỗi ngân hàng (hoặc xác nhận chỉ dùng email),
   - 1 file export MoMo nếu muốn nhập ví,
   - bảng map thẻ/tài khoản: thẻ nào trừ vào tài khoản nào.
2. **Chốt frontend**: SvelteKit (plan-v3 đề xuất) hay React.
3. **Cài Visual Studio Build Tools 2022** + workload "Desktop development with
   C++" + WebView2 Runtime (cần quyền admin) để build phát hành.

### Nên có

4. Tên ứng dụng/namespace nếu muốn publish (`xu` đã bị chiếm trên crates.io).
5. Quyết định recovery key cho backup (hiện chỉ mật khẩu).
6. Có ổ/USB hoặc thư mục cloud để đặt backup định kỳ.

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
2. Cài MSVC + WebView2 → build `xu-cli` bản SQLCipher bằng MSVC.
3. Chốt frontend → dựng `apps/windows` (Tauri 2) với 4 màn hình: dashboard,
   nhập tay, duyệt pending, import.
4. IMAP chỉ đọc theo allowlist sender, token trong Credential Manager.
5. Excel/PDF, MoMo, ngân sách, định kỳ (giai đoạn 3).

## Phụ lục — môi trường đã kiểm chứng

```
Windows (win32 x64)
Rust 1.100.1 — stable-x86_64-pc-windows-gnu
Node 24.18.0 / npm 12.0.2
mingw-w64 gcc 13.1.0
MSYS2 tại C:\msys64 (perl có ExtUtils::MakeMaker)
Strawberry Perl (gmake + DLL)
SQLCipher 4.21.0 community (qua rusqlite bundled-sqlcipher-vendored-openssl)
```

Lệnh build đã dùng:

```powershell
$env:PERL5LIB=""
$env:Path="C:\msys64\usr\bin;C:\Strawberry\c\bin;$env:USERPROFILE\.cargo\bin;C:\mingw64\bin;$env:TEMP\xubin;$env:Path"
cargo +stable-x86_64-pc-windows-gnu build -p xu-cli
```

Đây là đường **tạm** cho máy chưa có MSVC. Đường chuẩn vẫn là MSVC; xem
[ADR 0001](adr/0001-windows-first.md).
