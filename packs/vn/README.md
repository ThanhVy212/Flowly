# `packs/vn` — template dữ liệu Việt Nam

Thư mục này chứa **template khai báo** (TOML) cho email/SMS và sao kê ngân hàng,
cùng dữ liệu synthetic để test engine. Không có dữ liệu thật trong repo.

> **Tất cả template hiện tại đều `status = "unverified"`.** Chúng là giả thuyết
> dựng từ mô tả công khai, chưa đối chiếu email/sao kê thật. Đừng tin kết quả
> nhập liệu cho tới khi một mẫu thật khớp. Xem
> [`docs/phase-0-source-matrix.md`](../../docs/phase-0-source-matrix.md).

## Cấu trúc

```
packs/vn/
  mbbank-email.toml            # email/SMS giao dịch MB Bank
  techcombank-email.toml       # email giao dịch Techcombank
  statements/
    acb-csv.toml               # sao kê CSV ACB
    techcombank-csv.toml       # sao kê CSV Techcombank
  tests/synthetic/             # dữ liệu giả để test, an toàn để commit
    acb-statement.csv
    mbbank-debit-email*.txt
  tests/real/                  # (bị .gitignore) mẫu thật đã che — KHÔNG commit
```

## 1. Template email/SMS

```toml
id = "mbbank-email"
source = "email"          # email | sms | wallet
version = 1
status = "unverified"     # verified | unverified
senders = ["mbbank.com.vn"]   # tên miền hoặc email; khớp domain/subdomain, không khớp substring

[[pattern]]
name = "debit"
direction = "out"         # in | out
regex = '''... (?P<amount>...) ... (?P<balance_after>...) ... (?P<reference>...) ...'''
```

Regex chạy ở chế độ `(?s)` (`.` khớp cả xuống dòng), nên một pattern có thể bắt
qua nhiều dòng của email. Các named group được engine hiểu:

| Group | Ý nghĩa | Bắt buộc |
| --- | --- | --- |
| `amount` | số tiền, dùng parser tiếng Việt (`1.234.567`, `45.000 đ`, ...) | có |
| `balance_after` | số dư sau giao dịch | không |
| `occurred_at` hoặc `time` | thời điểm; thiếu → dùng giờ nhận (`Partial`) | không |
| `reference` hoặc `ref` | mã giao dịch (chống trùng chính xác) | không |
| `content` hoặc `description` | nội dung/diễn giải | không |
| `last4` | 4 số cuối thẻ/tài khoản | không |
| `channel` | kênh (`card`, `qr`, `transfer`, ...) | không |

Kết quả parse có ba mức: **Full** (đủ tiền + chiều + thời điểm), **Partial**
(thiếu thời điểm, dùng giờ nhận), **Failed** (không khớp). Failed vẫn lưu raw
event để người dùng xem lại, không tạo giao dịch.

## 2. Profile sao kê CSV

```toml
bank = "ACB"
delimiter = ","                # , ; tab | (mặc định ,)
skip_rows = 0                  # số dòng tiêu đề rác phía trên
amount_convention = "debit_credit"   # signed | debit_credit | absolute_debit

[columns]
date = "Ngày"
description = "Diễn giải"
debit = "Ghi nợ"               # dùng với debit_credit
credit = "Ghi có"              # dùng với debit_credit
amount = "Số tiền"             # dùng với signed / absolute_debit
balance = "Số dư"
reference = "Mã GD"
```

- `signed`: một cột số tiền, dấu âm là chi.
- `debit_credit`: hai cột; **ghi nợ = chi**, ghi có = thu.
- `absolute_debit`: một cột luôn dương, luôn là chi.
- File được decode UTF-8, fallback Windows-1258 (sao kê cũ) — engine báo
  `encoding` trong dry-run.

Mỗi dòng có fingerprint = SHA-256(account, ngày, số tiền, diễn giải, số dư), nên
nhập lại cùng file **không** tạo bản ghi trùng. Sửa diễn giải trong file sẽ đổi
fingerprint → có thể nhập trùng; dùng `xu import undo <batch>` để hoàn tác.

## 3. Thêm một nguồn mới

1. Xuất **một** file/mẫu thật, che dữ liệu theo hướng dẫn trong
   `docs/phase-0-source-matrix.md` §3.
2. `xu import statement <file> --account <tên> --profile <profile.toml> --dry-run`
   và chỉnh `[columns]`/`delimiter` cho tới khi preview đúng.
3. Thêm dòng synthetic tương ứng vào `tests/synthetic/` (không phải file thật).
4. Đổi `status` thành `verified` **chỉ khi** đã thử với ≥ 20 mẫu thật và ghi
   ngày + người xác minh trong comment đầu file.
5. Với email: thêm `senders`, pattern `debit`/`credit`, và test bằng
   `xu import message <file> --account ... --template ... --external-id ...`.

## 4. Quy tắc

- Không commit dữ liệu thật, kể cả đã che một phần, vào `packs/vn/` (trừ
  `tests/synthetic/`). `tests/real/` đã bị `.gitignore`.
- Không đặt mật khẩu, token IMAP, số tài khoản đầy đủ trong template.
- Regex không được "đoán bừa" số tiền: parser số tiền từ chối chuỗi có chữ
  không phải mã tiền tệ, nên pattern phải khoanh đúng con số.
