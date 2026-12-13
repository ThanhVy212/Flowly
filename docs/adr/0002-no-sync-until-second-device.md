# ADR 0002 — Không sync cho tới khi có thiết bị thứ hai

- **Trạng thái:** accepted
- **Ngày:** 2026-12-12
- **Liên quan:** plan-v3 §1, §6, §9

## Bối cảnh

Plan-v3 mô tả kiến trúc sync CRDT (HLC + `op_log`) với chi phí 10–16 tuần và
nhiều rủi ro: xung đột merge, mất dữ liệu do clock lệch, nhân bản bản ghi, và
phải có ít nhất hai thiết bị để kiểm thử thật. Hiện người dùng chỉ có **một PC
Windows**; chưa có Mac/iPhone, chưa có server.

## Quyết định

1. **Không** implement `xu-sync`, transport, hay pairing ở giai đoạn 1–2.
2. **Vẫn giữ** các thành phần tương thích sync trong schema từ ngày đầu:
   `device_id`, HLC (`updated_at` + counter + device), `op_log` append-only,
   UUIDv7, soft delete (`deleted_at`), `merged_into_id`, `sources_json`.
3. Mọi write phải ghi `op_log` trong **cùng transaction** (đã enforce trong
   `xu-storage`). Đây là điều kiện cần để sau này merge được.
4. Khi có thiết bị thứ hai: làm pairing + export/import oplog trước, chỉ làm
   server/sync khi export/import tỏ ra không đủ.

## Hệ quả

- **Tích cực:** bớt 10–16 tuần và phần lớn rủi ro hỏng dữ liệu; backup/restore
  và import là đủ cho một máy.
- **Tiêu cực:** thêm cột/bảng "chưa dùng" (`op_log` tăng dung lượng ~1 bản ghi
  mỗi thao tác); phải giữ kỷ luật ghi op-log dù chưa thấy lợi ích ngay.
- **Rủi ro đã biết:** nếu sau này phát hiện một write thiếu op-log thì phải
  backfill; vì vậy test storage kiểm tra op-log cho mọi API ghi.
- **Không được làm:** dùng `updated_at` kiểu wall-clock đơn thuần, hay `DELETE`
  cứng — sẽ chặn đường sync sau này.

## Điều kiện xem lại

Mở lại ADR này khi có **một trong hai**:

- người dùng có thiết bị thứ hai (Mac/iPhone/PC khác) và muốn dùng cùng dữ
  liệu; hoặc
- có yêu cầu chia sẻ sổ với người khác (multi-user) — khi đó phải làm lại phạm
  vi bảo mật, không chỉ sync.
