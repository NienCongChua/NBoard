## Cài đặt

Chạy lệnh sau bằng tài khoản thường, không dùng sudo. Lệnh cũng nâng cấp từ bản cũ.

```sh
curl -fsSL https://raw.githubusercontent.com/NienCongChua/NBoard/main/install.sh | sh
```

GNOME (Wayland) gõ được ngay. KDE Plasma và X11 cần đăng xuất rồi đăng nhập lại.

## Gói trong bản này

| Gói | Dành cho |
| --- | --- |
| `nboard-0.3.0-x86_64-linux-gnu.tar.gz` | Bộ gõ đầy đủ cho x86-64 có glibc 2.34 trở lên (Ubuntu 22.04, Debian 12, Linux Mint 21, Fedora 35 và mới hơn) |
| `nboard-0.3.0-aarch64-linux-gnu.tar.gz` | **Mới:** bộ gõ đầy đủ cho ARM64, cùng yêu cầu glibc |
| `nboard-0.3.0-*-linux-musl.tar.gz` | **Mới:** bộ gõ đầy đủ cho Alpine và hệ dùng musl, x86-64 và ARM64 |
| `nboard-0.3.0-*-cli.tar.gz` | Chương trình chuyển văn bản dòng lệnh, dựng tĩnh cho x86-64, i686, ARM64 và ARMv7 |
| `SHA256SUMS` | Mã kiểm tra SHA-256 của các gói |

## Có gì mới

- **Sway, Hyprland, niri, labwc, river và COSMIC:** `nboard default` tự cấu hình, `nboard rollback` trả lại như cũ, `nboard doctor` chỉ ra lý do khi chưa gõ được.
- **Flatpak:** gõ được trong ứng dụng GTK 3, GTK 4 và Qt mà không cần `flatpak override`.
- **Snap trên X11:** gõ được trong Firefox bản Snap, như bản có sẵn của Ubuntu.
- **Gõ mượt hơn trên Wayland:** thời gian chờ dựa vào phản hồi của ứng dụng. Trong Chromium trên Sway, 95% số phím hiện trong khoảng 4 ms khi gõ bình thường, trước đây là 14 đến 22 ms.
- **Ứng dụng bỏ qua lệnh xóa chữ:** NBoard tự chuyển ô đó sang gạch chân từ đang gõ thay vì ghi thừa chữ.
- Nhận ra các trình duyệt dựng từ Chromium như Brave, Edge và Vivaldi, kể cả khi thanh địa chỉ đang gợi ý.
- **Trang web và máy chậm:** chữ gõ trước khi trang kịp phản hồi vẫn đúng thứ tự và đúng dấu.

## Lỗi đã sửa

- Firefox 162: thanh địa chỉ gõ `dow` ra `doơ`.
- Fedora và openSUSE: ứng dụng GTK 3 có thể bị sập khi thiếu gói `gtk3-immodule-xim`.
- Chromium: từ đầu tiên ngay sau khi mở trình duyệt không có dấu, và gõ lặp một từ lúc đó bị sai.
- Chromium trên Sway: chữ đứng yên khoảng 1,2 giây sau lần sửa đầu tiên trong ô không báo nội dung.
- Bấm Tab rồi gõ ngay: mật khẩu có thể bị thiếu chữ, đảo chữ hoặc bị thêm dấu.
- GNOME: mật khẩu gõ ở màn hình khóa có thể bị bộ gõ can thiệp, và NBoard không chạy khi máy có hai mã `machine-id`.
- KDE Plasma: Ctrl, Shift hoặc một chữ có thể bị giữ sau khi đã nhả phím.
- GNOME và Sway: đôi khi ghi thừa chữ khi gõ nhanh.

## Đã thử

Tự động trên Debian 12 và 13, Ubuntu 22.04, 24.04 và 26.04, Fedora 45, Arch, openSUSE Tumbleweed và Alpine, cùng Debian 13 và Alpine trên ARM64. Trên các bản này là GTK 3 và XIM, thêm Chromium và Sway ở Debian, Fedora, Arch và openSUSE. Riêng GNOME, KWin, Firefox 153 ESR và 162, LibreOffice, WebKitGTK, VS Code 1.151, Flatpak, Chrome 159, Brave 1.101, Edge 159 và Vivaldi 8.3 được thử trên một máy.

Trong máy ảo Arch, đăng nhập rồi gõ thử trong Plasma và labwc (SDDM), GNOME (GDM), COSMIC (greetd) và Hyprland.

## Giới hạn đã biết

- Mọi phép thử chạy trên màn hình ảo, chưa có GPU thật. niri mới được thử gõ trong container.
- Firefox bản Snap được thử với không gian tệp của Snap, chưa thử dưới AppArmor thật.
- Trên X11, Firefox bản Snap và Flatpak chưa sửa được dấu của từ đã gõ xong.
- KDE Plasma trên máy rất chậm: vài phím gõ ngay sau Tab có thể bị đảo thứ tự hoặc mất.
- Firefox và Chromium trên KDE Plasma (Wayland): từ đang gõ hiện gạch chân cho tới khi gõ xong.
- Chromium khi phím đến dồn dập (4 ms mỗi phím) có thể hiện chữ trễ tới khoảng 0,2 giây, nhưng chữ vẫn đúng.
