# Ứng dụng và môi trường desktop

[Trang chính](../README.md) · [Cài đặt và tùy chỉnh](su-dung.md) · [Bằng chứng kiểm thử](doi-chieu.md)

Cách NBoard gửi chữ cho ứng dụng phụ thuộc vào phiên X11 hay Wayland và cách đóng gói ứng dụng, chẳng hạn Snap hoặc Flatpak. Hãy thử trong ô văn bản thường trước. Nếu gõ được “tiếng” nhưng không đổi được “dầu” thành “đầu” sau khi di chuyển con trỏ, ô đó có thể chỉ hỗ trợ [soạn tạm](su-dung.md#sửa-chữ).

## Mở riêng một ứng dụng

Khi NBoard đã cài và đang bật, chọn lệnh phù hợp trong terminal. Thay `nboard` bằng `~/.local/bin/nboard` nếu cần. Các lệnh này chỉ đặt môi trường cho tiến trình được mở. Nếu ứng dụng dùng lại tiến trình cũ, hãy thoát hẳn rồi thử lại.

```sh
nboard run xed --standalone
nboard run firefox --no-remote -P
nboard qt kate -n
nboard xim xed --standalone
```

- **GTK 2, 3 và 4** dùng mô-đun NBoard. `nboard editor` hoặc mục **NBoard Telex** mở xed. Có xử lý riêng cho WebKitGTK 6 trên GTK 4 và terminal VTE.
- **LibreOffice Writer** có bộ đệm phím riêng. NBoard phối hợp thao tác ghi với Backspace và gửi Space như phím thường để AutoCorrect có thể hoạt động.
- **Qt 5 và 6** có thể dùng `nboard-qt` qua giao thức IBus. Đường này trên X11 cần `libgio-2.0.so.0`, `dbus-daemon` và plugin IBus của Qt. Plugin Qt 5.9 cũ từng không đọc được địa chỉ máy chủ riêng. Chưa xác minh lại. Nếu Ctrl+Space chỉ bật tiếng Việt cho từ sau, kiểm tra ứng dụng có báo đúng con trỏ và văn bản hay không.

## Chromium và Electron

Trên X11, mô-đun GTK có thể dùng cây trợ năng ATK để đọc chữ và kiểm tra vùng chọn trước khi sửa. Nếu trình duyệt không cung cấp cây này, NBoard có thể soạn tạm. Khi đó, từ trước dấu chấm có thể đã được ghi trước khi NBoard nhận ra [tên miền hoặc email](doi-chieu.md#tên-miền-và-email).

Thoát hẳn Chromium. Khi đã đặt NBoard làm mặc định, thử yêu cầu cây trợ năng cho lần mở này.

```sh
ACCESSIBILITY_ENABLED=1 chromium
```

Hoặc mở riêng Chromium bằng NBoard và yêu cầu trình duyệt bật trợ năng. Cờ này có thể làm tăng mức dùng tài nguyên trên trang lớn.

```sh
~/.local/bin/nboard run chromium --gtk-version=3 --force-renderer-accessibility
```

Kiểm tra lại trong ô nhập thật. Có cây trợ năng chưa đủ để đảm bảo mọi trang hỗ trợ sửa chữ. NBoard có xử lý gợi ý trên thanh địa chỉ, trang tự xóa ô khi bấm Space và chuyển ô bằng Tab. Khi trang treo nhiều giây, vài phím ngay sau Tab vẫn có thể mất. Trên đường ATK của Chromium và VS Code, chữ chờ xác nhận có thể bị bỏ khi hết thời gian chờ. Ngưỡng cho hàng đợi là 4 giây, các trường hợp khác có thể ngắn hơn.

## VS Code

Nếu trình soạn thảo không báo chữ, NBoard có thể soạn tạm. Để yêu cầu trợ năng, sau khi cài NBoard, chạy `make vscode` trong thư mục mã nguồn rồi thoát hẳn VS Code và mở lại. Lệnh dùng [script Python](../scripts/vscode.py) để tạo lối mở cho tài khoản hiện tại, không cài tiện ích mở rộng. Gỡ bằng `make vscode-remove` rồi mở lại.

Mặc định là `code`. Với bản khác, chỉ rõ `CODE=code-insiders`, `CODE=code-oss` hoặc `CODE=codium` ở cả hai lệnh, chẳng hạn `make vscode CODE=codium` và `make vscode-remove CODE=codium`.

Có xử lý riêng khi IntelliSense mở. Trong terminal tích hợp, chữ có thể đến chậm hoặc sai khi máy quá tải. Trên X11, NBoard có thể giữ Enter để chờ xterm.js nhận đủ chữ, rồi bỏ Enter nếu không xác nhận được. **Kiểm tra cả dòng lệnh và việc lệnh đã chạy hay chưa trước khi nhấn lại.**

## Firefox

Trên GTK, Firefox có thể báo vị trí con trỏ cũ sau khi đổi dấu. NBoard theo dõi vị trí sau lần sửa cho tới khi con trỏ hoặc nội dung thay đổi. Thử bấm vào giữa “đây”, gõ `f` rồi `z` để kiểm tra “đầy” rồi “đây”. Khả năng này phụ thuộc đường nhập, đặc biệt trên [KDE](#kde-plasma), [Snap và Flatpak](#flatpak-và-snap). Các bản dùng cùng công nghệ như Thunderbird cần thử riêng.

## XIM và terminal

XIM dành cho ứng dụng X11 thực sự dùng giao thức này. Cần locale UTF-8. Nếu dùng locale `C`, Xlib có thể bỏ chữ có dấu. GTK 3 trên Fedora và openSUSE có thể cần `gtk3-immodule-xim`. Chưa thể suy ra mức hỗ trợ của Alacritty, WezTerm, kitty, xterm, Emacs, Java hay Wine chỉ từ việc chúng chạy trên X11.

XIM thuần thiếu văn bản quanh con trỏ và thông tin ô mật khẩu. Bấm vào từ cũ rồi thêm dấu có thể chỉ chèn phím vừa gõ. Khi mở GTK 3 bằng `nboard xim`, mô-đun đi kèm có thể cung cấp từ trước con trỏ. Zed có cách riêng bên dưới.

**Tránh nhập dữ liệu nhạy cảm qua XIM.** Trong terminal, NBoard chỉ theo dõi được một phần dòng đã gõ qua nó. Lịch sử lệnh, chương trình toàn màn hình và chế độ ẩn chữ có thể không được nhận diện đúng. VTE có thể nhận ra một số dòng ẩn trên x86-64 và ARM64. Tắt chuyển đổi bằng Ctrl+Space trước khi nhập mật khẩu. Ctrl+Space không ngắt kết nối bộ gõ. Trong ô chưa được nhận diện là nhạy cảm, NBoard có thể giữ tạm các phím trong bộ nhớ để khôi phục chữ khi bật lại.

### Zed

Nếu cài Zed sau NBoard, chạy `nboard zed`. Lệnh thêm khối đánh dấu cho Ctrl+Alt+Shift+F12 vào `~/.config/zed/keymap.json`. Khi sửa sau một lần di chuyển con trỏ, NBoard có thể yêu cầu Zed chọn từ trước con trỏ rồi đọc vùng chọn X11 **PRIMARY** một lần. Nội dung dán bằng nút chuột giữa có thể thay đổi. Cách này không áp dụng trong terminal và chế độ lệnh Vim của Zed. Dùng `nboard zed remove` để gỡ và ngăn tự thêm lại khi nâng cấp.

## Flatpak và Snap

`nboard default` đăng ký `org.freedesktop.portal.IBus` cho tài khoản nếu có thể. `nboard-qt --portal` phục vụ các ứng dụng dùng cổng này. Nếu vừa cài Flatpak hoặc Snap sau NBoard, chạy lại `nboard default` để thiết lập tự khởi động cho Qt. Nếu dịch vụ khác đang giữ cổng, có thể cần đăng nhập lại.

- **Flatpak** thường không cần đặt biến thủ công. GTK 3 qua cổng có thể không báo vùng chọn, khiến phím dấu sửa nhầm chữ khi gõ đè. Nếu trước đây tự ép `GTK_IM_MODULE=xim` cho mọi Flatpak, chỉ dùng `flatpak override --user --unset-env=GTK_IM_MODULE` khi muốn bỏ lựa chọn chung đó.
- **Flatpak trên Sway** với GTK cũ không báo loại ô có thể được NBoard thêm `GTK_IM_MODULE=ibus` trong tệp riêng của ứng dụng dưới `~/.local/share/flatpak/overrides/`. Mở lại ứng dụng để có hiệu lực. NBoard bỏ qua tệp đã đặt biến này và `nboard rollback` gỡ phần do NBoard thêm.
- **Snap trên X11** phụ thuộc mô-đun IBus có trong gói. GTK 4 như GNOME Text Editor và Qt 5 cũ như FeatherPad từng không gõ được, chưa có kết quả xác minh đã khắc phục. Kết quả với Firefox, Chromium và QOwnNotes trong [máy ảo Ubuntu](doi-chieu.md#phạm-vi-thử-nghiệm-trước-đây) chỉ áp dụng cho cấu hình đó.
- **Firefox Snap và Flatpak trên X11** có thể phải soạn tạm và chưa sửa được dấu của từ đã ghi. Đừng dùng kết quả Firefox chạy trực tiếp để suy ra khả năng của hai bản này.

## Wayland

[Đặt NBoard làm mặc định](su-dung.md#đặt-mặc-định) trước. Trên đường nhập qua GNOME Shell hoặc `nboard-wayland`, dùng thiết lập chung thay vì phụ thuộc cấu hình theo ứng dụng. GTK và giao thức Wayland v1 có thể yêu cầu soạn tạm không trang trí, nhưng ứng dụng vẫn có thể vẽ gạch chân.

### GNOME

`nboard-qt --gnome` phục vụ giao thức IBus của GNOME Shell. Không cần thêm nguồn nhập hoặc chạy daemon IBus riêng. Khi NBoard thay daemon trong phiên, các bộ gõ IBus khác tạm ngừng. Dùng `nboard rollback` để trả lại lựa chọn trước.

Với systemd, NBoard cài dịch vụ người dùng trong `~/.config/systemd/user`. Qt 5 và Qt 6 trước 6.7 có thể cần đăng nhập lại để nhận `QT_IM_MODULE`. Không có systemd, NBoard dùng mục tự khởi động. Ứng dụng không báo chữ như một số terminal có thể phải soạn tạm.

### KDE Plasma

Chọn **NBoard Telex (Wayland)** trong **System Settings → Virtual Keyboard** nếu chưa được chọn tự động, rồi đăng nhập lại. Với Chromium chạy trực tiếp trên Wayland, có thể thử lệnh sau.

```sh
chromium --ozone-platform=wayland --enable-wayland-ime --wayland-text-input-version=3
```

Khi KWin nhận chữ hoặc vị trí con trỏ chậm, Firefox và Chromium có thể phải soạn tạm. Trong Firefox, nếu gõ dồn ngay sau Tab (dưới 45 ms mỗi phím), vài phím đầu có thể được chuyển nguyên dạng để tránh đổi dấu trong ô mật khẩu. Khi KWin gần như đứng hẳn, phím sau Tab có thể đảo thứ tự hoặc mất. Chờ ô mới nhận tiêu điểm. [Các ca còn lỗi](doi-chieu.md#ứng-dụng-chậm-và-chuyển-ô) còn gồm gõ nhanh trong GTK 3 và Firefox xóa ô chậm sau Enter.

### Sway, Hyprland, niri, labwc, river và COSMIC

| Môi trường | Tệp dưới thư mục cấu hình, mặc định là `~/.config` |
| --- | --- |
| Sway | `sway/config` |
| Hyprland | `hypr/hyprland.lua` hoặc `hypr/hyprland.conf` |
| niri | `niri/config.kdl` |
| labwc (từ 0.7.2 theo hướng dẫn cũ) | `labwc/autostart` |
| river | `river/init` |
| COSMIC | `autostart/nboard-wayland.desktop` |

Hyprland, niri và river cần tệp cấu hình có sẵn. Với Hyprland và niri, đăng nhập một lần để tạo tệp rồi chạy lại `nboard default`. NBoard thêm khối đánh dấu hoặc mục tự khởi động. Nếu tệp là liên kết tượng trưng hoặc đường dẫn chương trình cần đặt trong dấu nháy, xem chỉ dẫn thêm thủ công in ra khi chạy lệnh.

Chỉ một bộ gõ có thể giữ bàn phím qua giao thức này tại một thời điểm. Kiểm tra bộ gõ khởi động trước nếu NBoard tự thoát. Với môi trường khác hỗ trợ `input-method-v2` và `virtual-keyboard-v1`, có thể cho chạy `~/.local/share/nboard-rust/nboard-wayland` lúc đăng nhập. GTK thường dùng `GTK_IM_MODULE=wayland`. Để khởi động bộ gõ cùng Chromium và hỗ trợ sửa từ bằng chuột, có thể dùng lệnh sau khi chưa có bộ gõ nào giữ bàn phím trong phiên đó.

```sh
"${XDG_DATA_HOME:-$HOME/.local/share}/nboard-rust/nboard-wayland" --v2 --chromium
```

### Ô không báo rõ loại

Chromium và một số bản GTK có thể không báo đủ văn bản hoặc không cho biết ô đang ẩn chữ. NBoard có thể hỏi dịch vụ trợ năng AT-SPI, kiểm tra phản hồi sau phím đầu tiên hoặc dùng dấu cách soạn tạm để yêu cầu GTK báo lại vị trí con trỏ.

- Nếu thiếu dịch vụ `org.a11y.Bus` của hệ thống và có môi trường phù hợp, `nboard default` có thể đăng ký dịch vụ dự phòng D-Bus cho cùng tài khoản. Ứng dụng đã bỏ qua trợ năng có thể cần mở lại. `nboard rollback` dừng và gỡ dịch vụ dự phòng.
- Trên GTK 3.24.33 và 3.24.34, mô-đun GTK có thể kết nối trợ năng **kể cả khi đặt `NO_AT_BRIDGE=1`**. Với GTK 4.6.2 ẩn chữ hoặc Firefox không có trong dịch vụ trợ năng, NBoard có thể gửi nguyên chữ đầu tiên rồi kiểm tra chữ có hiện ra không.
- Theo các thử nghiệm trước, Hyprland và niri có thể chuyển tiếp phản hồi muộn của GTK cũ. Trên Sway và labwc, nếu không xác định được loại ô, NBoard có thể để nguyên phím. **Chỉ khi chắc chắn là ô văn bản thường**, lúc đang bật tiếng Việt, bấm **Ctrl+Shift+Space** để cho phép chuyển đổi trong ô này. Quyền hết ở lần kích hoạt ô tiếp theo.
- Trên Sway, Hyprland và niri, NBoard có thể nhận diện tiến trình của cửa sổ để tránh kiểm tra GTK với chương trình không dùng GTK. Khi sửa chữ NFD qua trợ năng, ứng dụng cần hỗ trợ di chuyển và xóa từng cụm chữ. Nếu con trỏ nằm giữa chữ cái và dấu của chính nó, NBoard có thể để nguyên phím.

### Weston

Với Weston có `zwp_input_method_v1`, thêm thủ công vào `weston.ini`. Thay `TEN_BAN` và đường dẫn nếu đã đổi thư mục dữ liệu. Ghi nhận thử trước đây là Weston 13 với desktop-shell.

```ini
[input-method]
path=/home/TEN_BAN/.local/share/nboard-rust/nboard-wayland --backspace
```
