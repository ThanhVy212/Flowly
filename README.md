# Xu — quản lý chi tiêu cá nhân (Windows-first)

Xu là ứng dụng quản lý chi tiêu cá nhân cho người dùng Việt Nam: nhập giao dịch
thủ công, nhập sao kê ngân hàng (CSV), đọc email/SMS giao dịch theo template,
chống trùng giữa các nguồn, báo cáo thu/chi và **backup mã hóa có kiểm thử
restore**. Kế hoạch gốc: [`plan-v3.md`](plan-v3.md).

Trạng thái hiện tại: **Giai đoạn 1 (lõi + CLI) đã chạy được**, Giai đoạn 0 mới
xong phần kỹ thuật. UI Tauri, IMAP, Excel/PDF và sync **chưa làm** (xem
[`docs/phase-0-go-no-go.md`](docs/phase-0-go-no-go.md)).

## Đã có gì

| Thành phần | Trạng thái |
| --- | --- |
| Schema P0 + migration + `op_log`/HLC | Xong (`docs/schema.sql`) |
| SQLCipher (khóa 32 byte), WAL, foreign keys | Xong; đã mở DB mã hóa thật (`cipher_version = 4.21.0`) trên máy này bằng toolchain GNU |
| Giao dịch: pending → confirm, sửa/xóa mềm, transfer, merge/unmerge | Xong, có test |
| Import CSV theo profile TOML + fingerprint chống trùng + undo batch | Xong, có test |
| Đọc email/SMS theo template TOML (full/partial/failed) | Xong engine, template còn **giả thuyết** |
| Dedup chéo nguồn (merge 1-1, ambiguous → flag) | Xong cho luồng email/SMS |
| Chuẩn hóa merchant + luật phân loại tiếng Việt | Xong, luật mặc định |
| Báo cáo: số dư, dòng tiền, top danh mục, theo tháng, lệch checkpoint | Xong |
| Backup `.xubk`: Argon2id + XChaCha20-Poly1305 + zstd, verify, restore | Xong, roundtrip test xanh |
| CLI `xu` | Xong (các lệnh dưới đây) |
| Tauri 2 + SvelteKit UI | Chưa |
| IMAP/OAuth, Excel, PDF, MoMo export | Chưa |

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

# 4. Nhập sao kê (xem trước, rồi nhập thật)
xu --db D:\xu\xu.db import statement acb.csv --account "MB Bank" `
  --profile packs\vn\statements\acb-csv.toml --dry-run
xu --db D:\xu\xu.db import statement acb.csv --account "MB Bank" `
  --profile packs\vn\statements\acb-csv.toml --confirm --categorize

# 5. Báo cáo
xu --db D:\xu\xu.db balance
xu --db D:\xu\xu.db report top --from 2026-12-01 --to 2026-12-31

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

## Cấu trúc

```
crates/
  xu-domain/      HLC, Money, transaction/account, dedup rules
  xu-storage/     SQLCipher, migrations, repositories, op_log
  xu-ingest/      template email/SMS, CSV statement, dedup orchestration
  xu-categorize/  merchant normalization + luật phân loại
  xu-analytics/   truy vấn tổng hợp
  xu-backup/      .xubk format, verify, restore
apps/cli/         lệnh `xu`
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
- [`docs/phase-0-source-matrix.md`](docs/phase-0-source-matrix.md) — nguồn dữ liệu & mẫu cần
- [`docs/phase-0-decision-log.md`](docs/phase-0-decision-log.md) — quyết định kỹ thuật
- [`docs/threat-model.md`](docs/threat-model.md)
- [`docs/backup-format.md`](docs/backup-format.md) — đặc tả `.xubk`
- [`packs/vn/README.md`](packs/vn/README.md) — cách viết template email/sao kê
- [`docs/adr/0001-windows-first.md`](docs/adr/0001-windows-first.md)
- [`docs/adr/0002-no-sync-until-second-device.md`](docs/adr/0002-no-sync-until-second-device.md)
- [`docs/phase-0-go-no-go.md`](docs/phase-0-go-no-go.md) — kết luận khả thi
