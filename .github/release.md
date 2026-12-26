## Cài đặt

Chạy lệnh sau bằng tài khoản thường, không dùng sudo. Lệnh cũng nâng cấp từ bản cũ.

```sh
curl -fsSL https://raw.githubusercontent.com/NienCongChua/NBoard/main/install.sh | sh
```

GNOME (Wayland) gõ được ngay. KDE Plasma và X11 cần đăng xuất rồi đăng nhập lại.

## Gói trong bản này

| Gói | Dành cho |
| --- | --- |
| `nboard-0.3.1-x86_64-linux-gnu.tar.gz` | Bộ gõ đầy đủ cho x86-64 có glibc 2.34 trở lên (Ubuntu 22.04, Debian 12, Linux Mint 21, Fedora 35 và mới hơn) |
| `nboard-0.3.1-aarch64-linux-gnu.tar.gz` | Bộ gõ đầy đủ cho ARM64, cùng yêu cầu glibc |
| `nboard-0.3.1-*-linux-musl.tar.gz` | Bộ gõ đầy đủ cho Alpine và hệ dùng musl, x86-64 và ARM64 |
| `nboard-0.3.1-*-cli.tar.gz` | Chương trình chuyển văn bản dòng lệnh, dựng tĩnh cho x86-64, i686, ARM64 và ARMv7 |
| `SHA256SUMS` | Mã kiểm tra SHA-256 của các gói |

## Đính chính về bản 0.3.0

Bản 0.3.0 ghi là gõ được trong Firefox bản Snap trên X11. Trên Ubuntu thật điều đó không đúng: lớp cách ly AppArmor chặn NBoard nên chữ hiện ra không có dấu. Bản này sửa lỗi đó và đã được thử trên Ubuntu 24.04 có AppArmor.

## Lỗi đã sửa

- **Snap trên X11:** gõ được trong Firefox, Chromium và ứng dụng Qt 6 bản Snap khi AppArmor đang bật.
- **Ứng dụng Qt bản Flatpak và Snap:** gõ nhanh trong ứng dụng phản hồi chậm bị mất chữ hoặc sai dấu.
- **Terminal foot trên Sway:** sai dấu khi máy bị khựng.
- **Chromium:** chữ gõ ngay sau một phím chức năng có thể rơi vào ô khác, và chữ gõ ngay sau Enter trong ô chat có thể sai.
- **Bật tiếng Việt sau khi đã gõ:** chuyển đúng cả khi phía trước có chữ có dấu hoặc biểu tượng cảm xúc.
- **Cài đặt:** giữ nguyên quyền của tệp cấu hình, và không sửa tệp có dấu mốc NBoard bị hỏng.

## Đã thử

Tự động trên Debian 12 và 13, Ubuntu 22.04, 24.04 và 26.04, Fedora 45, Arch, openSUSE Tumbleweed và Alpine, cùng Debian 13 và Alpine trên ARM64.

Trong máy ảo Ubuntu 24.04 có AppArmor (phiên X11): Firefox 162, Chromium và QOwnNotes (Qt 6.10) bản Snap, với tốc độ gõ từ 25 đến 120 ms mỗi phím.

Trong máy ảo Arch có GPU ảo: đăng nhập vào niri rồi gõ trong foot, Firefox và Chromium.

## Giới hạn đã biết

- Mọi phép thử chạy trên màn hình ảo, chưa có GPU thật.
- Trên X11, ứng dụng GTK 4 bản Snap và ứng dụng Snap dựng bằng Qt 5 đời cũ (như FeatherPad) chưa gõ được tiếng Việt.
- Trên X11, Firefox bản Snap và Flatpak chưa sửa được dấu của từ đã gõ xong.
- KDE Plasma khi trình quản lý cửa sổ gần như đứng hẳn: vài phím gõ ngay sau Tab có thể bị đảo thứ tự hoặc mất.
- Firefox và Chromium trên KDE Plasma (Wayland): từ đang gõ hiện gạch chân cho tới khi gõ xong.
