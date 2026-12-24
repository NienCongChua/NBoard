<p align="center">
  <img src="assets/logo.svg" width="112" height="112" alt="Logo NBoard">
</p>

<h1 align="center">NBoard</h1>

<p align="center">
  <b>Bộ gõ tiếng Việt Telex cho Linux, viết bằng Rust</b><br>
  Gõ thẳng vào ô nhập, sửa được từ đã gõ, cài bằng một lệnh, không cần sudo.
</p>

<p align="center">
  <a href="https://github.com/NienCongChua/NBoard/releases/latest"><img alt="Bản phát hành" src="https://img.shields.io/github/v/release/NienCongChua/NBoard?style=flat-square&label=b%E1%BA%A3n%20ph%C3%A1t%20h%C3%A0nh&color=da251d"></a>
  <a href="LICENSE"><img alt="Giấy phép MITNC-1.0" src="https://img.shields.io/badge/gi%E1%BA%A5y%20ph%C3%A9p-MITNC--1.0-blue?style=flat-square"></a>
  <img alt="Rust 1.74 trở lên" src="https://img.shields.io/badge/Rust-1.74%2B-orange?style=flat-square&logo=rust">
  <img alt="Linux" src="https://img.shields.io/badge/n%E1%BB%81n%20t%E1%BA%A3ng-Linux-lightgrey?style=flat-square&logo=linux&logoColor=white">
  <img alt="X11 và Wayland" src="https://img.shields.io/badge/X11%20%7C%20Wayland-h%E1%BB%97%20tr%E1%BB%A3-green?style=flat-square">
</p>

<p align="center">
  <a href="#cài-đặt">Cài đặt</a> ·
  <a href="#cách-gõ">Cách gõ</a> ·
  <a href="#ứng-dụng-được-hỗ-trợ">Ứng dụng</a> ·
  <a href="#đổi-qua-lại-với-ibus-hoặc-fcitx-5">IBus và Fcitx</a> ·
  <a href="#giới-hạn-đã-biết">Giới hạn</a> ·
  <a href="#đóng-góp">Đóng góp</a>
</p>

<p align="center">
  <img src="assets/demo.svg" width="640" alt="Gõ Ddaay laf tieengs Vieetj được Đây là tiếng Việt">
</p>

## Cài đặt nhanh

Mở terminal và chạy lệnh sau bằng tài khoản thường, không dùng sudo:

```sh
curl -fsSL https://raw.githubusercontent.com/NienCongChua/NBoard/main/install.sh | sh
```

Lệnh tự chọn gói hợp với máy, kiểm tra SHA-256, cài vào `~/.local` và đặt NBoard làm bộ gõ mặc định. Sau đó **đăng xuất rồi đăng nhập lại** là có thể gõ tiếng Việt. Máy không có `curl` có thể dùng lệnh sau:

```sh
wget -qO- https://raw.githubusercontent.com/NienCongChua/NBoard/main/install.sh | sh
```

Đặt `NBOARD_NO_DEFAULT=1` trước `sh` nếu chỉ muốn cài mà giữ nguyên bộ gõ hiện tại.

<details>
<summary><b>English summary</b></summary>
<br>

NBoard is a Vietnamese Telex input method for Linux, written in Rust with no third-party crates. It commits text directly into the field as you type, and it can re-edit an existing word when the application reports the surrounding text. It supports GTK 2/3/4, Qt 5/6, Chromium and Electron, Firefox, VS Code, XIM applications such as Zed, and the Wayland input method protocols of KWin, Sway and Weston. Install it for the current user with the command above; it needs no root access and can be rolled back with `~/.local/bin/nboard rollback`.

</details>

## Tính năng

- Telex đầy đủ: dấu thanh, dấu mũ, dấu râu, chữ đ, chữ hoa và các từ viết tắt như HĐQT.
- Ghi chữ thẳng vào ô nhập. Sửa lại từ đã gõ khi ứng dụng báo chữ quanh con trỏ.
- Giữ chính tả tiếng Anh khi chuỗi phím không phải tiếng Việt hợp lệ, ví dụ `windows`.
- Hủy dấu bằng cách gõ lặp phím, sửa lỗi bấm nhầm phím cạnh nhau sau Backspace.
- Hỗ trợ GTK, Qt, Chromium, Electron, Firefox, VS Code, terminal VTE, LibreOffice, WebKitGTK và ứng dụng X11 dùng XIM.
- Hỗ trợ Wayland qua KWin, Sway và Weston.
- Dùng chung máy với IBus hoặc Fcitx 5, đổi bằng cài đặt Input Method của hệ thống hoặc lệnh `nboard use`.
- Cài theo tài khoản, không cần sudo, hoàn tác được.
- Không đọc clipboard, không nghe phím toàn hệ thống, không gửi dữ liệu lên mạng.
- Không phụ thuộc crate bên ngoài. Biên dịch với Rust 1.74 trở lên.

## Cài đặt

Cách nhanh nhất là [lệnh cài một dòng](#cài-đặt-nhanh) ở trên. Các mục dưới đây dành cho người muốn tự chọn gói hoặc tự biên dịch.

### Từ gói phát hành

Trang [Releases](https://github.com/NienCongChua/NBoard/releases/latest) có gói đồ họa `x86_64-linux-gnu` cho máy x86-64 có glibc 2.34 trở lên, như Ubuntu 22.04, Debian 12, Linux Mint 21, Fedora 35 và các bản mới hơn. Gói có đuôi `-cli` chỉ chứa chương trình chuyển văn bản dòng lệnh, dựng tĩnh cho x86-64, i686, AArch64 và ARMv7. Với các máy khác, lệnh cài một dòng tự biên dịch từ mã nguồn khi đã có Rust.

1. Tải gói hợp với máy và tệp `SHA256SUMS`.
2. Kiểm tra toàn vẹn bằng `sha256sum -c --ignore-missing SHA256SUMS`.
3. Giải nén vào một thư mục trống. Giữ năm tệp `nboard`, `nboard-qt`, `nboard-xim`, `nboard-wayland` và `libnboard_gtk.so` cạnh nhau.
4. Trong thư mục đó, chạy lệnh sau bằng tài khoản thường.

~~~sh
./nboard install
~/.local/bin/nboard status
~~~

Trình cài kiểm tra kiến trúc, loại tệp và thư viện C trước khi chép. Chương trình được đặt ở `~/.local/bin/nboard` và thư mục `nboard-rust` dưới `XDG_DATA_HOME` (mặc định `~/.local/share`).

### Từ mã nguồn

Cần Rust 1.74 trở lên, Cargo, trình liên kết C của hệ thống, `libX11.so.6`, `libwayland-client.so.0` và `libxkbcommon.so.0`. Máy chỉ dùng X11 có thể bỏ phần Wayland bằng `--exclude nboard-wayland`.

~~~sh
git clone https://github.com/NienCongChua/NBoard.git
cd NBoard
cargo build --workspace --release --locked --offline
./target/release/nboard install
~~~

Lệnh `make install` làm hai bước trên trong một lần. Bản tự biên dịch có thể cần glibc mới hơn bản trong gói phát hành.

### Đặt làm bộ gõ mặc định

Với LightDM và các phiên X11 có đọc `~/.xsessionrc`, chạy lệnh sau rồi đăng xuất và đăng nhập lại.

~~~sh
~/.local/bin/nboard default
~~~

Lệnh này sao lưu `~/.xsessionrc` vào `nboard-rust/login-backup` rồi thêm một khối cấu hình có đánh dấu. Sau khi đăng nhập lại, ứng dụng GTK dùng mô-đun NBoard, ứng dụng Qt dùng `nboard-qt` và ứng dụng XIM dùng `nboard-xim`. Trong terminal mới, `echo $GTK_IM_MODULE` sẽ in `nboard`.

Trình cài không sửa `/etc/environment`, không gỡ gói của hệ thống và không cần sudo. Nếu chỉ muốn thử mà không đặt mặc định, mở mục **NBoard Telex** trong menu ứng dụng, hoặc dùng [lệnh mở từng ứng dụng](#mở-từng-ứng-dụng-bằng-nboard).

### Hoàn tác và gỡ cài đặt

| Mục đích | Lệnh |
| --- | --- |
| Xem trạng thái | `~/.local/bin/nboard status` |
| Tắt NBoard, bỏ cấu hình mặc định và trả lại bộ gõ cũ | `~/.local/bin/nboard rollback` |
| Bật lại chế độ đã chọn trước đó | `~/.local/bin/nboard enable` |
| Gỡ chương trình và lối mở | `~/.local/bin/nboard uninstall` |

Menu ứng dụng cũng có mục **NBoard – Tắt bộ gõ** và **NBoard – Bật lại Telex**. Thay đổi chế độ mặc định có hiệu lực sau khi đăng nhập lại.

## Cách gõ

| Phím | Kết quả |
| --- | --- |
| <kbd>s</kbd> <kbd>f</kbd> <kbd>r</kbd> <kbd>x</kbd> <kbd>j</kbd> | sắc, huyền, hỏi, ngã, nặng |
| <kbd>z</kbd> | bỏ dấu thanh |
| <kbd>a</kbd><kbd>a</kbd> <kbd>a</kbd><kbd>w</kbd> <kbd>e</kbd><kbd>e</kbd> <kbd>o</kbd><kbd>o</kbd> <kbd>o</kbd><kbd>w</kbd> <kbd>u</kbd><kbd>w</kbd> <kbd>d</kbd><kbd>d</kbd> | â ă ê ô ơ ư đ |
| <kbd>Ctrl</kbd> + <kbd>Space</kbd> | bật hoặc tắt Telex |

Một số ví dụ:

| Thao tác | Kết quả |
| --- | --- |
| `ddaauf soong` | đầu sông |
| `muaw`, `chuaw`, `luuw`, `cuuws` | mưa, chưa, lưu, cứu |
| `HDDQT`, `ddc`, `DDH` rồi Space | HĐQT, đc, ĐH |
| `daauf`, Space, Backspace, `d` | đầu |
| `vieet`, Space, Backspace, `j` | việt |
| `tir`, Backspace, `eengs` | tiếng |
| Bấm chuột ngay sau “dầu” trong “mua dầu ăn”, gõ `d` rồi `s` | mua đầu ăn, mua đấu ăn |
| `windows` rồi Space | windows |
| `a`, `s`, `s`, `s` | a, á, as, ass |
| `w`, `ww`, `www` | ư, w, www |
| `asssistant`, `cofffee` | assistant, coffee |

Space bắt đầu từ mới. Để sửa lại từ vừa gõ, xóa khoảng trắng sau từ hoặc đặt con trỏ sát từ đó.

Khi một phím thanh vừa được dùng để hủy dấu, NBoard không khôi phục phím đó nếu gõ tiếp cùng ký tự. Vì vậy từ tiếng Anh có hai chữ cái giống nhau trùng phím thanh, như `Massachusetts`, có thể mất một chữ khi gõ nguyên văn. Hãy gõ thêm một lần phím đó, hoặc tắt Telex bằng Ctrl+Space.

Backspace xóa một ký tự trên màn hình. Nếu xóa một phím thanh bấm nhầm rồi gõ tiếp, NBoard xét tối đa 12 phím của từ đó để ghép lại, ví dụ `tir`, Backspace, `eengs` cho “tiếng” vì `r` nằm cạnh `e` trên bàn phím QWERTY.

## Đổi qua lại với IBus hoặc Fcitx 5

NBoard có thể nằm chung máy với IBus (ví dụ ibus-bamboo) hoặc Fcitx 5 (ví dụ fcitx5-unikey). Trên Linux Mint, Ubuntu và Debian, lựa chọn bộ gõ được lưu trong `~/.xinputrc` bằng im-config. Cài đặt **Input Method** của Linux Mint cũng ghi vào tệp này. Khi đăng nhập, NBoard đọc tệp đó:

- Chọn **None**, hoặc chưa chọn gì: NBoard là bộ gõ mặc định.
- Chọn IBus, Fcitx 5 hoặc bộ gõ khác: NBoard không đặt biến môi trường nào, để im-config bật bộ gõ đã chọn.

Cũng có thể đổi bằng lệnh. Lệnh kiểm tra bộ gõ đã được cài trước khi đổi.

~~~sh
~/.local/bin/nboard use ibus
~/.local/bin/nboard use fcitx5
~/.local/bin/nboard use nboard
~/.local/bin/nboard use
~~~

Lệnh cuối cho biết lựa chọn hiện tại và các bộ gõ im-config tìm thấy. Khi `nboard default` hoặc `nboard use nboard` thay một bộ gõ đã chọn trước đó, NBoard ghi nhớ bộ gõ ấy để `nboard rollback` trả lại.

Ứng dụng chỉ chọn bộ gõ lúc khởi động, nên việc đổi có hiệu lực sau khi đăng nhập lại. Khi đang dùng IBus hoặc Fcitx 5, vẫn có thể mở riêng một ứng dụng bằng NBoard với `nboard run`. im-config không xử lý được thư mục nhà có khoảng trắng, nên trong trường hợp đó NBoard từ chối đổi và đề nghị sửa `~/.xinputrc` bằng tay. Các bản Linux không dùng im-config, như Fedora hay Arch, không đọc `~/.xinputrc`.

## Ứng dụng được hỗ trợ

| Nhóm ứng dụng | Cách NBoard nhận phím | Đã thử |
| --- | --- | --- |
| GTK 2, 3, 4 (xed, gedit, LibreOffice) | Mô-đun GTK của NBoard | xed, LibreOffice Writer và Calc 24.2 |
| Chromium, Electron | Mô-đun GTK và giao diện trợ năng ATK | Chromium 152 |
| Firefox, Thunderbird | Mô-đun GTK | Firefox 152 |
| VS Code | Mô-đun GTK và ATK, sau `make vscode` | VS Code 1.125.1 |
| Terminal VTE (GNOME Terminal, xfce4-terminal) | Mô-đun GTK | xfce4-terminal |
| WebKitGTK 6 | Mô-đun GTK 4 | WebKitGTK 6 |
| Qt 5, Qt 6 | `nboard-qt`, máy chủ giao thức IBus riêng | Qt 5.15, Qt 6.12 |
| Zed, terminal X11, Emacs, Java, Wine | XIM qua `nboard-xim` | Zed 1.18.1, xed qua XIM |

Các phép thử trên dùng X11, gõ ở nhiều tốc độ từ 0 đến 120 ms mỗi phím, có lượt chạy khi CPU bận và khi ứng dụng bị đóng băng ngẫu nhiên giữa lúc gõ. Bấm vào từng mục dưới đây để xem ghi chú riêng.

### Mở từng ứng dụng bằng NBoard

Các lệnh sau chỉ thay đổi môi trường của ứng dụng được mở, không ảnh hưởng phiên đăng nhập.

~~~sh
~/.local/bin/nboard run xed --standalone
~/.local/bin/nboard run firefox --no-remote -P
~/.local/bin/nboard qt kate -n
~/.local/bin/nboard xim xed --standalone
~/.local/bin/nboard editor
~/.local/bin/nboard convert 'Tooi yeeu tieengs Vieetj'
~~~

Lệnh `convert` chuyển văn bản Telex sang tiếng Việt, đọc từ tham số hoặc stdin, chạy được trên máy không có giao diện đồ họa.

<details>
<summary><b>Chromium và Electron</b></summary>


NBoard dùng giao diện trợ năng ATK trong tiến trình trình duyệt để đọc chữ và đặt vùng chọn trong ô đang nhập. Bộ gõ kiểm tra vùng chọn trước khi thay chữ và không ghi sang ô khác khi trang đổi tiêu điểm. Trên trang tự xóa ô sau mỗi dấu cách, như các trang luyện gõ, NBoard ghi từng từ ngay khi ô được xóa.

Nếu trình duyệt chưa bật trợ năng cho trang, có thể mở Chromium bằng lệnh sau sau khi đã đóng mọi cửa sổ Chromium. Cờ này có thể làm trình duyệt dùng thêm tài nguyên trên trang lớn.

~~~sh
~/.local/bin/nboard run chromium --gtk-version=3 --force-renderer-accessibility
~~~

Ứng dụng Electron chưa bật trợ năng được gõ bằng chuỗi soạn của GTK. Trong trường hợp đó NBoard không sửa được từ đã ghi.

</details>

<details>
<summary><b>VS Code</b></summary>


Trong thư mục mã nguồn, chạy `make vscode` sau khi đã cài NBoard. Lệnh này tạo lối mở theo tài khoản cho `code`, `code-insiders`, `code-oss` hoặc `codium`, bật cây trợ năng của VS Code để NBoard đọc và sửa được chữ trong trình soạn thảo. Không có tiện ích mở rộng nào được cài. Chạy `make vscode-remove` để trả lại lối mở gốc. Sau mỗi lần đổi, thoát hẳn mọi cửa sổ VS Code rồi mở lại.

Bộ gõ vẫn hoạt động khi danh sách gợi ý từ (IntelliSense) đang mở. Khi VS Code khựng, chữ được giữ lại và hiện ra sau khi VS Code chạy tiếp.

Trong terminal tích hợp của VS Code, chữ có thể hiện chậm hơn khi máy bận. Hãy kiểm tra dòng lệnh trước khi bấm Enter.

</details>

<details>
<summary><b>Firefox</b></summary>


Sau khi NBoard tự xóa chữ để đổi dấu, Firefox có thể báo vị trí con trỏ lệch. NBoard giữ vị trí con trỏ của mình cho tới khi có cú bấm chuột, phím di chuyển con trỏ hoặc trang đổi nội dung ô. Nhờ vậy có thể bấm vào giữa “đây”, gõ `f` để được “đầy”, rồi gõ `z` để trở lại “đây”.

</details>

<details>
<summary><b>LibreOffice</b></summary>


Writer có bộ đệm phím riêng khi phím đến dồn dập, nên NBoard ghi chữ thẳng vào văn bản và giữ thứ tự với các phím Writer tự xử lý như Backspace. Dấu cách vẫn được gửi như phím thường để AutoCorrect hoạt động, ví dụ tự viết hoa đầu câu.

</details>

<details>
<summary><b>Ứng dụng XIM</b></summary>


Zed, Alacritty, WezTerm, kitty, xterm, Emacs, ứng dụng Java và Wine nhận chữ qua XIM khi không dùng mô-đun GTK hoặc Qt. Đã thử Zed 1.18.1 và xed qua XIM. Các ứng dụng còn lại dùng cùng giao thức nhưng chưa được thử riêng.

XIM không cho biết chữ quanh con trỏ. Trong các ứng dụng này, trừ Zed như dưới đây, bấm chuột vào giữa một từ rồi gõ phím dấu sẽ ghi phím đó nguyên dạng. Với ứng dụng GTK 3 mở bằng `nboard xim`, một mô-đun đi kèm cung cấp từ ngay trước con trỏ nên vẫn sửa được từ đó. XIM cũng không báo ô mật khẩu, nên tránh gõ dữ liệu nhạy cảm qua XIM.

</details>

<details>
<summary><b>Zed</b></summary>


Mở Zed từ menu như bình thường. Khi cài trên máy đã có Zed, NBoard tự thêm một phím tắt để sửa dấu được cho từ cũ sau khi bấm chuột hoặc di chuyển con trỏ. Nếu cài Zed sau NBoard, chạy lệnh sau một lần.

~~~sh
~/.local/bin/nboard zed
~~~

Lệnh thêm một khối có đánh dấu vào `~/.config/zed/keymap.json` và giữ nguyên các phím tắt khác. Khi gõ chữ đầu tiên sau lúc di chuyển con trỏ, NBoard bảo Zed chọn từ ngay trước con trỏ, đọc vùng chọn đó một lần rồi thay hoặc bỏ chọn. Vì vậy nội dung dán bằng nút chuột giữa sẽ đổi thành từ đó. Terminal và chế độ lệnh Vim của Zed không dùng cách này. Gỡ bằng `nboard zed remove`.

</details>

<details>
<summary><b>Terminal</b></summary>


NBoard chỉ biết phần chữ đã gõ qua nó trong terminal. Bộ gõ không suy ra được nội dung trong chương trình toàn màn hình hoặc sau khi tải lịch sử lệnh. Khi một chương trình trong terminal tắt hiển thị để nhập mật khẩu, GTK có thể không báo đó là ô mật khẩu. Hãy tắt Telex bằng Ctrl+Space trước khi gõ thông tin bí mật.

</details>

<details>
<summary><b>Flatpak</b></summary>


Ứng dụng Flatpak chạy trong sandbox và không thấy mô-đun GTK của NBoard, nên giữ nguyên phím Telex. Ứng dụng GTK 3 trong Flatpak gõ được qua XIM của NBoard sau lệnh sau. Lệnh chỉ áp dụng cho ứng dụng Flatpak của tài khoản hiện tại.

~~~sh
flatpak override --user --env=GTK_IM_MODULE=xim
~~~

Gỡ bằng `flatpak override --user --unset-env=GTK_IM_MODULE`. Ứng dụng Qt và GTK 4 trong Flatpak chưa được hỗ trợ.

</details>

## Wayland

Trên phiên X11, chỉ cần cấu hình mặc định ở trên. Các mục sau dành cho phiên Wayland. Lệnh cài một dòng không đổi cấu hình Wayland.

<details>
<summary><b>KDE Plasma</b></summary>


Khi gói cài có `nboard-wayland`, NBoard thêm mục **NBoard Telex (Wayland)** vào danh sách bàn phím ảo của KDE. Chọn mục này trong **System Settings → Virtual Keyboard**. Để ngừng dùng, chọn lại mục trước đó. Trình cài không sửa `kwinrc`. Đã thử với KWin 5.27.11.

Ứng dụng cần dùng giao thức nhập liệu Wayland, ví dụ:

~~~sh
chromium --ozone-platform=wayland --enable-wayland-ime --wayland-text-input-version=3
GTK_IM_MODULE=wayland gtk3-demo
~~~

</details>

<details>
<summary><b>GNOME</b></summary>


GNOME Shell không cung cấp giao thức bộ gõ mà NBoard dùng. Trong phiên GNOME, mở ứng dụng GTK bằng `nboard run` và ứng dụng Qt bằng `nboard qt`. Chromium có thể chạy qua XWayland:

~~~sh
GDK_BACKEND=x11 ~/.local/bin/nboard run chromium --ozone-platform=x11 --gtk-version=3
~~~

Đã thử với GNOME Shell 46 và Mutter 46.2.

</details>

<details>
<summary><b>Sway</b></summary>


Chế độ này cần giao thức `zwp_input_method_manager_v2` và đã được thử với Sway 1.9. Chạy bộ gõ trong một terminal của phiên Sway và giữ tiến trình hoạt động khi gõ. Dừng bằng Ctrl+C.

~~~sh
~/.local/share/nboard-rust/nboard-wayland --v2
~~~

Ứng dụng GTK dùng `GTK_IM_MODULE=wayland`. Lệnh `nboard-wayland --v2 --chromium` khởi động cả bộ gõ và một tiến trình Chromium có hỗ trợ sửa từ bằng chuột.

</details>

<details>
<summary><b>Weston</b></summary>


Với Weston có giao thức `zwp_input_method_v1`, thêm mục sau vào `weston.ini`, thay `TEN_BAN` bằng tên tài khoản. Đã thử Weston 13 với desktop-shell.

~~~ini
[input-method]
path=/home/TEN_BAN/.local/share/nboard-rust/nboard-wayland --backspace
~~~

</details>

## Giới hạn đã biết

- Telex là bộ quy tắc, không có từ điển. Một chuỗi tiếng Anh trùng với cách gõ tiếng Việt hợp lệ có thể bị chuyển đổi.
- Khả năng sửa lại từ đã gõ phụ thuộc việc ứng dụng có báo chữ quanh con trỏ hay không.
- Khi trình duyệt hoặc VS Code không trả lời quá 4 giây, phần chữ đang chờ xác nhận có thể bị bỏ để tránh ghi nhầm sang ô khác.
- Gói dựng sẵn hiện có cho x86-64 với glibc 2.34 trở lên. Kiến trúc khác, musl và glibc cũ hơn cần biên dịch từ mã nguồn, lệnh cài một dòng làm việc này khi máy có Rust.
- Ứng dụng Flatpak cần cấu hình riêng như trên. Chưa thử Snap.
- Plugin Qt 5.9 cũ không đọc địa chỉ máy chủ riêng của NBoard.
- Giao diện được thử trên X11 với Linux Mint 22 và trong các phiên Wayland lồng. Lõi và dòng lệnh được thử trong Docker với Alpine 3.21, Debian 12 và Debian 13. Các bản trước đã được thử trên ARM qua QEMU. Chưa thử trên máy ARM hoặc i686 thật, cũng như phiên GNOME hoặc KDE Wayland độc lập.

## Phát triển

### Cấu trúc mã nguồn

| Thư mục | Nội dung |
| --- | --- |
| `src/` | Lõi Telex (`telex.rs`, `lib.rs`), trình cài đặt và dòng lệnh |
| `gtk/` | Mô-đun GTK, gồm đường ATK cho Chromium và nhánh riêng cho WebKitGTK |
| `qt/` | `nboard-qt`, máy chủ giao thức IBus cho Qt |
| `xim/` | `nboard-xim`, máy chủ XIM |
| `wayland/` | `nboard-wayland` cho KWin, Sway và Weston |
| `tests/` | Kiểm thử lõi và kiểm thử giao diện trên màn hình ảo |
| `examples/` | Công cụ đóng gói (`package.rs`) và đo tốc độ (`bench.rs`) |
| `scripts/` | `vscode.py` cho `make vscode` |

### Biên dịch và kiểm thử

~~~sh
make all          # biên dịch bản release
make test         # kiểm thử workspace
make check        # cargo fmt và Clippy với -D warnings
make stress       # kiểm thử tải của lõi
make bench        # đo thời gian xử lý mỗi phím
~~~

Kiểm thử giao diện chạy trên Xvfb với thư mục nhà tạm và không đụng tới phiên đang dùng. Chúng cần GTK 3, libX11, libXtst, xvfb-run, xauth, dbus-run-session, xwininfo và xclip.

| Lệnh | Phạm vi |
| --- | --- |
| `make integration` | GTK và XIM, cài đặt, đổi bộ gõ, hoàn tác |
| `make browser` | Chromium: ô trên trang, thanh địa chỉ, gợi ý URL |
| `make browser-startup` | Chromium lúc vừa khởi động |
| `make typing-test` | Trang tự xóa ô sau dấu cách, từ 0 đến 120 ms mỗi phím |
| `make browser-suggest` | Chromium: ô `contenteditable` và ô tìm kiếm có gợi ý |
| `make firefox` | Firefox, gồm trang treo 145 ms và sửa dấu giữa từ |
| `make firefox-bar` | Thanh địa chỉ Firefox khi tự điền tên miền |
| `make office` | LibreOffice Writer: phím đến dồn, Backspace, AutoCorrect |
| `make webkit` | WebKitGTK 6 trên GTK 4 |
| `make code-test` | VS Code với hồ sơ tạm |
| `make code-suggest` | VS Code khi danh sách gợi ý từ đang mở |
| `make wayland`, `make kwin`, `make sway` | Phiên Wayland lồng trong X11 |
| `make dictionary` | Đối chiếu danh sách từ tiếng Anh cục bộ |

Đặt `NBOARD_TEST_TYPING_WORKERS=4` và chạy dưới `taskset -c 0,1` để thử khi CPU bận.

<details>
<summary><b>Dựng gói phát hành</b></summary>


Công cụ `examples/package.rs` kiểm tra kiến trúc ELF, bộ nạp và thư viện C của các bản dựng, rồi đóng gói nhị phân, gói mã nguồn và `SHA256SUMS`. Công cụ cần đủ bản dựng GNU và musl cho bốn kiến trúc, với sysroot glibc cũ và thư viện Alpine. Gói x86-64 của bản 0.2.25 được liên kết với thư viện C của Debian 12 để chỉ yêu cầu glibc 2.34, và được kiểm tra bằng `objdump -T`.

~~~sh
cargo run --offline --locked --example package -- --alpine /duong-dan/den/sysroots
cargo run --offline --locked --example package
~~~

</details>

## Đóng góp

Báo lỗi và đề xuất được tiếp nhận qua mục Issues của kho mã. Để lỗi được xử lý nhanh, xin ghi rõ:

- phiên bản NBoard (`nboard status`) và bản Linux;
- loại phiên (X11 hoặc Wayland) và môi trường desktop;
- tên và phiên bản ứng dụng gặp lỗi;
- chuỗi phím đã gõ, kết quả mong đợi và kết quả thực tế.

Xin không gửi kèm nội dung riêng tư hoặc mật khẩu.

Với pull request, xin giữ các nguyên tắc sau:

- chạy `make check` và `make test`, và kiểm thử giao diện liên quan nếu có thay đổi ở mô-đun ứng dụng;
- thêm kiểm thử tái hiện lỗi trước khi sửa;
- không thêm crate bên ngoài và giữ tương thích Rust 1.74;
- không ghi chữ sang ô khác hoặc ô mật khẩu khi không xác nhận được ô đang nhập.

## Giấy phép

Copyright (c) 2026 Richard. NBoard dùng giấy phép [MITNC-1.0](LICENSE), dựa trên mẫu [the-shop/mitnc](https://github.com/the-shop/mitnc). Giấy phép cho phép sử dụng, sửa đổi và phân phối như giấy phép MIT, trừ các bên bị loại trừ nêu tại Mục 2 của tệp [LICENSE](LICENSE). Rust, thư viện hệ thống và phần mềm chạy cùng giữ giấy phép riêng của chúng.
