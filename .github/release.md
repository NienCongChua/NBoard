## Cài đặt

Chạy lệnh sau bằng tài khoản thường, không dùng sudo. Lệnh cũng nâng cấp từ bản cũ.

```sh
curl -fsSL https://raw.githubusercontent.com/NienCongChua/NBoard/main/install.sh | sh
```

GNOME (Wayland) gõ được ngay. KDE Plasma và X11 cần đăng xuất rồi đăng nhập lại.

## Gói trong bản này

| Gói | Dành cho |
| --- | --- |
| `nboard-0.3.2-x86_64-linux-gnu.tar.gz` | Bộ gõ đầy đủ cho x86-64 có glibc 2.34 trở lên (Ubuntu 22.04, Debian 12, Linux Mint 21, Fedora 35 và mới hơn) |
| `nboard-0.3.2-aarch64-linux-gnu.tar.gz` | Bộ gõ đầy đủ cho ARM64, cùng yêu cầu glibc |
| `nboard-0.3.2-*-linux-musl.tar.gz` | Bộ gõ đầy đủ cho Alpine và hệ dùng musl, x86-64 và ARM64 |
| `nboard-0.3.2-*-cli.tar.gz` | Chương trình chuyển văn bản dòng lệnh, dựng tĩnh cho x86-64, i686, ARM64 và ARMv7 |
| `SHA256SUMS` | Mã kiểm tra SHA-256 của các gói |

## Điểm mới

- **Email:** gõ `vans@example.com` không còn thành `ván@example.com`.
- **Địa danh Tây Nguyên:** gõ được Đắk Lắk, Đắk Nông, Đak Đoa.
- **Sway, Hyprland, niri và labwc:** NBoard nhận ra ô mật khẩu và sửa được từ cũ trong Chromium và ứng dụng GTK đời cũ (như của Ubuntu 22.04). Khi máy thiếu dịch vụ trợ năng AT-SPI, NBoard có dịch vụ dự phòng.
- **Ứng dụng GTK đời cũ tắt trợ năng:** gõ được tiếng Việt trên Hyprland và niri. Trên Sway, ứng dụng Flatpak loại này gõ được từ lần mở sau.
- **Sửa dấu ở giữa từ:** đúng cả khi dấu nằm sau con trỏ, và với chữ có dấu rời (NFD).
- **Phím tắt:** chỉ Ctrl+Space bật tắt bộ gõ, Ctrl+Super+Space được để lại cho màn hình nền.
- **Bàn phím số** gõ được dấu VNI, chữ đang soạn tạm không còn gạch chân ở nơi ứng dụng cho phép.
- **Chuyển bảng mã** nhanh hơn nhiều, và phần lõi xử lý mỗi phím nhanh khoảng gấp đôi.

## Lỗi đã sửa

- **KDE Plasma:** ô mật khẩu giữ đủ phím ngay sau Tab, từ mới sau Enter không dính vào từ trước, và gõ đúng ngay sau Ctrl+A hoặc Backspace khi máy bận.
- **VS Code:** không chạy lệnh thiếu chữ cuối khi terminal bị đứng, và vẫn sửa được chữ sai chỗ sau Ctrl+S.
- **Tab** kết thúc từ đúng cả khi bật Caps Lock, Num Lock hoặc dùng bố cục bàn phím thứ hai.
- **GTK trước 3.24.36 và 4.10 trên Hyprland, niri:** không còn mất chữ "đ" khi sửa dấu.
- **Tệp cài đặt và gõ tắt** giữ quyền riêng tư sau khi lưu.

## Đã thử

Tự động trên Debian 12 và 13, Ubuntu 22.04, 24.04 và 26.04, Fedora, Arch, openSUSE Tumbleweed và Alpine, cùng Debian và Alpine trên ARM64. Các bộ thử giao diện gồm X11, GNOME, KDE Plasma, Sway và niri.

Thử thêm bằng tay: foot, Alacritty và Kitty trên Hyprland (máy ảo) và niri, ứng dụng Flatpak dùng nền GNOME 40, 41 và 42.

## Giới hạn đã biết

- Mọi phép thử chạy trên màn hình ảo, chưa có GPU thật.
- Tên trần trùng với cách gõ Telex, như `vans.com`, `vans.txt` hoặc `vans_count`, vẫn được hiểu là tiếng Việt. Trong Chromium và trên KDE Plasma, phần trước dấu chấm của email như `ddawng.nhaapj@` vẫn giữ dấu. Tắt bộ gõ bằng Ctrl+Space khi gõ chúng.
- Trên Sway và labwc, ứng dụng GTK đời cũ tắt trợ năng cần Ctrl+Shift+Space để gõ tiếng Việt.
- Terminal của VS Code có thể sai chữ khi máy quá tải (sáu cửa sổ VS Code cùng lúc trên bốn nhân, không GPU).
- Trên X11, ứng dụng GTK 4 bản Snap và ứng dụng Snap dựng bằng Qt 5 đời cũ (như FeatherPad) chưa gõ được tiếng Việt.
- Trên X11, Firefox bản Snap và Flatpak chưa sửa được dấu của từ đã gõ xong.
- KDE Plasma khi trình quản lý cửa sổ gần như đứng hẳn: vài phím gõ ngay sau Tab có thể bị đảo thứ tự hoặc mất.
