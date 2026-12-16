# Kế hoạch xây dựng Xu (v3)

Dec 12, 2026 · Bản sửa sau đánh giá v2

note: tên app là: Flowly và logo check file logo ![alt text](<Generated icon-1.svg>)(đưa file vào vị trí cần trong dự án).

## 0. Tóm tắt thay đổi so với v2

| Vấn đề ở v2                                                | Sửa trong v3                                                                       |
| ---------------------------------------------------------- | ---------------------------------------------------------------------------------- |
| Lộ trình làm sync khi chưa có thiết bị thứ hai             | **Windows-first**. Backup trước, sync chỉ khi có iPhone/Mac/PC thứ hai             |
| V1 Windows (ngân sách, mục tiêu, nợ, sao lưu) nằm sau iOS  | Đưa V1 Windows lên trước iOS; iOS là nhánh độc lập                                 |
| Ước lượng 4–6 tuần cho việc đã tăng phạm vi                | Ước lượng lại theo 2x; tổng Windows dùng được 5–7 tháng                            |
| Schema thiếu `op_log.seq`, tags, import batch, checkpoint… | Chốt schema P0 ở mục 3, có DDL                                                     |
| Dedup chéo nguồn chỉ là quy tắc mơ hồ                      | Thuật toán ghép một-một, ưu tiên trường, unmerge, test 2×2                         |
| Chưa chọn frontend stack                                   | Chốt SvelteKit + Tailwind + shadcn-svelte (hoặc React + Mantine nếu đã quen)       |
| Nguồn dữ liệu được ghi "đã xác nhận" khi chưa có mẫu       | Đổi thành **giả thuyết cần xác minh**; Giai đoạn 0 có checklist và ngưỡng go/no-go |
| Không có thiết kế backup                                   | Backup mã hóa + restore + test roundtrip là tiêu chí xong của Giai đoạn 2.5        |

**Kết luận của v3:** sản phẩm thực tế là **ứng dụng Windows quản lý chi tiêu cá nhân, nhập sao kê tải từ Internet Banking, OCR ảnh thông báo/hóa đơn, và nhập lịch sử MoMo**. Sync và iOS là giai đoạn sau, chỉ bắt đầu khi có thiết bị thứ hai hoặc có Mac.

---

## 1. Mục tiêu và phạm vi

### 1.1 Mục tiêu thực tế

Một app local-first trên Windows để:

1. Quản lý ví, giao dịch, danh mục, ngân sách, mục tiêu, nợ cá nhân.
2. Nhập giao dịch từ sao kê tải về và OCR ảnh thông báo/hóa đơn — **không đăng nhập ngân hàng trong app**.
3. Nhập sao kê Techcombank/ACB và lịch sử MoMo theo lô, có kiểm tra trùng và undo.
4. Đối soát số dư với sao kê.
5. Không mất dữ liệu: backup mã hóa, restore đã được test.

**Không phải mục tiêu trong 12 tháng đầu:** realtime mọi ngân hàng, đăng nhập/scrape ngân hàng, sync đa thiết bị, iOS, báo cáo PDF.

### 1.2 Nguyên tắc thiết kế

1. Tài khoản ngân hàng là nguồn sự thật. MoMo, VNPay, Apple Pay chỉ là kênh thanh toán, gắn vào giao dịch bằng `channel`.
2. Tiền là số nguyên đơn vị nhỏ nhất kèm mã tiền tệ. Không dùng số thực cho tiền.
3. Mọi dữ liệu thô được lưu nguyên bản để parse lại khi parser được sửa.
4. Giao dịch tự động vào hàng chờ duyệt trước; người dùng xác nhận nhanh.
5. Thiết kế schema sync-ready từ đầu, nhưng **không triển khai sync** cho đến khi có thiết bị thứ hai.
6. Không thu thập mật khẩu internet banking, không scrape ngân hàng.
7. Kiểm chứng giả thuyết rủi ro nhất trước khi đầu tư xây dựng.
8. Thà trùng giao dịch (người dùng duyệt) còn hơn mất giao dịch.
9. Backup trước, sync sau. Export CSV không phải backup.
10. Ước lượng theo 2x; vượt 1,5x thì cắt phạm vi, không kéo dài.

### 1.3 Phạm vi

| Mức        | Nhóm           | Tính năng                                                |
| ---------- | -------------- | -------------------------------------------------------- |
| MVP        | Tài khoản      | Tiền mặt, ngân hàng, ví điện tử, thẻ tín dụng, tiết kiệm |
| MVP        | Giao dịch      | Thu, chi, chuyển khoản nội bộ, ghi chú, tag              |
| MVP        | Danh mục       | Phân cấp, mặc định Việt Nam, tự thêm                     |
| MVP        | Nhập dữ liệu   | Nhập tay, import sao kê CSV/Excel, import lịch sử MoMo   |
| MVP        | Hàng chờ duyệt | Xác nhận hàng loạt, sửa danh mục, cờ nghi trùng          |
| MVP        | Truy vấn       | Tìm kiếm, lọc, sửa hàng loạt                             |
| MVP        | Tổng quan      | Số dư, thu/chi tháng, top danh mục, độ phủ nguồn         |
| MVP        | Bảo mật        | SQLCipher, Windows Hello, xuất CSV/Excel                 |
| MVP        | Backup         | Backup mã hóa, verify, restore                           |
| V1 Windows | Ngân sách      | Theo danh mục/tháng, cảnh báo 80%/100%                   |
| V1 Windows | Định kỳ        | Tiền nhà, subscription, lương; phát hiện khoản lặp       |
| V1 Windows | Mục tiêu       | Quỹ tiết kiệm có tiến độ, hạn                            |
| V1 Windows | Nợ cá nhân     | Vay, cho vay, trả một phần                               |
| V1 Windows | Đa tiền tệ     | Tỷ giá theo ngày giao dịch                               |
| V1 Windows | Đối soát       | Checkpoint số dư, cảnh báo lệch                          |
| Sau này    | Sync           | Khi có thiết bị thứ hai                                  |
| Sau này    | iOS            | Khi có Mac                                               |
| V2         | Nâng cao       | Sankey, dự báo, bất thường, widget, OCR, PDF             |

**Ngoài phạm vi:** đa người dùng có phân quyền, server trung tâm, hóa đơn/công nợ (Phụ lục D), hóa đơn điện tử hợp lệ với cơ quan thuế, liên kết ngân hàng bằng tài khoản internet banking.

---

## 2. Quyết định nền tảng

| Hạng mục              | Quyết định                                                                   |
| --------------------- | ---------------------------------------------------------------------------- |
| Nền tảng chính        | **Windows 10/11**, Tauri 2 + WebView2                                        |
| Ngôn ngữ lõi          | Rust                                                                         |
| UI Windows            | Svelte 5 + SvelteKit (adapter-static) + Tailwind + shadcn-svelte; TypeScript |
| Phương án UI thay thế | React + Vite + Mantine nếu bạn đã quen React hơn Svelte                      |
| Lưu trữ               | SQLite + SQLCipher, WAL                                                      |
| Vị trí DB             | `%LOCALAPPDATA%\Xu\xu.db` — **không** đặt trong OneDrive                     |
| iOS                   | SwiftUI + UniFFI, chỉ khi có Mac                                             |
| Sync                  | S3-compatible, chỉ khi có thiết bị thứ hai                                   |
| Tên làm việc          | **Xu** (kiểm tra trùng App Store/crates.io trước khi cam kết)                |

### 2.1 Cấu trúc workspace

```text
xu/
├─ Cargo.toml                 (workspace)
├─ crates/
│  ├─ xu-domain/              kiểu nghiệp vụ, Money, luật thuần
│  ├─ xu-storage/             SQLCipher, migration, repository
│  ├─ xu-ingest/              RawEvent, parser, dedup, queue
│  ├─ xu-categorize/          luật, chuẩn hóa merchant
│  ├─ xu-analytics/           truy vấn tổng hợp
│  ├─ xu-backup/              backup/restore mã hóa
│  ├─ xu-sync/                op-log, HLC, E2E (tạo ở Giai đoạn 4)
│  └─ xu-ffi/                 UniFFI (tạo khi có Mac)
├─ packs/vn/
│  ├─ mbbank-email.toml
│  ├─ techcombank-statement.toml
│  ├─ acb-statement.toml
│  ├─ momo-export.toml
│  └─ tests/                  mẫu đã che + snapshot
├─ apps/
│  ├─ cli/                    thử lõi, backup, test sync
│  ├─ windows/                Tauri 2 + UI
│  └─ ios/                    SwiftUI (khi có Mac)
├─ docs/
│  ├─ phase-0-source-matrix.md
│  ├─ phase-0-decision-log.md
│  ├─ schema.md
│  ├─ threat-model.md
│  └─ adr/
└─ .github/workflows/
```

### 2.2 Thư viện chính

`serde`, `serde_json`, `uuid` (v7), `time`, `regex`, `toml`, `csv`, `encoding_rs`, `calamine`, `rust_xlsxwriter`, `rusqlite` (feature `bundled-sqlcipher-vendored-openssl`), `argon2`, `chacha20poly1305`, `zeroize`, `zstd`, `reqwest`, `tracing`, `thiserror`, `proptest`, `insta`, `imap`, `mail-parser`, `oauth2` (khi làm email OAuth), `pdf-extract` (chỉ khi cần PDF), `keyring` hoặc `windows` crate cho Credential Manager.

Không thêm thư viện mới nếu chưa có test và lý do rõ.

### 2.3 Frontend

- SvelteKit `adapter-static`, build ra static assets cho Tauri.
- Tailwind + shadcn-svelte; bảng dùng TanStack Table hoặc virtual list.
- TypeScript strict; Zod cho validate form.
- Không dùng SSR; mọi dữ liệu qua Tauri commands.
- i18n tiếng Việt trước, tiếng Anh sau.
- Keyboard-first cho hàng chờ duyệt: `j/k`, `Enter`, `x`, `e`.

### 2.4 Lưu trữ và khóa

- SQLCipher mở bằng `PRAGMA key` trước mọi truy vấn.
- `PRAGMA journal_mode=WAL`, `foreign_keys=ON`, `busy_timeout=5000`, `synchronous=NORMAL`.
- Khóa DB: 32 byte ngẫu nhiên, bọc bằng khóa dẫn xuất Argon2id từ cụm mật khẩu; lưu trong Windows Credential Manager/DPAPI.
- Windows Hello chỉ là cổng xác thực, không phải khóa mật mã. Ghi rõ trong threat model.
- Không lưu khóa trong DB, log, hay file cấu hình.
- Một instance app duy nhất (single-instance plugin) để tránh hai tiến trình ghi DB.

---

## 3. Mô hình dữ liệu

### 3.1 Quy ước

- ID là UUIDv7 sinh phía client. Không dùng số tự tăng.
- Mọi bảng nghiệp vụ có `ledger_id`, `created_at` (UTC), `updated_at` (HLC), `device_id`, `deleted_at` (HLC, NULL = còn sống).
- Bảng bất biến (`op_log`, `raw_events`, `fx_rates`) không có `updated_at`/`deleted_at`; riêng trạng thái parse nằm ở bảng `raw_event_parse_state`.
- HLC dạng chuỗi sắp xếp được: `YYYY-MM-DDTHH:MM:SS.ffffffZ-CCCC-<device_id>`.
- `occurred_at` lưu UTC; `occurred_date` lưu ngày lịch địa phương `YYYY-MM-DD` cho giao dịch chỉ có ngày.
- Tiền = `amount_minor` (INTEGER) + `currency`. VND 0 chữ số thập phân, USD 2.
- Tỷ giá lưu dạng phân số `rate_num / rate_den`, không dùng REAL.
- Mọi thay đổi ghi `op_log` append-only trong cùng transaction với cập nhật trạng thái hiện tại.
- `op_log.payload` là **JSON patch theo trường** cho `patch`, full entity cho `create`, rỗng cho `delete`.

### 3.2 Schema P0

> Đây là schema chốt trước khi viết migration đầu tiên. File DDL đầy đủ sẽ nằm ở `docs/schema.sql`; dưới đây là phần cốt lõi.

```sql
PRAGMA foreign_keys = ON;
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA busy_timeout = 5000;

CREATE TABLE app_meta (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

CREATE TABLE schema_migrations (
  version INTEGER PRIMARY KEY,
  applied_at TEXT NOT NULL
);

CREATE TABLE ledgers (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  base_currency TEXT NOT NULL,
  kind TEXT NOT NULL DEFAULT 'personal',
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE accounts (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  name TEXT NOT NULL,
  type TEXT NOT NULL CHECK (type IN ('cash','bank','ewallet','credit_card','savings')),
  currency TEXT NOT NULL,
  opening_balance_minor INTEGER NOT NULL DEFAULT 0,
  opening_date TEXT NOT NULL,
  institution TEXT,
  last4 TEXT,
  is_archived INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE categories (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  parent_id TEXT REFERENCES categories(id),
  name TEXT NOT NULL,
  kind TEXT NOT NULL CHECK (kind IN ('income','expense')),
  sort_order INTEGER NOT NULL DEFAULT 0,
  icon TEXT,
  color TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE tags (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  name TEXT NOT NULL,
  color TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE merchants (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  name TEXT NOT NULL,
  normalized_name TEXT NOT NULL,
  default_category_id TEXT REFERENCES categories(id),
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE merchant_aliases (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  merchant_id TEXT NOT NULL REFERENCES merchants(id),
  alias TEXT NOT NULL,
  normalized_alias TEXT NOT NULL,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE contacts (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  name TEXT NOT NULL,
  note TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE payment_instruments (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  account_id TEXT NOT NULL REFERENCES accounts(id),
  kind TEXT NOT NULL CHECK (kind IN ('apple_pay','vnpay','momo','card','bank_app','other')),
  label TEXT NOT NULL,
  institution TEXT,
  last4 TEXT,
  network TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE import_profiles (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  bank TEXT NOT NULL,
  format TEXT NOT NULL,
  column_map_json TEXT NOT NULL,
  date_format TEXT,
  amount_convention TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE import_batches (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  account_id TEXT REFERENCES accounts(id),
  source TEXT NOT NULL,
  file_name TEXT,
  file_hash TEXT NOT NULL,
  profile_id TEXT REFERENCES import_profiles(id),
  imported_at TEXT NOT NULL,
  row_count INTEGER NOT NULL DEFAULT 0,
  status TEXT NOT NULL CHECK (status IN ('preview','committed','failed','undone')),
  error TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE raw_events (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  source TEXT NOT NULL,
  sender TEXT,
  external_id TEXT,
  content_hash TEXT NOT NULL,
  payload TEXT NOT NULL,
  received_at TEXT NOT NULL,
  parser_id TEXT,
  import_batch_id TEXT REFERENCES import_batches(id),
  created_at TEXT NOT NULL,
  device_id TEXT NOT NULL
);

CREATE TABLE raw_event_parse_state (
  raw_event_id TEXT PRIMARY KEY REFERENCES raw_events(id),
  parse_status TEXT NOT NULL CHECK (parse_status IN ('full','partial','failed','skipped')),
  parser_id TEXT,
  parser_version TEXT,
  error TEXT,
  parsed_at TEXT,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL
);

CREATE TABLE account_source_profiles (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  account_id TEXT NOT NULL REFERENCES accounts(id),
  source TEXT NOT NULL,
  mode TEXT NOT NULL CHECK (mode IN ('realtime','batch','manual','none')),
  sender TEXT,
  coverage TEXT NOT NULL DEFAULT 'unknown' CHECK (coverage IN ('full','partial','unknown')),
  last_sync_at TEXT,
  config_json TEXT NOT NULL DEFAULT '{}',
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE balance_checkpoints (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  account_id TEXT NOT NULL REFERENCES accounts(id),
  as_of TEXT NOT NULL,
  balance_minor INTEGER NOT NULL,
  currency TEXT NOT NULL,
  source TEXT NOT NULL,
  statement_import_id TEXT REFERENCES import_batches(id),
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE rules (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  name TEXT NOT NULL,
  matcher_json TEXT NOT NULL,
  category_id TEXT NOT NULL REFERENCES categories(id),
  priority INTEGER NOT NULL DEFAULT 100,
  enabled INTEGER NOT NULL DEFAULT 1,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE budgets (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  category_id TEXT REFERENCES categories(id),
  period TEXT NOT NULL CHECK (period IN ('weekly','monthly','yearly')),
  start_date TEXT NOT NULL,
  limit_minor INTEGER NOT NULL,
  currency TEXT NOT NULL,
  rollover INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE recurring (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  name TEXT NOT NULL,
  account_id TEXT NOT NULL REFERENCES accounts(id),
  category_id TEXT REFERENCES categories(id),
  amount_minor INTEGER NOT NULL,
  currency TEXT NOT NULL,
  rrule TEXT NOT NULL,
  next_due TEXT NOT NULL,
  status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active','paused','ended')),
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE goals (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  name TEXT NOT NULL,
  target_minor INTEGER NOT NULL,
  currency TEXT NOT NULL,
  deadline TEXT,
  account_id TEXT REFERENCES accounts(id),
  status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active','done','paused')),
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE debts (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  contact_id TEXT REFERENCES contacts(id),
  direction TEXT NOT NULL CHECK (direction IN ('lend','borrow')),
  principal_minor INTEGER NOT NULL,
  currency TEXT NOT NULL,
  due_date TEXT,
  status TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open','partial','settled','written_off')),
  note TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE transfer_groups (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  from_transaction_id TEXT,
  to_transaction_id TEXT,
  rate_num INTEGER,
  rate_den INTEGER,
  status TEXT NOT NULL DEFAULT 'proposed' CHECK (status IN ('proposed','confirmed','broken')),
  confidence REAL,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE transactions (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  account_id TEXT NOT NULL REFERENCES accounts(id),
  amount_minor INTEGER NOT NULL,
  currency TEXT NOT NULL,
  occurred_at TEXT NOT NULL,
  occurred_date TEXT NOT NULL,
  category_id TEXT REFERENCES categories(id),
  merchant_id TEXT REFERENCES merchants(id),
  note TEXT,
  status TEXT NOT NULL CHECK (status IN ('pending','confirmed')),
  source TEXT NOT NULL CHECK (source IN ('manual','sms','email','wallet','api','import','ocr')),
  sources_json TEXT NOT NULL DEFAULT '[]',
  channel TEXT CHECK (channel IN ('bank','momo','vnpay','apple_pay','qr','pos','cash','card','other')),
  external_ref TEXT,
  balance_after_minor INTEGER,
  transfer_group_id TEXT REFERENCES transfer_groups(id),
  suspected_duplicate_of TEXT REFERENCES transactions(id),
  merged_into_id TEXT REFERENCES transactions(id),
  raw_event_id TEXT REFERENCES raw_events(id),
  import_batch_id TEXT REFERENCES import_batches(id),
  payment_instrument_id TEXT REFERENCES payment_instruments(id),
  goal_id TEXT REFERENCES goals(id),
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE transaction_tags (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  transaction_id TEXT NOT NULL REFERENCES transactions(id),
  tag_id TEXT NOT NULL REFERENCES tags(id),
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE debt_payments (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  debt_id TEXT NOT NULL REFERENCES debts(id),
  transaction_id TEXT REFERENCES transactions(id),
  amount_minor INTEGER NOT NULL,
  currency TEXT NOT NULL,
  paid_at TEXT NOT NULL,
  note TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE attachments (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  transaction_id TEXT NOT NULL REFERENCES transactions(id),
  blob_ref TEXT NOT NULL,
  kind TEXT NOT NULL,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE fx_rates (
  date TEXT NOT NULL,
  base TEXT NOT NULL,
  quote TEXT NOT NULL,
  rate_num INTEGER NOT NULL,
  rate_den INTEGER NOT NULL,
  source TEXT NOT NULL,
  fetched_at TEXT NOT NULL,
  PRIMARY KEY (date, base, quote, source)
);

CREATE TABLE op_log (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL,
  device_id TEXT NOT NULL,
  seq INTEGER NOT NULL,
  hlc TEXT NOT NULL,
  schema_version INTEGER NOT NULL,
  oplog_format_version INTEGER NOT NULL,
  entity TEXT NOT NULL,
  entity_id TEXT NOT NULL,
  op TEXT NOT NULL CHECK (op IN (
    'create','patch','delete','restore','merge','unmerge',
    'transfer_link','transfer_unlink'
  )),
  payload TEXT NOT NULL,
  created_at TEXT NOT NULL
);
```

### 3.3 Index và tìm kiếm

```sql
CREATE UNIQUE INDEX ux_op_log_device_seq ON op_log(device_id, seq);
CREATE INDEX ix_op_log_ledger_hlc ON op_log(ledger_id, hlc);
CREATE INDEX ix_op_log_entity ON op_log(entity, entity_id, hlc);

CREATE UNIQUE INDEX ux_transactions_external
  ON transactions(account_id, external_ref)
  WHERE external_ref IS NOT NULL AND deleted_at IS NULL;

CREATE INDEX ix_transactions_ledger_date ON transactions(ledger_id, occurred_date, occurred_at);
CREATE INDEX ix_transactions_account_date ON transactions(account_id, occurred_date, occurred_at);
CREATE INDEX ix_transactions_category_date ON transactions(category_id, occurred_date);
CREATE INDEX ix_transactions_status ON transactions(status);
CREATE INDEX ix_transactions_transfer ON transactions(transfer_group_id);
CREATE INDEX ix_transactions_dup ON transactions(suspected_duplicate_of);
CREATE INDEX ix_transactions_import ON transactions(import_batch_id);
CREATE INDEX ix_transactions_merchant ON transactions(merchant_id, occurred_date);
CREATE INDEX ix_transactions_goal ON transactions(goal_id);
CREATE INDEX ix_transactions_raw_event ON transactions(raw_event_id);

CREATE UNIQUE INDEX ux_raw_events_external ON raw_events(source, external_id)
  WHERE external_id IS NOT NULL;
CREATE UNIQUE INDEX ux_raw_events_hash ON raw_events(source, content_hash)
  WHERE external_id IS NULL;

CREATE UNIQUE INDEX ux_tags_ledger_name ON tags(ledger_id, name) WHERE deleted_at IS NULL;
CREATE UNIQUE INDEX ux_transaction_tags ON transaction_tags(transaction_id, tag_id) WHERE deleted_at IS NULL;
CREATE UNIQUE INDEX ux_account_source ON account_source_profiles(account_id, source) WHERE deleted_at IS NULL;
CREATE UNIQUE INDEX ux_balance_checkpoints ON balance_checkpoints(account_id, as_of, source) WHERE deleted_at IS NULL;
CREATE INDEX ix_import_batches_hash ON import_batches(account_id, file_hash);
CREATE INDEX ix_merchants_normalized ON merchants(ledger_id, normalized_name);
CREATE INDEX ix_category_parent ON categories(ledger_id, parent_id);
CREATE INDEX ix_budgets_category ON budgets(ledger_id, category_id, start_date);
CREATE INDEX ix_recurring_due ON recurring(ledger_id, next_due);
CREATE INDEX ix_debts_due ON debts(ledger_id, due_date);
```

**Tìm kiếm:** dùng FTS5 với `unicode61 remove_diacritics 2` để tìm tiếng Việt không dấu. Phải test FTS5 hoạt động với bản SQLCipher đã chọn trước khi cam kết. Nếu không, fallback `LIKE` + cột `search_text` chuẩn hóa.

### 3.4 Quy tắc nghiệp vụ

**Số dư tài khoản**

```text
balance = opening_balance_minor
        + sum(amount_minor)
          của giao dịch status = confirmed, deleted_at IS NULL
```

- Giao dịch `pending` hiển thị riêng, không tính vào số dư.
- Thẻ tín dụng: `amount_minor` âm khi chi; số dư có thể âm. Khi import sao kê thẻ, đổi dấu "số tiền phải trả" sang số dư tài khoản.
- Số dư đầu kỳ tính tại `accounts.opening_date`.

**Chuyển khoản nội bộ**

- Hai vế: một âm, một dương; cùng tiền tệ thì tổng bằng 0.
- Khác tiền tệ: mỗi vế giữ số tiền thực tế; `transfer_groups.rate_num/rate_den` lưu tỷ giá thực.
- Cả hai vế bị loại khỏi thu/chi.
- Sửa/xóa một vế: đánh dấu nhóm `broken`, cảnh báo, không tự sửa vế còn lại.
- Nhóm `proposed` do app gợi ý; người dùng xác nhận thành `confirmed`.

**Trạng thái**

- `pending`: mới ingest/import, chưa duyệt.
- `confirmed`: đã duyệt, tính vào số dư.
- Tự xác nhận chỉ bật cho `account_source_profile` đã đủ tin cậy và có toggle rõ ràng.

**Mục tiêu**

- Không lưu `current_minor` cộng dồn.
- Tiến độ = tổng giao dịch `confirmed` có `goal_id`, hoặc số dư tài khoản liên kết nếu mục tiêu là quỹ tiết kiệm.

### 3.5 Dedup

Thứ tự và quy tắc:

1. **Idempotency cùng nguồn**
   - Cùng `source` + `external_id` (Message-ID, mã giao dịch) → bỏ qua, không tạo raw event/giao dịch mới.
   - Không có `external_id`: dùng `content_hash`; trùng hash → bỏ qua.
2. **Trùng chắc chắn**
   - Cùng `account_id` + `external_ref` → gộp tự động; hợp `sources_json`.
3. **Dedup chéo nguồn**
   - Định nghĩa **nhóm nguồn** (`source_family`):
     - `wallet` = nguồn `wallet`.
     - `bank` = `sms`, `email`, `api`, `import`.
     - `manual` = `manual`, `ocr`.
   - Điều kiện: cùng `account_id`, cùng `amount_minor`, cùng dấu, `abs(occurred_at - candidate.occurred_at) <= 10 phút` (cấu hình), **khác nhóm nguồn**.
   - Ghép **một-một**. Nếu có đúng một ứng viên → gộp. Nếu có nhiều ứng viên → **không gộp**, gắn cờ nghi trùng cho tất cả.
   - Không bao giờ ghép hai bản ghi cùng nhóm nguồn. `email` và `import` cùng là `bank` nên không tự gộp; chỉ gắn cờ nếu nghi trùng.
4. **Mơ hồ cùng nguồn**
   - Cùng số tiền, gần thời gian, không có mã tham chiếu → chỉ gắn `suspected_duplicate_of`, không gộp.
5. **Sau sync**
   - Chạy lại dedup; thuật toán phải deterministic: sắp xếp theo `(occurred_at, id)`, ghép ổn định, không phụ thuộc thứ tự đến.

**Ưu tiên trường khi gộp**

| Trường                                                                                          | Nguồn thắng                       |
| ----------------------------------------------------------------------------------------------- | --------------------------------- |
| `amount_minor`, `balance_after_minor`, `external_ref`, `occurred_at`, `occurred_date`, `status` | Ngân hàng/import                  |
| `merchant_id`, `channel`, `note`                                                                | Wallet                            |
| `category_id`, tag, ghi chú người dùng                                                          | Người dùng sửa tay                |
| `sources_json`                                                                                  | Hợp của tất cả                    |
| `raw_event_id`                                                                                  | Bản ghi ngân hàng (nguồn sự thật) |

- Bản sống sót: bản ngân hàng nếu có; nếu không, bản có UUIDv7 nhỏ hơn.
- Bản bị gộp: `merged_into_id` trỏ bản sống, `deleted_at` được set; giữ raw event để unmerge.
- **Unmerge** phải khôi phục được bản bị gộp và tính lại số dư.

**Test bắt buộc**

- 2 giao dịch 45k liên tiếp, 2 nguồn → không gộp chéo.
- 1 Wallet + 1 email cùng giao dịch → gộp đúng.
- 2 Wallet + 2 email cùng số tiền trong 10 phút → không tự gộp; gắn cờ.
- Cùng email fetch hai lần → idempotent.
- Gộp rồi unmerge → số dư trở lại đúng.

### 3.6 Import

- Mỗi lần import tạo `import_batches` với `file_hash`.
- Mỗi dòng có fingerprint `hash(account_id, occurred_date, amount, description, balance_after)`; trùng fingerprint trong cùng tài khoản → bỏ qua, báo số dòng bị bỏ.
- Preview trước khi commit; commit trong một transaction; undo được bằng batch.
- `import_profiles` lưu map cột, định dạng ngày, quy ước dấu.
- Import lại cùng file → cảnh báo và mặc định không tạo bản ghi mới.
- Không import file PDF ở MVP trừ khi Giai đoạn 0 xác nhận PDF là bắt buộc và có parser đáng tin.

### 3.7 Đối soát số dư

- Nguồn có `balance_after` (email MB): so số dư tính được sau giao dịch với `balance_after_minor`.
- Nguồn chỉ có sao kê: dùng `balance_checkpoints` tại ngày kết thúc sao kê.
- Lệch → hiển thị chênh lệch, giao dịch nghi thiếu/trùng, và nút "đánh dấu đã kiểm tra".
- Không tự sửa số dư để khớp; mọi điều chỉnh phải là giao dịch hoặc checkpoint có ghi chú.

---

## 4. Ingest

### 4.1 Nguồn thực tế

> Đã xác minh 2026-12-16: ngân hàng hiện tại **không gửi email biến động số dư**;
> chỉ có SMS (tốn phí) và thông báo trong app. Vì vậy nguồn chính là **sao kê tải
> từ Internet Banking** và **ảnh thông báo/hóa đơn**. Không đăng nhập ngân hàng
> trong app, không lưu mật khẩu/OTP (D21).

| Nguồn       | Cách bắt                                      | Độ phủ dự kiến                   | Trạng thái                        |
| ----------- | --------------------------------------------- | -------------------------------- | --------------------------------- |
| MB          | Sao kê tải từ Internet Banking (CSV/XLSX/PDF) | Trễ theo kỳ sao kê               | Cần 1–2 file thật để làm parser   |
| MB (lẻ)     | Ảnh thông báo app → OCR                       | Giao dịch lẻ, cần sửa tay        | Engine OCR đã chạy                |
| Techcombank | Sao kê định kỳ                                | Trễ theo sao kê                  | Cần xác minh CSV/Excel/PDF        |
| ACB         | Sao kê định kỳ                                | Trễ theo sao kê                  | Cần xác minh CSV/Excel/PDF        |
| MoMo        | Sao kê/export theo lô, ảnh lịch sử → OCR      | Trễ, thủ công                    | Cần xác minh định dạng            |
| Apple Pay   | Không có nguồn riêng; nhãn trên giao dịch thẻ | Theo tài khoản gốc               | Cần map thẻ                       |
| VNPay       | Không có nguồn riêng; nhãn theo nội dung      | Theo tài khoản gốc               | Cần map tài khoản                 |
| Shortcuts   | App Intent trên iOS                           | Chưa dùng                        | Chỉ khi có Mac                    |

**Ngưỡng go/no-go của Giai đoạn 0:** nếu các nguồn trên phủ **< 80% giao dịch/tháng** hoặc cần **> 30 phút/tháng** nhập tay, cắt phạm vi hoặc dừng dự án. Không tự huyễn hoặc về "tự động".

### 4.2 Pipeline

1. **Thu nhận**: mọi nguồn tạo `raw_events` nguyên bản.
2. **Parser**: template TOML; kết quả `full`, `partial`, `failed`.
3. **Chuẩn hóa merchant**: bỏ tiền tố ngân hàng, QR, mã thẻ; Unicode NFC; bỏ dấu để so khớp.
4. **Dedup**: theo mục 3.5.
5. **Nhận diện chuyển khoản nội bộ**: gợi ý nhóm, người dùng xác nhận.
6. **Gán channel**: chỉ gán khi có bằng chứng; không đoán.
7. **Phân loại**: rule → lịch sử merchant → gợi ý.
8. **Hàng chờ duyệt**: mặc định `pending`; duyệt hàng loạt.
9. **Đối soát**: theo mục 3.7.

### 4.3 Email MB

- IMAP **read-only**; không đánh dấu đã đọc, không xóa.
- Lọc theo sender ngân hàng đã cấu hình; tải theo UID; lưu `Message-ID` làm `external_id`.
- Xử lý MIME/HTML → text; parse template; đính kèm CSV/PDF xử lý như import.
- OAuth2 cho Gmail/Outlook nếu có; app password nếu không; token/refresh token trong Credential Manager.
- Poll mỗi 5 phút khi app đang chạy; poll lại khi máy thức; có nút "kiểm tra ngay".
- Không chạy background service ở MVP; có thể thêm tray + Task Scheduler sau.
- Không log nội dung email; che số tài khoản.
- Test: email trùng, email lỗi encoding, email HTML, email không có số dư, email tiếp thị từ cùng sender.

### 4.4 Sao kê Techcombank/ACB

- Ưu tiên CSV/Excel. PDF chỉ sau khi có mẫu và parser đáng tin.
- `import_profiles` theo ngân hàng: map cột ngày, mô tả, ghi nợ, ghi có, số dư.
- Hỗ trợ file có cột debit/credit riêng hoặc một cột amount có dấu.
- Lưu `balance_checkpoints` từ số dư cuối kỳ.
- Kiểm tra encoding (UTF-8/CP1258), ngày `dd/mm/yyyy`, số tiền `1.234.567`.
- Preview + commit + undo.

### 4.5 MoMo

- Nhập file xuất lịch sử; map vào tài khoản ví MoMo.
- Giao dịch nạp/rút MoMo khớp với chuyển khoản ngân hàng → gợi ý `transfer_group`.
- Nếu file là PDF/ảnh, xử lý như import thủ công; ảnh chụp lịch sử có thể OCR
  để gợi ý nhưng luôn phải sửa tay (độ chính xác phụ thuộc gói OCR tiếng Việt).

### 4.6 Apple Pay/VNPay

- Không tạo tài khoản riêng.
- `payment_instruments` map thẻ/tài khoản: label, institution, last4, `account_id`.
- `channel` chỉ gán khi nội dung giao dịch ngân hàng có dấu hiệu; nếu không, để `bank`/`card`.
- Không suy đoán Apple Pay chỉ vì đó là giao dịch thẻ.

### 4.7 Parser TOML

- Mỗi template: `id`, `source`, `sender`, `regex`, `fields`, `examples`.
- Snapshot test với 20–30 mẫu thật đã che thông tin cho mỗi nguồn.
- Ghi tỷ lệ parse `failed`/`partial` theo template; hiển thị trong phần chẩn đoán.
- Giới hạn độ dài input trước regex; dùng Rust `regex` (linear time).

### 4.8 Độ phủ

- `account_source_profiles` lưu mode, coverage, last sync.
- UI hiển thị: "MB: gần realtime, một phần", "Techcombank: theo sao kê, lần cuối 01/12".
- Quy trình "đóng tháng": import sao kê, đối soát, duyệt pending, xác nhận checkpoint.

---

## 5. Backup

Backup là **tiêu chí xong của Giai đoạn 2.5**, không để đến V1.

### 5.1 Định dạng

- Lệnh: `xu backup create --out <file>.xubk`, `xu backup verify`, `xu backup restore`.
- Nội dung: `manifest.json` + dữ liệu logic (JSONL theo bảng) + checksum.
- Nén zstd; mã hóa XChaCha20-Poly1305; khóa dẫn xuất Argon2id từ **cụm mật khẩu backup riêng**.
- Header chứa version, thời gian, app version, schema version, tham số KDF, nonce, độ dài payload, SHA-256.
- Không phụ thuộc khóa SQLCipher; backup phải restore được trên máy mới.

### 5.2 Quy trình

- Tạo backup trước mỗi migration.
- Retention: 7 bản ngày, 4 bản tuần, 12 bản tháng; thư mục người dùng chọn.
- Cảnh báo nếu backup cuối > 7 ngày.
- Restore: verify → backup hiện tại → restore vào DB mới → chạy migration → kiểm tra số dư, số giao dịch → mở app.
- Test restore tự động trong CI và thủ công mỗi tháng.
- Mất cụm mật khẩu backup → không khôi phục được; hiển thị rõ khi tạo.

### 5.3 Không phải backup

- Export CSV/Excel chỉ để xem/báo cáo.
- Copy file DB đang mở (WAL) không an toàn.
- Sync không phải backup.

---

## 6. Sync (Giai đoạn 4, chỉ khi có thiết bị thứ hai)

Không triển khai sync khi chỉ có một máy Windows. Khi có iPhone/Mac/PC thứ hai:

1. Spike 1–2 tuần: op-log tự viết vs cr-sqlite/Loro; tiêu chí: Windows + iOS, SQLCipher, kích thước, xóa mềm.
2. Viết tài liệu hòa giải 3–5 trang trước khi code.
3. Chỉ dùng S3-compatible; WebDAV sau.
4. Op-log theo trường, HLC, tombstone; object bất biến theo thiết bị; snapshot + GC có cursor.
5. Test hội tụ, mất mạng, xung đột, version lệch, GC, key rotation.

**Thiết kế tối thiểu phải trả lời:**

- Tên object, prefix, cách liệt kê, cách phát hiện segment mới.
- Không dùng manifest mutable; hoặc dùng manifest có guard.
- Bootstrap thiết bị mới: snapshot + ops, verify hash.
- GC: chỉ xóa segment khi mọi thiết bị đã đọc; thiết bị bỏ lâu xử lý thế nào.
- Xung đột: bảng ma trận theo entity/field; xóa vs sửa; transfer; dedup sau merge.
- Mã hóa: khóa dữ liệu, wrapped key, đổi mật khẩu, mất thiết bị.
- Version: `schema_version`, `oplog_format_version`; gặp bản cao hơn thì dừng.

---

## 7. iOS (Giai đoạn 5, chỉ khi có Mac)

- UniFFI + SwiftUI + App Intent + Face ID + App Group + SQLCipher.
- Không bắt đầu khi chưa có Mac; build qua CI macOS không thay thế debug App Intent trên máy thật.
- Trước khi cam kết, test: App Group, Keychain `AfterFirstUnlock`, hai tiến trình ghi DB, App Intent khi máy khóa, Shortcuts automation.
- Chi phí: Apple Developer 99 USD/năm; cloud Mac nếu chỉ thuê ngắn hạn.

---

## 8. Bảo mật và quyền riêng tư

### 8.1 Mô hình mối đe dọa

| Mối đe dọa                  | Giảm thiểu                                                 |
| --------------------------- | ---------------------------------------------------------- |
| Mất máy/trộm máy            | SQLCipher, khóa trong DPAPI, Hello, auto-lock              |
| File DB bị copy             | SQLCipher; không lưu khóa cạnh DB                          |
| Email/token bị lộ           | Credential Manager; không log; quyền đọc tối thiểu         |
| Backup bị lộ                | Mã hóa backup; mật khẩu riêng; recovery key                |
| Sync store bị đọc           | E2E AEAD; metadata tối thiểu                               |
| Mất mật khẩu                | Recovery key; tài liệu rõ; backup định kỳ                  |
| Người dùng Windows bị chiếm | DPAPI chỉ bảo vệ khi tài khoản còn nguyên; ghi rõ giới hạn |

### 8.2 Quy tắc

- SQLCipher; Argon2id; ChaCha20-Poly1305/XChaCha20; `zeroize` cho khóa.
- Windows Hello là cổng xác thực, không phải khóa.
- Không ghi số tiền, số tài khoản, nội dung giao dịch/email vào log.
- Che số tài khoản trong UI.
- Không scrape internet banking.
- `cargo audit`, `cargo deny`; khóa phiên bản.
- Email: chỉ đọc sender trong allowlist; không tải toàn bộ hộp thư.
- Backup: mật khẩu riêng; không lưu mật khẩu.

---

## 9. Kiểm thử và CI

### 9.1 Test

- Unit test `xu-domain`.
- Property test: số dư, chuyển khoản, xóa mềm, dedup idempotent, import idempotent.
- Snapshot test: 20–30 mẫu mỗi nguồn (email MB, sao kê TCB/ACB, MoMo).
- Dedup matrix: cùng nguồn, chéo nguồn, 2×2, ambiguous, unmerge.
- Backup roundtrip: create → verify → restore → so sánh số dư/số dòng.
- Reconciliation: khớp, lệch thiếu, lệch trùng, thẻ tín dụng.
- Performance: 100.000 giao dịch; dashboard < 300 ms.
- UI smoke: tạo giao dịch, duyệt, import, backup.
- Sync test: chỉ từ Giai đoạn 4.

### 9.2 CI

- `cargo fmt --check`
- `cargo clippy -- -D warnings`
- `cargo test`
- `cargo audit`, `cargo deny`
- Build Windows Tauri + frontend typecheck/lint/test.
- Test SQLCipher build trên Windows runner.
- macOS runner chỉ bật khi làm iOS.

---

## 10. Lộ trình

Ước lượng cho một người, 10–15 giờ/tuần, đã có nền tảng lập trình.

| Giai đoạn | Nội dung                                                              | Ước lượng thực tế | Xong khi                                                                          |
| --------- | --------------------------------------------------------------------- | ----------------- | --------------------------------------------------------------------------------- |
| 0         | Xác minh nguồn, chốt schema, chọn stack, dựng workspace               | 2–3 tuần          | Có source matrix, quyết định go/no-go, schema freeze, build SQLCipher hello-world |
| 1         | Lõi + CLI + storage + parser + import + dedup + queue                 | 8–12 tuần         | Import được file thật; property/snapshot test xanh                                |
| 2         | Windows MVP: UI, dashboard, duyệt, Hello, email IMAP                  | 8–12 tuần         | Dùng hằng ngày 2 tuần; không nhập tay nhiều hơn trước                             |
| 2.5       | Backup/restore, reconciliation, export, single-instance, crash safety | 2–3 tuần          | Restore thành công trên máy sạch; backup cuối < 7 ngày                            |
| 3         | V1 Windows: ngân sách, định kỳ, mục tiêu, nợ, đa tiền tệ              | 8–12 tuần         | Đối soát báo lệch đúng khi xóa thử một giao dịch                                  |
| 4         | Sync (khi có thiết bị thứ hai)                                        | 10–16 tuần        | Hội tụ với thứ tự ngẫu nhiên; mất mạng không hỏng dữ liệu                         |
| 5         | iOS (khi có Mac)                                                      | 10–16 tuần        | SMS thật → Windows qua sync, không nhập tay                                       |
| 6         | V2                                                                    | Tùy chọn          | Theo nhu cầu                                                                      |

**Tổng:**

- Windows dùng được: **5–7 tháng**.
- Windows + V1 đầy đủ: **10–14 tháng**.
- Có sync + iOS: **15–20 tháng**.

**Quy tắc:** nếu một giai đoạn vượt 1,5x ước lượng, cắt phạm vi, không kéo dài. Buffer ngân sách là 2x.

---

## 11. Giai đoạn 0 chi tiết

### 11.1 Môi trường (1–2 ngày)

- [ ] Đổi tên `plan.md.md` → `plan-v2-archive.md` hoặc giữ nguyên; dùng `plan-v3.md` làm bản chính.
- [ ] `git init`; commit plan và docs.
- [ ] Chuyển project ra khỏi OneDrive, ví dụ `C:\dev\xu`.
- [ ] Cài Rust stable, MSVC Build Tools, WebView2, Node LTS, Tauri CLI.
- [ ] Tạo workspace Cargo rỗng; build `apps/cli`.
- [ ] Spike SQLCipher: mở DB, tạo bảng, đóng, mở lại, sai khóa phải fail.
- [ ] Tạo Tauri hello-world; xác nhận WebView2 chạy.

### 11.2 Xác minh nguồn (1–2 tuần)

- [ ] **MB email:** thu 20–30 email thật đã che thông tin. Ghi: sender, subject, định dạng, có số dư, có mã giao dịch, độ trễ, loại giao dịch nào có email.
- [ ] **Techcombank:** xuất sao kê; xác định CSV/Excel/PDF; có số dư đầu/cuối kỳ, mã giao dịch, cột debit/credit.
- [ ] **ACB:** như trên.
- [ ] **MoMo:** xuất lịch sử; xác định định dạng, có số dư/mã giao dịch, có phải PDF/ảnh.
- [ ] **Apple Pay/VNPay:** liệt kê thẻ, 4 số cuối, ngân hàng, tài khoản gốc; lập bảng map.
- [ ] **Ngân hàng:** hỏi Techcombank/ACB có bật email/SMS giao dịch không, phí bao nhiêu.
- [ ] **Shortcuts (tùy chọn):** tạo Shortcut gửi nội dung tin nhắn tới HTTP listener trên Windows; chạy 7 ngày; ghi độ ổn định. Không cần Mac cho bước này.
- [ ] **Định dạng PDF:** nếu sao kê/MoMo là PDF, đánh giá có text layer không; quyết định manual CSV hay PDF parser.

### 11.3 Quyết định (2–3 ngày)

- [ ] Lập **source matrix** (Phụ lục C) với cột: nguồn, định dạng, trường, độ trễ, độ phủ ước tính, công sức nhập tay.
- [ ] Tính **% giao dịch/tháng** phủ được và **phút nhập tay/tháng**. So với ngưỡng 80% / 30 phút.
- [ ] Quyết định go/no-go bằng văn bản.
- [ ] Chốt frontend stack.
- [ ] Chốt schema P0; tạo `docs/schema.sql`; migration đầu tiên.
- [ ] Chốt backup format + mật khẩu/recovery key.
- [ ] Viết ADR `0001-windows-first.md`, `0002-no-sync-until-second-device.md`.
- [ ] Kiểm tra tên **Xu** trên App Store/crates.io; nếu trùng, chọn tên khác trước khi tạo package.

### 11.4 Deliverables

- `docs/phase-0-source-matrix.md`
- `docs/phase-0-decision-log.md`
- `docs/schema.sql`
- `docs/threat-model.md`
- `docs/adr/0001-windows-first.md`
- Workspace Cargo build được; CLI mở SQLCipher được; Tauri hello-world chạy.

### 11.5 Exit criteria

- Có ít nhất 20 mẫu mỗi nguồn (hoặc lý do rõ nếu không có).
- Định dạng sao kê/MoMo được xác nhận, không còn giả định CSV/Excel.
- Có ước lượng độ phủ và quyết định go/no-go.
- Schema P0 được freeze; không còn bảng thiếu cột sync.
- Backup format được chốt.
- Nếu go: bắt đầu Giai đoạn 1. Nếu no-go: dừng hoặc cắt xuống "app nhập tay + import".

---

## 12. Rủi ro chính

| Rủi ro                                    | Xác suất      | Hệ quả               | Giảm thiểu                                          |
| ----------------------------------------- | ------------- | -------------------- | --------------------------------------------------- |
| Ngân hàng không có email giao dịch     | 100% hiện tại | Giá trị tự động giảm | Sao kê tải về + OCR ảnh thông báo + nhập tay; đo thời gian/tháng |
| Đăng nhập ngân hàng trong app (bị ép)  | —             | Rủi ro bảo mật/pháp lý | **Không làm** (D21): không lưu credentials, không scrape |
| Sao kê TCB/ACB chỉ có PDF                 | 40–50%        | Chặn import MVP      | Kiểm tra Phase 0; manual CSV hoặc PDF parser        |
| MoMo export là PDF/ảnh                    | 30–40%        | Nhập tay nhiều       | Kiểm tra mẫu; chấp nhận nhập tay                    |
| Email OAuth/IMAP khó                      | 30–40%        | Trễ Phase 2          | App password trước; OAuth sau; spike 2 ngày         |
| Dedup gộp sai                             | 30–40%        | Sai số dư            | Ghép một-một; ambiguous thì flag; test 2×2          |
| Sync phức tạp                             | 60%           | Trễ                  | Hoãn đến khi có thiết bị 2; backup trước            |
| Scope creep                               | 60%           | Không xong           | Cắt V2; quy tắc 1,5x; không thêm feature giữa phase |
| Mất khóa/mật khẩu                         | 20–30%        | Mất dữ liệu          | Recovery key; backup; cảnh báo                      |
| SQLCipher build lỗi                       | 20–30%        | Trễ                  | Spike ngay Phase 0; dùng bundled vendored OpenSSL   |
| Không có Mac                              | 100% hiện tại | Không có iOS         | Windows-first; iOS khi có Mac                       |

---

## 13. Chi phí

- Apple Developer: 99 USD/năm, **chỉ khi làm iOS**.
- Cloud Mac: 30–100 USD/tuần nếu chỉ thuê ngắn hạn.
- S3-compatible: vài cent đến vài USD/tháng cho dữ liệu text mã hóa.
- Windows code signing: tùy chọn, 0–400 USD/năm.
- Email provider: có thể dùng gói hiện có.
- Chi phí lớn nhất là thời gian: khoảng 500–800 giờ cho Windows + V1 (10–14 tháng ở 10–15 giờ/tuần, đã tính buffer).

---

## 14. Nguyên tắc vận hành

1. Mỗi giai đoạn kết thúc bằng việc tự dùng sản phẩm.
2. Không bắt đầu sync/iOS khi chưa có thiết bị/Mac.
3. Backup trước migration; test restore mỗi tháng.
4. Ước lượng 2x; vượt 1,5x thì cắt.
5. Không thêm feature giữa giai đoạn; ghi vào backlog.
6. Mọi quyết định kiến trúc ghi ADR.
7. Không log dữ liệu tài chính.
8. Không commit file DB, backup, mẫu tin chưa che, token.

---

## Phụ lục A. Op types và hòa giải xung đột

| Op                | Payload                             | Quy tắc                                                            |
| ----------------- | ----------------------------------- | ------------------------------------------------------------------ |
| `create`          | Full entity                         | ID UUIDv7; HLC mới                                                 |
| `patch`           | JSON patch theo trường              | LWW theo từng trường; HLC lớn hơn thắng; tie-break `device_id`     |
| `delete`          | `{}`                                | Tombstone; xóa là cuối cùng; chỉ `restore` tường minh mới hồi sinh |
| `restore`         | `{}`                                | HLC mới; chỉ người dùng thao tác                                   |
| `merge`           | `{survivor_id, merged_id, sources}` | Deterministic; bản bị gộp set `merged_into_id` + `deleted_at`      |
| `unmerge`         | `{survivor_id, merged_id}`          | Khôi phục bản bị gộp; tính lại số dư                               |
| `transfer_link`   | `{group_id, from_id, to_id, rate}`  | Chỉ khi cả hai vế tồn tại; status proposed/confirmed               |
| `transfer_unlink` | `{group_id}`                        | Status broken; không tự sửa vế                                     |

**Ngoại lệ của LWW theo trường:**

- `sources_json`: hợp (union) theo `source` + `raw_event_id`; không ghi đè mất nguồn.
- Tag của giao dịch: thêm/xóa theo op riêng, không LWW cả tập.
- `deleted_at`: tombstone là trạng thái cuối; chỉ `restore` tường minh mới hồi sinh.
- `transfer_groups.rate_num/rate_den`: biểu diễn số đơn vị `quote` trên 1 đơn vị `base`; cùng tiền tệ dùng `1/1`.

**Ma trận xung đột tối thiểu**

| Tình huống                             | Kết quả                                               |
| -------------------------------------- | ----------------------------------------------------- |
| Sửa amount ở hai thiết bị              | HLC lớn hơn thắng; ghi conflict log để người dùng xem |
| Sửa category và note ở hai thiết bị    | Cả hai áp dụng (khác trường)                          |
| Xóa vs sửa                             | Xóa thắng; sửa bị bỏ; có thể restore                  |
| Hai thiết bị cùng ingest một giao dịch | Dedup theo `external_ref`/hash; deterministic         |
| Sửa một vế chuyển khoản                | Nhóm `broken`; cảnh báo; người dùng quyết định        |
| Dedup sau merge                        | Chạy lại; idempotent; không tạo cặp mới nếu đã merge  |

---

## Phụ lục B. Mẫu source matrix

| Nguồn       | Định dạng | Trường có được | Số dư | Mã giao dịch | Độ trễ | Độ phủ | Nhập tay/tháng |
| ----------- | --------- | -------------- | ----- | ------------ | ------ | ------ | -------------- |
| MB email    |           |                |       |              |        |        |                |
| Techcombank |           |                |       |              |        |        |                |
| ACB         |           |                |       |              |        |        |                |
| MoMo        |           |                |       |              |        |        |                |
| Apple Pay   |           |                |       |              |        |        |                |
| VNPay       |           |                |       |              |        |        |                |

---

## Phụ lục C. Checklist thiết kế sync (khi có thiết bị thứ hai)

- [ ] Chọn op-log tự viết hay CRDT có sẵn; ghi ADR.
- [ ] Object layout: prefix, tên segment, header, nonce, hash.
- [ ] Không dùng manifest mutable; hoặc có guard.
- [ ] Cursor theo thiết bị; lưu `last_seq`.
- [ ] Bootstrap: snapshot + ops; verify.
- [ ] Snapshot generation; GC theo cursor; thiết bị bỏ lâu.
- [ ] Khóa: data key, wrapped key, đổi mật khẩu, mất thiết bị.
- [ ] Version: schema/oplog; dừng khi gặp bản cao hơn.
- [ ] Ma trận xung đột; test.
- [ ] Test mất mạng, upload dở, download dở, clock skew, version lệch.
- [ ] Test 2–3 thiết bị; thứ tự ngẫu nhiên; hội tụ.

---

## Phụ lục D. Dự án tiếp theo: hóa đơn và công nợ

Không nằm trong lộ trình hiện tại. Chỉ bắt đầu khi lõi ổn định và có nhu cầu thật.

- Bảng: `invoices`, `invoice_lines`, `payment_allocations`; mở rộng `contacts`.
- Nguyên tắc: công nợ là sổ dồn tích, tách khỏi sổ tiền mặt.
- Vòng đời: nháp → gửi → trả một phần → thanh toán/quá hạn/hủy.
- Bất biến: tổng phân bổ không vượt tổng hóa đơn.
- Lưu ý pháp lý: hóa đơn điện tử hợp lệ phải qua nhà cung cấp được cấp phép; module này chỉ là sổ nội bộ, gắn nhãn "nội bộ".
