# Định dạng backup `.xubk` — version 1

Backup là **file duy nhất**, tự chứa (self-contained), không phụ thuộc khóa
SQLCipher. Mục tiêu: restore được trên máy mới chỉ với file + mật khẩu.

## 1. Bố cục file

```
offset 0   magic         "XUBK"                    4 byte
offset 4   version       u16 little-endian  (= 1)  2 byte
offset 6   header_len    u32 little-endian         4 byte
offset 10  header        JSON, đúng header_len     ...
offset ..  ciphertext    XChaCha20-Poly1305        phần còn lại
```

Không có magic thứ hai ở cuối file: độ dài ciphertext = `file_len - 10 - header_len`,
và tag Poly1305 (16 byte) là 16 byte cuối. Ghi file theo kiểu atomic: ghi
`<tên>.xubk.tmp` rồi đổi tên, nên backup dở dang không để lại file `.xubk` hỏng.

## 2. Header (plaintext, nhưng được xác thực)

Header là JSON để `xu backup info` đọc được mà không cần mật khẩu. Header **được
đưa vào associated data** của AEAD, nên sửa KDF/cipher/thời điểm/device/schema
làm giải mã thất bại. Các trường chỉ biết sau khi mã hóa (`payload_len`,
`payload_sha256`) và `manifest` **không** nằm trong AAD.

```json
{
  "format_version": 1,
  "created_at": "2026-12-12T05:20:44.983789Z",
  "app_version": "0.1.0",
  "schema_version": 1,
  "device_id": "01a268b0-5904-72cd-9f19-ea86fe22d749",
  "kdf": {
    "algorithm": "argon2id",
    "memory_kib": 65536,
    "iterations": 3,
    "parallelism": 1,
    "output_len": 32,
    "salt_hex": "<hex 16 byte>"
  },
  "cipher": {
    "algorithm": "xchacha20poly1305",
    "nonce_hex": "<hex 24 byte>"
  },
  "payload_len": 5205,
  "payload_sha256": "<hex sha256 của ciphertext>",
  "manifest": {
    "app_version": "0.1.0",
    "schema_version": 1,
    "created_at": "2026-12-12T05:20:44.983789Z",
    "device_id": "01a268b0-...",
    "tables": [{ "name": "transactions", "rows": 7, "sha256": "<hex>" }],
    "totals_minor": [["VND", 20375433]],
    "transaction_count": 7,
    "pending_count": 2
  }
}
```

## 3. KDF và mã hóa

1. `key = Argon2id(password, salt, m=65536 KiB, t=3, p=1, output=32 byte)`.
2. `compressed = zstd(JSONL)` — mỗi dòng một bản ghi JSON, xem §4.
3. `ciphertext = XChaCha20-Poly1305(key, nonce, compressed, AAD)`.
4. `AAD = JSON { magic: "XUBK", format_version, kdf, cipher, created_at,
   device_id, schema_version, app_version }`.

Tham số KDF nằm trong header → đổi tham số ở phiên bản sau vẫn restore được bản
cũ. `restore` từ chối kdf/cipher lạ, nonce sai độ dài, và header/container lệch
version. Mật khẩu tối thiểu 8 ký tự khi tạo backup.

## 4. Payload (JSONL sau khi giải nén)

Mỗi dòng là một bản ghi, gắn tên bảng:

```json
{"t":"accounts","r":{"id":"01a2...","name":"MB Bank",...}}
{"t":"transactions","r":{"id":"01a2...","amount_minor":-45000,...}}
```

- `t`: tên bảng, phải nằm trong allowlist (`crates/xu-backup/src/dump.rs`).
  Bảng lạ → `restore` từ chối toàn bộ payload (không bỏ qua im lặng).
- `r`: object, tên cột = tên cột trong SQLite, giá trị giữ kiểu JSON (số nguyên
  cho `*_minor`, chuỗi cho ngày giờ, `null` cho cột nullable).
- Thứ tự bảng theo **khóa ngoại** (bảng cha trước) và allowlist cố định.

`sha256` của mỗi bảng trong manifest là SHA-256 trên các dòng JSONL **thô** của
bảng đó (đúng byte đã ghi, gồm cả `\n`), để phát hiện sửa/xén payload. Số dòng
cũng được kiểm tra khớp manifest.

## 5. Restore

1. Đọc header, kiểm tra magic/version/giới hạn tham số, so `payload_len` và
   `payload_sha256` với ciphertext thực tế. Backup có `schema_version` mới hơn
   app hiện tại bị từ chối (không restore mù).
2. Dẫn xuất khóa, giải mã (AEAD xác thực AAD), giải nén zstd.
3. Kiểm tra manifest từng bảng (số dòng + SHA-256) trước khi ghi.
4. Mở DB đích (tạo mới nếu chưa có) với khóa SQLCipher hiện có.
5. `PRAGMA defer_foreign_keys = ON`, xóa dữ liệu các bảng trong allowlist (giữ
   `app_meta.device_id` của máy đích), chèn lại theo thứ tự.
6. `Db::reset_clock()` để HLC không lùi so với dữ liệu vừa restore.
7. So `totals_minor` tính lại với manifest; lệch → in cảnh báo, **không** coi là
   thành công im lặng.

Restore **ghi đè**: CLI bắt buộc `--yes`. Khuyến nghị restore vào DB mới
(`--db D:\xu\restore-test.db`) để kiểm tra trước khi ghi đè DB đang dùng.

## 6. Những gì **không** nằm trong backup

- Khóa SQLCipher, mật khẩu backup, token IMAP.
- Log, cache, file cấu hình UI.
- `app_meta.device_id` của máy nguồn (máy đích giữ id riêng).

## 7. Tương thích

- Version 1 là version duy nhất hiện có. Thêm trường vào header là tương thích
  (bỏ qua trường lạ); đổi ý nghĩa trường hoặc cách tính AAD phải tăng version.
- `xu backup verify` giải mã và kiểm tra manifest từng bảng, nên phát hiện được
  file hỏng trước khi restore.
- `xu backup info` chỉ đọc header: hiển thị được tham số KDF, kích thước payload,
  số giao dịch mà không cần mật khẩu.
