# Threat model — Xu (Windows-first, một người dùng)

Phạm vi: ứng dụng desktop Windows, dữ liệu tài chính cá nhân lưu cục bộ, backup
thủ công. Không có server, không sync, không multi-user (plan-v3 §8).

## 1. Tài sản

| Tài sản | Ở đâu | Mất/hỏng thì sao |
| --- | --- | --- |
| File DB (`xu.db`) + WAL | đĩa cục bộ | lộ toàn bộ giao dịch, số dư |
| Khóa SQLCipher (`xu.key` / `XU_DB_KEY`) | file cạnh DB / biến môi trường | lộ khóa = lộ DB; mất khóa = mất DB |
| Backup `.xubk` | nơi người dùng chọn (USB, ổ ngoài, cloud) | lộ nếu mật khẩu yếu; mất nếu mất mật khẩu |
| Mật khẩu backup | trí nhớ người dùng | mất = không restore được |
| Email/SMS giao dịch | hộp thư, điện thoại | lộ nội dung giao dịch |
| Token IMAP/app password (tương lai) | Credential Manager (dự kiến) | chiếm hộp thư |

## 2. Tác nhân

1. Người lạ có file DB/backup (trộm ổ, đồng bộ cloud nhầm).
2. Phần mềm độc hại chạy cùng tài khoản Windows.
3. Người dùng khác dùng chung máy.
4. Chính người dùng (xóa nhầm, nhập trùng, quên mật khẩu).
5. Dịch vụ cloud nơi backup được tải lên.

## 3. Biện pháp hiện có

| Nguy cơ | Biện pháp | Giới hạn |
| --- | --- | --- |
| File DB bị copy | SQLCipher (AES-256), khóa 32 byte ngẫu nhiên | khóa nằm cạnh DB → copy cả thư mục là mở được; DPAPI là bước tiếp theo |
| Backup bị copy | Argon2id (64 MiB, t=3) + XChaCha20-Poly1305 + zstd; header có manifest + SHA-256 payload | mật khẩu yếu vẫn bị brute-force offline |
| Backup hỏng/giả mạo | AEAD + SHA-256 ciphertext + checksum từng bảng; `backup verify` | không chống được người có mật khẩu sửa rồi tạo lại |
| Gộp trùng sai | merge 1-1, ambiguous → flag, có `unmerge` | cửa sổ ±90 giây có thể bỏ sót |
| Ghi dở dang | mọi thay đổi + `op_log` trong một transaction; WAL | chưa có test crash giả lập |
| Log rò dữ liệu | không log số tiền/nội dung; CLI chỉ in ra stdout | UI/log tương lai phải giữ quy tắc này |
| Nhập trùng file | fingerprint + unique index; undo theo batch | sửa diễn giải làm đổi fingerprint |

## 4. Khoảng trống đã biết (phải ghi rõ cho người dùng)

- **`--features plain` là SQLite không mã hóa.** Có cảnh báo trong `init` và
  `doctor`, nhưng vẫn có thể vô tình dùng. Không phát hành build này.
- **Khóa DB nằm cạnh DB** (`xu.key`). Kẻ đọc được cả thư mục sẽ mở được DB.
  Cần DPAPI/Credential Manager ở Giai đoạn 2.
- **Không zeroize toàn bộ bộ nhớ**: khóa dùng `zeroize` trong luồng backup,
  nhưng chuỗi mật khẩu/khóa do OS/Rust cấp phát có thể còn trong RAM.
- **Windows Hello chưa có**; khi thêm, nó chỉ là cổng xác thực, không thay khóa.
- **Không chống được malware chạy cùng user**: nó đọc được file khóa và bộ nhớ
  tiến trình. Ghi rõ trong tài liệu người dùng.
- **Backup không có recovery key**: quên mật khẩu = mất dữ liệu. Đã cảnh báo
  khi tạo.
- **Chưa có single-instance lock**: hai tiến trình CLI cùng ghi một DB có thể
  gặp `SQLITE_BUSY` (đã có `busy_timeout=5000`), UI sẽ cần single-instance.
- **Chưa có `cargo audit`/`cargo deny` trong CI.**
- **Email IMAP chưa làm**, nên chưa có bề mặt token/OAuth. Khi làm: chỉ đọc
  sender trong allowlist, không tải toàn bộ hộp thư, không log nội dung.

## 5. Quy tắc bắt buộc

1. Không commit DB, khóa, backup, mẫu email chưa che (`.gitignore`).
2. Không ghi số tiền, số tài khoản, nội dung giao dịch vào log.
3. Che số tài khoản trong UI.
4. Backup trước mỗi migration; kiểm tra `backup verify` định kỳ.
5. Mỗi tháng restore thử vào DB mới (đã có test tự động roundtrip).
6. Không scrape internet banking; chỉ dùng file người dùng tự xuất và email.
