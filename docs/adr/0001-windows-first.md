# ADR 0001 — Windows-first

- **Trạng thái:** accepted
- **Ngày:** 2026-12-12
- **Liên quan:** plan-v3 §1, §5, §11.1

## Bối cảnh

Người dùng hiện chỉ có một máy Windows. Không có Mac, không có iPhone. Kế hoạch
gốc (plan-v3) đề xuất Tauri 2 vì nó chạy được cả Windows/macOS/Linux, nhưng
mọi lựa chọn UI/CI/toolchain đều phụ thuộc vào nền tảng đích đầu tiên.

## Quyết định

1. Nền tảng đích của MVP là **Windows 10/11 (x64)**.
2. Toolchain chuẩn: **Rust stable MSVC** + **Visual Studio Build Tools 2022**
   (Desktop development with C++) + **WebView2** + **Node LTS**.
3. Không viết code macOS/Linux/iOS ở giai đoạn này. Không thêm CI matrix đa nền
   tảng khi chưa có máy để chạy.
4. UI (giai đoạn 2) dùng Tauri 2; frontend chốt sau (SvelteKit được đề xuất).
5. Mọi đường dẫn mặc định theo Windows (`%APPDATA%\xu`), nhưng logic không
   hard-code `\` hay ổ đĩa.

## Hệ quả

- **Tích cực:** một nền tảng để test; dùng được DPAPI/Credential Manager/Windows
  Hello; không phải giải bài toán ký app cho macOS.
- **Tiêu cực:** quyết định UI/đóng gói bị khóa vào Windows; nếu sau này có Mac
  thì phải làm thêm phần đóng gói, đường dẫn, keychain — không phải viết lại
  lõi.
- **Bắt buộc:** cài Visual Studio Build Tools trước khi build SQLCipher chuẩn.
  Trong lúc chờ, có thể build/test bằng GNU + MSYS2 Perl (xem README), nhưng
  **không phát hành** build đó.

## Phương án đã cân nhắc

| Phương án | Lý do không chọn |
| --- | --- |
| Electron | nặng, RAM cao, không cần cho app một người dùng |
| Web app + server | trái với yêu cầu dữ liệu cục bộ, không server |
| Cross-platform ngay từ đầu | không có thiết bị thứ hai để kiểm chứng; tăng chi phí |
| Native WinUI/C# | mất lõi Rust đã có; khó tái sử dụng cho CLI/test |
