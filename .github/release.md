## Điểm mới trong NBoard 0.3.3

- **Gõ tiếng Việt xen tiếng Anh** ít bị tách nhầm các từ như `after`, `server` và `cartoon`. Khi thiếu khoảng trắng, gõ `tooiyeeu` rồi nhấn Space có thể cho “tôi yêu”.
- **Tên miền, tên tệp và mã nguồn** được nhận diện tốt hơn khi sửa trực tiếp. Với thiết lập mặc định, lõi giữ nguyên `vans.com`, `vans.txt` và `vans_count` khi nhấn Space.
- **Sửa phím gõ lặp** bằng tùy chọn `typo`. Chạy `~/.local/bin/nboard set typo on` để thử gõ `ttieens` thành “tiến”. Tùy chọn này mặc định tắt.

## Lỗi đã sửa

- **Chromium** xử lý các phím sau Tab theo thứ tự và chờ ghi chữ trước khi gửi Enter. NBoard cũng xử lý tốt hơn các gợi ý liên tiếp của trang web.
- **Firefox trên Wayland** giảm lỗi sửa nhầm vị trí khi con trỏ nằm trong văn bản cũ trên GNOME và KDE Plasma. Trên Sway và niri, NBoard giữ thứ tự Enter và từ tiếp theo khi trang phản hồi chậm.
- **Ô mật khẩu trên Wayland** nhận nguyên phím đầu tiên khi gõ nhanh ngay sau Tab trong các trường hợp NBoard nhận diện được ô.
- **VS Code** chuyển sang soạn tạm khi trình soạn thảo không báo lại văn bản. Trong terminal, NBoard chờ ứng dụng đọc chữ trước khi gửi Enter để giảm nguy cơ chạy lệnh thiếu ký tự.

## Cài đặt hoặc nâng cấp

Chạy bằng tài khoản thường trên Linux, không dùng `sudo`.

```sh
curl -fsSL https://raw.githubusercontent.com/NienCongChua/NBoard/main/install.sh | sh
```

Trên KDE Plasma và X11, đăng xuất rồi đăng nhập lại. Trên GNOME Wayland, có thể gõ ngay nếu dịch vụ khởi động thành công.

| Gói | Dành cho |
| --- | --- |
| `nboard-0.3.3-x86_64-linux-gnu.tar.gz` | Bộ gõ đầy đủ cho x86-64 với glibc 2.34 trở lên |
| `nboard-0.3.3-aarch64-linux-gnu.tar.gz` | Bộ gõ đầy đủ cho ARM64, cùng yêu cầu glibc |
| `nboard-0.3.3-*-linux-musl.tar.gz` | Bộ gõ đầy đủ cho Alpine và hệ dùng musl trên x86-64 và ARM64 |
| `nboard-0.3.3-*-cli.tar.gz` | Công cụ chuyển văn bản dòng lệnh cho x86-64, i686, ARM64 và ARMv7 |
| `SHA256SUMS` | Mã kiểm tra SHA-256 của tám gói |

## Giới hạn đã biết

- Khi soạn tạm, `vans.com` vẫn có thể thành `ván.com`. Nhấn Ctrl+Space để tắt chuyển đổi trước khi gõ chuỗi cần giữ nguyên.
- Khi trang web hoặc KWin bị treo, phím sau Tab vẫn có thể mất hoặc đảo thứ tự. Chromium và VS Code có thể mất chữ chưa được xác nhận khi quá tải.
- XIM và terminal có thể không báo ô mật khẩu. Tránh nhập bí mật qua XIM và tắt chuyển đổi trước khi gõ mật khẩu trong terminal.

Xem [hướng dẫn sử dụng](https://github.com/NienCongChua/NBoard/blob/v0.3.3/docs/su-dung.md), [khả năng tương thích](https://github.com/NienCongChua/NBoard/blob/v0.3.3/docs/tuong-thich.md) và [toàn bộ thay đổi từ v0.3.2](https://github.com/NienCongChua/NBoard/compare/v0.3.2...v0.3.3).
