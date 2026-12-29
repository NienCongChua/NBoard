<p align="center">
  <img src="assets/logo.svg" width="112" height="112" alt="Logo NBoard">
</p>

<h1 align="center">NBoard</h1>

<p align="center">
  <b>Bộ gõ tiếng Việt Telex và VNI cho Linux, viết bằng Rust</b><br>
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
  <a href="#cài-đặt-kiểu-gõ-và-gõ-tắt">Tùy chỉnh</a> ·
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

Lệnh tự chọn gói hợp với máy, kiểm tra SHA-256, cài vào `~/.local` và đặt NBoard làm bộ gõ mặc định. Trên GNOME (Fedora, Ubuntu, Debian…) với Wayland, gõ được tiếng Việt **ngay trong các ứng dụng đang mở**. Trên KDE Plasma và X11, **đăng xuất rồi đăng nhập lại**. Nếu chưa gõ được, chạy `~/.local/bin/nboard doctor` để biết lý do. Máy không có `curl` có thể dùng lệnh sau:

```sh
wget -qO- https://raw.githubusercontent.com/NienCongChua/NBoard/main/install.sh | sh
```

Đặt `NBOARD_NO_DEFAULT=1` trước `sh` nếu chỉ muốn cài mà giữ nguyên bộ gõ hiện tại.

<details>
<summary><b>English summary</b></summary>
<br>

NBoard is a Vietnamese Telex and VNI input method for Linux, written in Rust with no third-party crates. It commits text directly into the field as you type, and it can re-edit an existing word when the application reports the surrounding text. It supports GTK 2/3/4, Qt 5/6, Chromium and Electron, Firefox, VS Code, XIM applications such as Zed, GNOME Shell on Wayland, and the Wayland input method protocols of KWin, Sway, Hyprland, niri, labwc, river, COSMIC and Weston. Flatpak applications work through the IBus portal. It serves GNOME directly and needs neither the IBus daemon nor Fcitx. Install it for the current user with the command above; it needs no root access and can be rolled back with `~/.local/bin/nboard rollback`.

</details>

## Tính năng

- Telex và VNI đầy đủ: dấu thanh, dấu mũ, dấu râu, chữ đ, chữ hoa và các từ viết tắt như HĐQT.
- Ghi chữ thẳng vào ô nhập. Sửa lại từ đã gõ khi ứng dụng báo chữ quanh con trỏ.
- Nhận ra tiếng Anh bằng danh sách từ và ngữ cảnh: `test case nayf` cho “test case này”, còn `ddi xe bus` và `cho con bus` cho “đi xe bus” và “cho con bú”.
- Giữ nguyên đường dẫn, URL, email, tùy chọn dòng lệnh và tên biến như `getUserById`. Gõ `vans@example.com` thì khi tới `@`, “ván” trở lại thành `vans`. Trong Chromium và trên KDE Plasma (Wayland), phần trước dấu chấm như `ddawng.` trong `ddawng.nhaapj@` vẫn giữ dấu. Tên trần trùng với cách gõ Telex như `vans.com`, `vans.txt` hay `vans_count` được hiểu là tiếng Việt, hãy tắt bộ gõ bằng Ctrl+Space khi gõ chúng.
- Sửa lỗi gõ khi bấm Space: thừa phím (`dduowjcd`), thiếu `n` (`nhuwg`), dính chữ (`coongty`).
- Gõ tắt, nhập được tệp của UniKey và EVKey.
- Cài đặt riêng cho từng ứng dụng, nhớ trạng thái bật tắt, chế độ Vim, và cửa sổ cài đặt.
- Chuyển mã TCVN3 (.VnTime), VNI Windows và Unicode.
- Hủy dấu bằng cách gõ lặp phím, sửa lỗi bấm nhầm phím cạnh nhau sau Backspace.
- Hỗ trợ GTK, Qt, Chromium, Electron, Firefox, VS Code, terminal VTE, LibreOffice, WebKitGTK và ứng dụng X11 dùng XIM.
- Hỗ trợ Wayland trên GNOME, KDE Plasma, Sway, Hyprland, niri, labwc, river, COSMIC và Weston, không cần daemon của IBus hay Fcitx.
- Gõ được trong ứng dụng Flatpak mà không cần tự chạy `flatpak override`.
- Khi ứng dụng bỏ qua lệnh xóa chữ vài lần liên tiếp, NBoard có thể chuyển sang soạn tạm để tránh ghi thừa chữ. Mô-đun GTK thử lại cách ghi trực tiếp khi chuyển ô.
- Khi bật tiếng Việt bằng Ctrl+Space, NBoard có thể đổi `tieengs` thành “tiếng”. Trên Qt, nếu vị trí con trỏ chưa được xác nhận hoặc đã đổi, NBoard chỉ bật tiếng Việt cho lần gõ tiếp theo.
- Tùy chọn: gõ ngắn (`log` → “long”), viết tắt chat, sửa phím gõ ngược hoặc gõ lặp, đoán dấu khi gõ không dấu, ký hiệu LaTeX.
- `nboard doctor` chỉ ra vì sao một máy chưa gõ được.
- Dùng chung máy với IBus hoặc Fcitx 5, đổi bằng cài đặt Input Method của hệ thống hoặc lệnh `nboard use`.
- Cài theo tài khoản, không cần sudo, hoàn tác được.
- Không đọc clipboard, không nghe phím toàn hệ thống, không gửi dữ liệu lên mạng.
- Không phụ thuộc crate bên ngoài. Biên dịch với Rust 1.74 trở lên.

## Cài đặt

Cách nhanh nhất là [lệnh cài một dòng](#cài-đặt-nhanh) ở trên. Các mục dưới đây dành cho người muốn tự chọn gói hoặc tự biên dịch.

### Từ gói phát hành

Trang [Releases](https://github.com/NienCongChua/NBoard/releases/latest) có gói đồ họa `linux-gnu` cho máy x86-64 và ARM64 có glibc 2.34 trở lên, như Ubuntu 22.04, Debian 12, Linux Mint 21, Fedora 35 và các bản mới hơn. Gói có đuôi `-cli` chỉ chứa chương trình chuyển văn bản dòng lệnh, dựng tĩnh cho x86-64, i686, AArch64 và ARMv7. Alpine dùng gói đồ họa `linux-musl`, có cho cả x86-64 và ARM64. Với các máy khác, lệnh cài một dòng tự biên dịch từ mã nguồn khi đã có Rust.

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

Lệnh cài một dòng đã làm bước này. Nếu cài bằng cách khác, chạy lệnh sau.

~~~sh
~/.local/bin/nboard default
~~~

Lệnh tìm các môi trường desktop đang có và chỉ đổi cấu hình của tài khoản này:

| Môi trường | Thay đổi | Có hiệu lực |
| --- | --- | --- |
| GNOME | Một dịch vụ người dùng của systemd ở `~/.config/systemd/user` | Ngay lập tức |
| KDE Plasma (Wayland) | Mục `InputMethod` trong `~/.config/kwinrc`, có lưu lựa chọn cũ | Lần đăng nhập sau |
| Sway, Hyprland, niri, labwc, river | Khối có đánh dấu trong tệp cấu hình đang có của từng chương trình | Ngay lập tức nếu đang ở trong phiên đó, hoặc lần đăng nhập sau |
| COSMIC | Mục tự khởi động trong `~/.config/autostart` | Như trên |
| Flatpak | Dịch vụ D-Bus `org.freedesktop.portal.IBus` của tài khoản này | Ngay lập tức |
| Phiên X11 | Khối có đánh dấu trong `~/.xsessionrc` (Debian, Ubuntu, Mint), `~/.xinputrc` (Fedora) hoặc `~/.xprofile` | Lần đăng nhập sau |

Tệp đăng nhập cũ được sao lưu vào `nboard-rust/login-backup`. Trong phiên X11 sau khi đăng nhập lại, ứng dụng GTK dùng mô-đun NBoard, ứng dụng Qt dùng `nboard-qt` và ứng dụng XIM dùng `nboard-xim`. Trong terminal mới, `echo $GTK_IM_MODULE` sẽ in `nboard:ibus`.

Trình cài không sửa `/etc/environment`, không gỡ gói của hệ thống và không cần sudo. Nếu chỉ muốn thử mà không đặt mặc định, mở mục **NBoard Telex** trong menu ứng dụng, hoặc dùng [lệnh mở từng ứng dụng](#mở-từng-ứng-dụng-bằng-nboard).

### Hoàn tác và gỡ cài đặt

| Mục đích | Lệnh |
| --- | --- |
| Xem trạng thái | `~/.local/bin/nboard status` |
| Tìm lý do chưa gõ được | `~/.local/bin/nboard doctor` |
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
| <kbd>Ctrl</kbd> + <kbd>Space</kbd> | bật hoặc tắt tiếng Việt |

Với kiểu gõ VNI, các phím <kbd>1</kbd> đến <kbd>5</kbd> là sắc, huyền, hỏi, ngã, nặng, <kbd>6</kbd> là dấu mũ, <kbd>7</kbd> là dấu râu, <kbd>8</kbd> là ă, <kbd>9</kbd> là đ và <kbd>0</kbd> bỏ dấu thanh. Có thể dùng cả hàng số và cụm phím số khi Num Lock bật. Số đứng riêng như `2026` không đổi.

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

**Thử sửa chữ trong một ứng dụng** bằng cách dán “🙂 tiếng kia” rồi đặt con trỏ giữa “i” và “ế”. Ở ô báo đủ văn bản và cho thay chữ cả hai phía, bấm `f` sẽ được “🙂 tiềng kia”. Con trỏ nằm ngay sau “ề”. Nếu ứng dụng chỉ cho sửa bên trái, hãy đặt con trỏ ở cuối từ rồi thêm dấu. NBoard xử lý cả chữ Unicode dựng sẵn và chữ tách dấu trong ô hỗ trợ thay đúng phạm vi. Với ứng dụng chỉ cho mô phỏng Backspace, NBoard có thể giữ nguyên phím để tránh xóa lố sang chữ bên cạnh.

**Ghi trực tiếp và soạn tạm** có thể trông giống nhau. Khi ghi trực tiếp, chữ đã thuộc văn bản của ứng dụng. Khi soạn tạm, ứng dụng hiển thị từ trước khi nhận chữ hoàn chỉnh. Mô-đun GTK không yêu cầu gạch chân và NBoard yêu cầu kiểu không trang trí qua giao thức Wayland v1. Ứng dụng vẫn có thể tự vẽ gạch chân. Chế độ soạn tạm không cho sửa một từ đã ghi sau khi bấm chuột sang vị trí khác.

Từ vừa là tiếng Anh vừa là cách gõ tiếng Việt được chọn theo câu. Khi NBoard giữ tiếng Anh mà bạn cần chữ Việt, xóa phím cuối rồi gõ lại phím đó: `is`, Backspace, `s` cho “í”. Khi cần chữ Anh, gõ lặp phím dấu như trước.

Backspace xóa một ký tự trên màn hình. Nếu xóa một phím thanh bấm nhầm rồi gõ tiếp, NBoard xét tối đa 12 phím của từ đó để ghép lại, ví dụ `tir`, Backspace, `eengs` cho “tiếng” vì `r` nằm cạnh `e` trên bàn phím QWERTY.

## Cài đặt kiểu gõ và gõ tắt

Mở mục **NBoard – Cài đặt** trong menu ứng dụng, hoặc chạy `nboard settings`. Cửa sổ này cần GTK 3, có ô gõ thử luôn hiện, ví dụ cho từng tùy chọn và trang **Kiểm tra máy**. Mọi thay đổi có hiệu lực ngay từ chữ tiếp theo, không cần mở lại ứng dụng. Các lệnh sau làm cùng việc đó:

~~~sh
nboard set                          # xem mọi thiết lập
nboard set method vni               # telex, simple hoặc vni
nboard set tone new                 # hoà, thuý thay cho hòa, thúy
nboard set vietnamese off code      # tắt tiếng Việt khi mở VS Code
nboard set vietnamese default code  # bỏ thiết lập riêng
nboard set remember on              # nhớ Ctrl+Space của từng ứng dụng
nboard macro add vn 'Việt Nam'
nboard macro import UKMacro.txt     # tệp gõ tắt của UniKey hoặc EVKey
nboard charset tcvn3 unicode cu.txt > moi.txt
~~~

Tên ứng dụng là tên tệp chạy, ví dụ `code`, `firefox`, `zed-editor`. `method`, `macros`, `vim` và `vietnamese` đặt riêng được cho từng ứng dụng. Thiết lập nằm trong hai tệp văn bản `config` và `macros` ở `~/.config/nboard`.

- Từ gõ tắt chỉ gồm chữ cái không dấu, thay khi bấm Space, Enter hoặc dấu câu, và theo chữ hoa: `vn`, `Ko`, `KO`.
- `vim`: sau Esc hoặc Ctrl+[, mọi phím được giữ nguyên cho tới một lệnh chèn như `i`, `a`, `o`, `cw`. NBoard suy ra chế độ từ các phím đã bấm, nên phím tắt tự định nghĩa trong Vim có thể làm lệch. Bấm Esc rồi `i` để khớp lại. Nên bật riêng cho ứng dụng cần dùng.
- TCVN3 dùng phông chữ hoa riêng, nên chữ hoa có dấu thanh chuyển từ TCVN3 sẽ thành chữ thường.
- Trên Wayland, GNOME, KDE và Sway không cho bộ gõ biết ứng dụng nào đang nhận chữ. Thiết lập riêng theo ứng dụng không có tác dụng ở đó, chỉ dùng thiết lập chung.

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
| Chromium, Brave, Edge, Vivaldi, Electron | Mô-đun GTK và giao diện trợ năng ATK | Chromium 152 đến 159 |
| Firefox, Thunderbird | Mô-đun GTK | Firefox 152 đến 162 |
| VS Code | Mô-đun GTK và ATK, sau `make vscode` | VS Code 1.125 đến 1.151 |
| Terminal VTE (GNOME Terminal, xfce4-terminal) | Mô-đun GTK | xfce4-terminal |
| WebKitGTK 6 | Mô-đun GTK 4 | WebKitGTK 6 |
| Qt 5, Qt 6 | `nboard-qt`, máy chủ giao thức IBus riêng | Qt 5.15, Qt 6.12 |
| Flatpak (GTK 3, GTK 4, Qt 6) | Cổng IBus qua `nboard-qt --portal` | GNOME Text Editor, Mousepad, KWrite |
| Snap trên X11 (GTK 3, Qt 6) | Bus riêng của NBoard, hoặc cổng IBus với Qt 6 | Firefox, Chromium, QOwnNotes |
| Zed, terminal X11, Emacs, Java, Wine | XIM qua `nboard-xim` | Zed 1.18.1, xed qua XIM |

Các phép thử trên dùng X11, gõ ở nhiều tốc độ từ 0 đến 120 ms mỗi phím, có lượt chạy khi CPU bận và khi ứng dụng bị đóng băng ngẫu nhiên giữa lúc gõ. Bấm vào từng mục dưới đây để xem ghi chú riêng.

### Mở từng ứng dụng bằng NBoard

Các lệnh sau chỉ thay đổi môi trường của ứng dụng được mở, không ảnh hưởng phiên đăng nhập.

~~~sh
~/.local/bin/nboard run xed --standalone
~/.local/bin/nboard run firefox --no-remote -P
~/.local/bin/nboard qt kate -n
~/.local/bin/nboard xim xed --standalone
~/.local/bin/nboard direct kitty
~/.local/bin/nboard editor
~/.local/bin/nboard convert 'Tooi yeeu tieengs Vieetj'
~~~

Lệnh `nboard direct` dành cho chương trình X11 không hỗ trợ bộ gõ, xem [mục bên dưới](#chương-trình-không-hỗ-trợ-bộ-gõ).

Lệnh `convert` chuyển văn bản Telex sang tiếng Việt, đọc từ tham số hoặc stdin, chạy được trên máy không có giao diện đồ họa.

### Chương trình không hỗ trợ bộ gõ

Có chương trình chỉ nhận phím, không hỏi bộ gõ nào: kitty trên X11 khi thiếu `GLFW_IM_MODULE`, xterm đã tắt `openIm`, trò chơi, chương trình tự vẽ giao diện. Mở chương trình đó bằng:

~~~sh
~/.local/bin/nboard direct kitty
~~~

Trong cửa sổ của nó, bấm Ctrl+Space để bật tiếng Việt, bấm lần nữa để tắt. Từ đang gõ hiện trong một khung nhỏ ở đáy cửa sổ và chỉ vào chương trình khi gõ xong từ (dấu cách, dấu câu, Enter, Tab, phím mũi tên, phím tắt hoặc nhấp chuột). NBoard không gửi Backspace để sửa chữ, nên không thể xóa nhầm chữ có sẵn.

Chỉ dùng lệnh này khi `nboard run`, `nboard qt` và `nboard xim` không có tác dụng. NBoard từ chối nếu chương trình đã có bộ gõ. Các giới hạn:

- **Mật khẩu.** Chương trình như vậy không cho biết ô nào là ô mật khẩu. Vì thế tiếng Việt tắt sẵn, và tự tắt khi bấm Tab hoặc nhấp chuột vì có thể đang sang ô khác. NBoard không biết được khi chính chương trình chuyển sang ô mật khẩu, ví dụ sau Enter: hãy bấm Ctrl+Space để tắt trước. Trong terminal, NBoard tự nhường phím khi có lệnh đang hỏi mật khẩu, trừ khi lệnh đó chạy ở máy khác qua `ssh` hoặc trong `tmux`.
- `nboard direct --keep CHƯƠNG_TRÌNH` giữ tiếng Việt khi đổi ô. Chỉ dùng cho chương trình không có ô mật khẩu.
- Nếu chính chương trình đổi ô khi một từ còn dở, từ đó vào ô mới. Nếu cửa sổ khác nhận tiêu điểm, từ đang dở bị bỏ.
- Có thể mở nhiều chương trình như vậy cùng lúc. Ctrl+Space bật tắt riêng cho từng cửa sổ, cửa sổ mới luôn bắt đầu ở trạng thái tắt.
- Chữ chỉ hiện trong chương trình khi gõ xong từ. Trong Vim, hãy bấm Ctrl+Space để tắt trước khi dùng lệnh ở chế độ thường, vì `dd` sẽ thành `đ`.
- Chỉ có trên X11 và cho chương trình X11 chạy qua XWayland của Sway và GNOME. Ở nơi khác lệnh báo lý do rồi dừng, chương trình không được mở. KWin 5.27 ngừng gửi phím khi có chương trình giữ bàn phím. Hyprland chưa được thử. Trên Wayland, trình quản lý cửa sổ không cho bộ gõ biết khi nào người dùng nhấp sang chỗ khác, nên chưa có cách an toàn để làm việc này.
- NBoard mượn các mã phím trống trong bảng phím X11 cho chữ có dấu và trả lại khi chương trình kết thúc, kể cả khi NBoard bị dừng đột ngột.

Lệnh này không đổi gì trong máy. Muốn quay lại thì mở chương trình như thường. `nboard doctor` liệt kê các chương trình đang chạy qua `nboard direct` và trạng thái của chúng.

<details>
<summary><b>Chromium và Electron</b></summary>


NBoard dùng giao diện trợ năng ATK trong tiến trình trình duyệt để đọc chữ và đặt vùng chọn trong ô đang nhập. Bộ gõ kiểm tra vùng chọn trước khi thay chữ và không ghi sang ô khác khi trang đổi tiêu điểm. Trên trang tự xóa ô sau mỗi dấu cách, như các trang luyện gõ, NBoard ghi từng từ ngay khi ô được xóa.

Nếu trình duyệt chưa bật trợ năng cho trang, có thể mở Chromium bằng lệnh sau sau khi đã đóng mọi cửa sổ Chromium. Cờ này có thể làm trình duyệt dùng thêm tài nguyên trên trang lớn.

~~~sh
~/.local/bin/nboard run chromium --gtk-version=3 --force-renderer-accessibility
~~~

Chromium chỉ dựng cây trợ năng khi phiên đăng nhập yêu cầu. Debian, Ubuntu và Linux Mint đặt sẵn `QT_ACCESSIBILITY=1`; Fedora, Arch và openSUSE thì không. Khi không có cây trợ năng, Chromium và ứng dụng Electron có thể dùng chuỗi soạn tạm của GTK. Ứng dụng có thể gạch chân từ đang soạn. Khi đó NBoard chưa sửa được từ đã ghi. Muốn gõ thẳng vào ô nhập, mở trình duyệt với `ACCESSIBILITY_ENABLED=1`:

~~~sh
ACCESSIBILITY_ENABLED=1 chromium
~~~

</details>

<details>
<summary><b>VS Code</b></summary>


Trong thư mục mã nguồn, chạy `make vscode` sau khi đã cài NBoard. Lệnh này tạo lối mở theo tài khoản cho `code`, `code-insiders`, `code-oss` hoặc `codium`, bật cây trợ năng của VS Code để NBoard đọc và sửa được chữ trong trình soạn thảo. Không có tiện ích mở rộng nào được cài. Chạy `make vscode-remove` để trả lại lối mở gốc. Sau mỗi lần đổi, thoát hẳn mọi cửa sổ VS Code rồi mở lại.

Bộ gõ vẫn hoạt động khi danh sách gợi ý từ (IntelliSense) đang mở. Khi VS Code khựng, chữ được giữ lại và hiện ra sau khi VS Code chạy tiếp.

Khi chưa chạy `make vscode`, VS Code không cho đọc chữ trong trình soạn thảo. NBoard soạn tạm từng từ ở đó, nên từ đang gõ có gạch chân và không sửa được dấu của từ đã gõ trước.

Trong terminal tích hợp của VS Code, chữ có thể hiện chậm hơn khi máy bận. Phím Enter chờ chữ đứng trước nó được ghi xong.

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

XIM cần locale UTF-8. Khi `LANG` trống hoặc là `C`, Xlib bỏ mọi chữ có dấu. Trên Fedora và openSUSE, ứng dụng GTK 3 mở bằng `nboard xim` cần thêm gói `gtk3-immodule-xim`.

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


Ứng dụng Flatpak chạy trong sandbox và không thấy các mô-đun của NBoard. Chúng hỏi bộ gõ qua cổng `org.freedesktop.portal.IBus`, và `nboard-qt --portal` trả lời cổng này. `nboard default` cài sẵn dịch vụ đó, không cần tự chạy `flatpak override`. Nếu cài Flatpak sau NBoard, chạy lại `nboard default` để ứng dụng Qt cũng nhận được.

Đã thử gõ trong Flatpak thật trên X11 với GNOME Text Editor (GTK 4), Mousepad (GTK 3) và KWrite (Qt 6). Khi một bộ gõ khác đang giữ cổng này, NBoard nhường cho tới lần đăng nhập sau. GTK 3 không báo vùng chọn qua cổng này, nên khi gõ đè lên chữ đang chọn, phím dấu có thể sửa nhầm từ đó.

Nếu trước đây đã đặt `flatpak override --user --env=GTK_IM_MODULE=xim`, gỡ bằng `flatpak override --user --unset-env=GTK_IM_MODULE`.

</details>

## Wayland

GNOME, KDE Plasma, Sway, Hyprland, niri, labwc, river và COSMIC được `nboard default` cấu hình sẵn. Weston cần thêm bằng tay. Các mục sau nói rõ cách hoạt động.

<details>
<summary><b>KDE Plasma</b></summary>


`nboard default` chọn **NBoard Telex (Wayland)** làm bàn phím ảo của KDE và lưu lựa chọn cũ để `nboard rollback` trả lại. Cũng có thể chọn bằng tay trong **System Settings → Virtual Keyboard**. Đăng nhập lại sau khi đổi.

Ứng dụng GTK và Qt sửa chữ ngay trong ô nhập. Nếu Firefox hoặc Chromium báo chữ cho KWin quá chậm, NBoard cần soạn tạm và trình duyệt có thể tự gạch chân từ đang gõ. Trong Firefox, khi gõ rất nhanh (dưới 45 ms mỗi phím) ngay sau Tab, vài phím đầu ở ô mới được giữ nguyên như đã gõ, để không làm sai mật khẩu.

Chromium cần được bật giao thức nhập liệu Wayland:

~~~sh
chromium --ozone-platform=wayland --enable-wayland-ime --wayland-text-input-version=3
~~~

</details>

<details>
<summary><b>GNOME</b></summary>


GNOME Shell chỉ nói chuyện với bộ gõ bằng giao thức của IBus. `nboard-qt --gnome` tự phục vụ giao thức này, nên không cần daemon của IBus và không cần thêm nguồn nhập trong Settings. Khi NBoard bật, nó thay daemon IBus trong phiên của tài khoản này, vì vậy các bộ gõ IBus khác tạm ngừng. `nboard rollback` trả lại daemon cũ.

Qt 5 và Qt 6 trước bản 6.7 (như trên Ubuntu 24.04) không dùng được giao thức nhập liệu của GNOME. `nboard default` thêm một dịch vụ nhỏ đặt `QT_IM_MODULE` cho các ứng dụng này. Riêng chúng cần đăng nhập lại một lần.

NBoard sửa chữ trong ô nhập khi ứng dụng báo chữ quanh con trỏ. Trong ứng dụng không báo, như một số terminal, NBoard soạn tạm và ứng dụng có thể gạch chân từ đang gõ. Ô mật khẩu giữ nguyên phím.

</details>

<details>
<summary><b>Sway, Hyprland, niri, labwc, river và COSMIC</b></summary>


`nboard default` thêm một khối có đánh dấu để các chương trình này tự chạy `nboard-wayland`, và `nboard rollback` gỡ đúng khối đó. Phần còn lại của tệp giữ nguyên.

| Chương trình | Tệp được thêm |
| --- | --- |
| Sway | `~/.config/sway/config` |
| Hyprland | `~/.config/hypr/hyprland.lua`, hoặc `hyprland.conf` |
| niri | `~/.config/niri/config.kdl` |
| labwc 0.7.2 trở lên | `~/.config/labwc/autostart` |
| river | `~/.config/river/init` |
| COSMIC | `~/.config/autostart` |

Hyprland, niri và river chỉ được cấu hình khi tài khoản đã có tệp của chúng. Hyprland và niri tự viết tệp này ở lần đăng nhập đầu tiên, nên hãy đăng nhập một lần rồi chạy `nboard default`. Nếu tệp là liên kết tượng trưng, như khi quản lý dotfile bằng kho riêng, hoặc đường dẫn có dấu cách, NBoard không sửa mà in ra dòng cần thêm. Với trình quản lý cửa sổ khác có giao thức `zwp_input_method_manager_v2`, cho nó chạy lệnh sau lúc khởi động:

~~~
~/.local/share/nboard-rust/nboard-wayland
~~~

Mỗi màn hình Wayland chỉ nhận một bộ gõ. Bản NBoard chạy thứ hai tự dừng, và cần tắt Fcitx hoặc IBus nếu chúng khởi động trước.

Ứng dụng GTK thường dùng `GTK_IM_MODULE=wayland`. Lệnh `nboard-wayland --v2 --chromium` khởi động cả bộ gõ và một tiến trình Chromium có hỗ trợ sửa từ bằng chuột.

**Ô nhập không tự mô tả.** Trên các trình quản lý cửa sổ này, Chromium và vài bản GTK (3.24.33 của Ubuntu 22.04, 3.24.34 và 4.6.2) không cho bộ gõ biết chữ trong ô. Các bản GTK đó cũng không nói ô nào là ô mật khẩu. NBoard hỏi dịch vụ trợ năng AT-SPI để sửa được từ cũ, cả khi con trỏ ở giữa từ, và để giữ nguyên phím trong ô mật khẩu.

- Khi máy thiếu `at-spi2-core`, lệnh `nboard default` đăng ký dịch vụ dự phòng với D-Bus cho các trình quản lý cửa sổ trên. Ứng dụng dùng trợ năng có thể khởi chạy dịch vụ trước khi bàn phím NBoard chạy. Dịch vụ chỉ nhận kết nối của cùng tài khoản và giữ kết nối khi bàn phím khởi động lại. Ứng dụng đã bỏ qua trợ năng trước khi cài đặt có thể cần mở lại một lần. Lệnh `nboard rollback` gỡ đăng ký và dừng dịch vụ dự phòng.
- Trên GTK 3.24.33 và 3.24.34, NBoard dùng `org.gtk.Settings` để đề nghị ứng dụng nạp mô-đun GTK. Mô-đun này kết nối ứng dụng với dịch vụ trợ năng **kể cả khi có `NO_AT_BRIDGE=1`**.
- Với GTK 4.6.2, nếu ô trống chỉ ẩn chữ mà không khai là ô mật khẩu, NBoard gửi nguyên phím đầu tiên rồi kiểm tra xem chữ có hiện ra không.
- Ứng dụng không có trong dịch vụ trợ năng, như Firefox: NBoard gửi nguyên chữ đầu tiên rồi hỏi chính ứng dụng xem ô có hiện nó ra không. Ô thường gõ tiếng Việt như mọi khi, ô mật khẩu trên trang web giữ nguyên phím.
- Nếu trợ năng cũng tắt, NBoard cho con trỏ nhích đi rồi về bằng một dấu cách tạm, không ghi vào ô, để GTK cũ gửi chữ của nó ngay. Trên Hyprland và niri, cách này đủ để gõ tiếng Việt trong ô thường và giữ nguyên phím trong ô mật khẩu.
- Sway và labwc không chuyển tiếp chữ mà GTK gửi muộn, nên ở đó **NBoard giữ nguyên phím**, vì đó có thể là ô mật khẩu. Nếu chắc chắn đó là ô văn bản thường, khi bộ gõ đang bật, bấm **Ctrl+Shift+Space** để gõ tiếng Việt trong ô đó. Quyền này hết khi ứng dụng báo kích hoạt ô lần nữa.
- Riêng ứng dụng **Flatpak** như vậy trên Sway: NBoard ghi `GTK_IM_MODULE=ibus` vào tệp `~/.local/share/flatpak/overrides/` của ứng dụng đó. **Từ lần mở sau**, ứng dụng hỏi thẳng NBoard qua cổng IBus và gõ được tiếng Việt. NBoard không đổi lựa chọn `GTK_IM_MODULE` có sẵn, và `nboard rollback` hoàn tác phần nó đã ghi.
- Trên Sway, Hyprland và niri, ứng dụng không dùng GTK, như phần lớn terminal, không bị kiểm tra như vậy.
- Khi đọc được từ qua trợ năng, NBoard sửa được cả chữ có dấu rời (NFD) ở hai bên con trỏ. Cách này cần ứng dụng di chuyển con trỏ và xóa bằng Delete theo từng cụm chữ. Nếu con trỏ nằm giữa chữ cái và dấu của chính nó, NBoard giữ nguyên phím.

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

- Từ tiếng Anh trùng với cách gõ tiếng Việt vẫn có thể bị đoán sai trong câu trộn hai thứ tiếng, ví dụ `file nayf too large` cho “file này tô large”.
- Chưa có: danh sách gợi ý từ, kiểm tra chính tả bằng từ điển tiếng Việt, bản Windows và gói đồ họa dựng sẵn cho ARM 32-bit và i686.
- Đoán dấu khi gõ không dấu còn là thử nghiệm và tắt sẵn. Nên xem lại chữ sau khi dùng.
- Khả năng sửa lại từ đã gõ phụ thuộc việc ứng dụng có báo chữ quanh con trỏ hay không.
- Khi trình duyệt hoặc VS Code không trả lời quá 4 giây, phần chữ đang chờ xác nhận có thể bị bỏ để tránh ghi nhầm sang ô khác.
- Gói đồ họa dựng sẵn có cho x86-64 và ARM64, với glibc 2.34 trở lên hoặc musl. ARMv7, i686 và glibc cũ hơn cần biên dịch từ mã nguồn, lệnh cài một dòng làm việc này khi máy có Rust.
- Snap được thử trên X11 trong máy ảo Ubuntu 24.04 có AppArmor: Firefox 162, Chromium và QOwnNotes (Qt 6.10) gõ đúng. Ứng dụng GTK 4 bản Snap (như GNOME Text Editor) và ứng dụng dựng bằng Qt 5 đời cũ (như FeatherPad) chưa gõ được tiếng Việt, vì gói của chúng không có mô-đun IBus dùng được. Bản 0.3.0 chưa gõ được trong ứng dụng Snap khi AppArmor đang bật.
- Trên X11, Firefox bản Snap và Flatpak hiện từ đang gõ rồi mới ghi vào ô khi gõ xong, và chưa sửa được dấu của từ đã gõ trước đó.
- KDE Plasma khi KWin gần như đứng hẳn: bấm Tab rồi gõ ngay có thể làm vài phím đầu ở ô sau bị đảo thứ tự hoặc mất, vì KWin không giao bàn phím cho bộ gõ trong lúc đổi ô. Với KWin 5.27 và 6.8 cùng ứng dụng GTK 3, lỗi chỉ gặp khi KWin chạy được 1 đến 3 ms giữa các lần đứng 60 đến 150 ms. Từ 5 ms trở lên, hoặc khi chỉ ứng dụng chậm 200 ms, mật khẩu gõ ngay sau Tab vẫn đúng.
- Trang web treo nhiều giây trong khi vẫn gõ có thể làm mất vài chữ gõ ngay sau phím Tab.
- Plugin Qt 5.9 cũ không đọc địa chỉ máy chủ riêng của NBoard.
- Giao diện được thử trên X11 với Linux Mint 22. Trong máy ảo có trình quản lý đăng nhập, các phiên sau được thử từ lúc đăng nhập tới khi gõ: Plasma và labwc (SDDM), GNOME (GDM), COSMIC (greetd) và Hyprland. Ô mật khẩu trên màn hình khóa được thử với GNOME và Plasma. Sway, river, niri, cosmic-comp và GNOME Shell của Fedora 45, Arch, openSUSE, Ubuntu 24.04 và 26.04, Debian 13 được thử trong container. Chưa có phép thử nào trên màn hình và GPU thật.
- Biên dịch, cài đặt và gõ trong GTK 3 được thử trong Docker với Debian 12 và 13, Ubuntu 22.04, 24.04 và 26.04, Fedora 45, Arch, openSUSE Tumbleweed và Alpine 3.25. Trên Alpine chưa thử Chromium, vì gói của Alpine không khởi động được trong container.
- Hyprland thật được thử trong máy ảo với bàn phím ảo của máy: foot, Alacritty, Kitty và ô GTK 3. Bộ thử tự động chạy foot và GTK trên niri và Sway.
- niri từ chối đồ họa phần mềm nên được thử trong máy ảo có GPU ảo (virgl): đăng nhập, rồi gõ đúng trong foot, Firefox 162 và Chromium 159. Máy ARM hoặc i686 thật chưa được thử.

## Phát triển

### Cấu trúc mã nguồn

| Thư mục | Nội dung |
| --- | --- |
| `src/` | Lõi gõ (`telex.rs`, `lib.rs`), nhận diện tiếng Anh (`english.rs`), thiết lập, bảng mã, cửa sổ cài đặt, trình cài và dòng lệnh |
| `gtk/` | Mô-đun GTK, gồm đường ATK cho Chromium và nhánh riêng cho WebKitGTK |
| `qt/` | `nboard-qt`, máy chủ giao thức IBus cho Qt, GNOME Shell và Flatpak |
| `xim/` | `nboard-xim`, máy chủ XIM |
| `wayland/` | `nboard-wayland` cho KWin, Weston và các trình quản lý cửa sổ như Sway |
| `tests/` | Kiểm thử lõi và kiểm thử giao diện trên màn hình ảo |
| `examples/` | Công cụ đóng gói (`package.rs`), đo tốc độ (`bench.rs`) và lọc danh sách từ tiếng Anh (`lexicon.rs`) |
| `.github/` | Kiểm thử trên các bản phân phối (`distro.sh`) và workflow phát hành |
| `scripts/` | `vscode.py` cho `make vscode` |

### Biên dịch và kiểm thử

~~~sh
make all          # biên dịch bản release
make test         # kiểm thử workspace
make check        # cargo fmt và Clippy với -D warnings
make stress       # kiểm thử tải của lõi
make bench        # đo thời gian xử lý mỗi phím
~~~

Kiểm thử giao diện chạy trên Xvfb với thư mục nhà tạm và không đụng tới phiên đang dùng. Bài Chromium phục vụ trang thử qua HTTP trên 127.0.0.1 với cổng tạm để chạy được cả khi trình duyệt chặn đường dẫn tệp. Chúng cần GTK 3, libX11, libXtst, xvfb-run, xauth, dbus-run-session, xwininfo và xclip.

| Lệnh | Phạm vi |
| --- | --- |
| `make integration` | GTK và XIM, cài đặt, đổi bộ gõ, hoàn tác |
| `make widgets` | Ô GTK 3 và Qt 5 thật trên Xvfb, sửa chữ NFC và NFD, cứu từ sau nhấp chuột, thuộc tính gạch chân, gõ tắt dài và quyền tệp. Cần Python 3 với PyGObject, GTK 3 và PyQt5. Dùng `NBOARD_TEST_QT=6 make widgets` với PyQt6. Có thể đặt `NBOARD_TEST_PYTHON` để chọn trình thông dịch |
| `make direct` | `nboard direct` với một chương trình X11 không biết gì về bộ gõ: gõ, đổi ô, khóa màn hình, mật khẩu trong terminal, tiến trình gõ bị giết hoặc bị treo, đổi bố cục bàn phím, rút rồi cắm lại bàn phím, hai chương trình cùng lúc, cửa sổ mới trùng số hiệu với cửa sổ vừa đóng. Cần thêm libXi, libXft, setxkbmap và xinput |
| `make browser` | Chromium: ô trên trang, thanh địa chỉ, gợi ý URL |
| `make browser-startup`, `make browser-repeat` | Chromium lúc vừa khởi động, và khi gõ lặp một từ lúc đó |
| `make browser-plain` | Chromium trong phiên không bật trợ năng |
| `NBOARD_TEST_ELECTRON=/đường/dẫn/electron make browser-plain` | Ô nhập trong cửa sổ Electron riêng, gồm gõ dồn và sửa dấu |
| `make typing-test` | Trang tự xóa ô sau dấu cách, từ 0 đến 120 ms mỗi phím |
| `make browser-suggest` | Chromium: ô `contenteditable` và ô tìm kiếm có gợi ý |
| `make firefox` | Firefox, gồm trang treo 145 ms và sửa dấu giữa từ |
| `make firefox-bar` | Thanh địa chỉ Firefox khi tự điền tên miền |
| `make office` | LibreOffice Writer: phím đến dồn, Backspace, AutoCorrect |
| `make webkit` | WebKitGTK 6 trên GTK 4 |
| `make code-test` | VS Code với hồ sơ tạm |
| `make code-stall` | Tạm dừng tiến trình hiển thị của VS Code trong hồ sơ thử riêng 900 hoặc 1.150 ms. Dùng `NBOARD_TEST_CODE_BIN` để chỉ đường dẫn chương trình |
| `make code-suggest` | VS Code khi danh sách gợi ý từ đang mở |
| `make wayland`, `make kwin`, `make sway`, `make gnome` | Phiên Wayland lồng trong X11 |
| `NBOARD_TEST_GTK_ONLY=1 make gnome`, `NBOARD_TEST_GTK_ONLY=1 make kwin` | Chỉ thử GTK trên GNOME Shell và KWin. Thêm `NBOARD_TEST_LATENCY=1` để đo độ trễ |
| `make compositors` | `nboard default` và `rollback` trong Sway, labwc, river và niri, bỏ qua chương trình chưa cài |
| `make slow-firefox` | Firefox với trang chậm tới 120 ms mỗi phím trên Sway, GNOME và KWin, gồm Tab sang ô mật khẩu |
| `NBOARD_TEST_SWAY_NO_BROWSER=1 make sway` | Thử GTK trên Sway khi máy thiếu Chromium. Thêm `NBOARD_TEST_LATENCY=1` để đo độ trễ gõ trong ô GTK |
| `make sway-stall` | Sway khi chính trình quản lý cửa sổ bị khựng |
| `make sway-browser` | Chromium trong Sway |
| `make portal` | GTK 3 qua cổng IBus như trong Flatpak, và qua dịch vụ dành cho Qt, kể cả ở vị trí mà Snap truy cập được |
| `NBOARD_TEST_FLATPAK=1 make integration` | Chạy GTK trong sandbox `flatpak build` dùng SDK từ /usr và cổng IBus. Cần Flatpak, GTK 3 và ibus-gtk3. Nếu thiếu mô-đun, đặt `NBOARD_TEST_IBUS_LIBS` tới thư mục chứa im-ibus.so và libibus-1.0.so.5 |
| `make latency` | Đo lúc nội dung ô khớp với phím đã gửi hoặc một phím sau đó, ở cả chế độ tắt và Telex. Báo số mẫu, p50, p95, p99. Để chỉ đo Chromium X11, chạy `NBOARD_TEST_LATENCY=1 make browser` |
| `make dictionary` | Đối chiếu danh sách từ tiếng Anh cục bộ |

Đặt `NBOARD_TEST_COMPOSITOR=labwc` (hoặc `river`, `niri`, `cosmic-comp`) để `make sway` dùng chương trình đó, và `NBOARD_TEST_BROWSER=brave` để `make browser`, `make sway-browser` và các bài thử Chromium khác dùng trình duyệt đó. Đã thử Chrome 159, Brave 1.101, Edge 159 và Vivaldi 8.3. Lệnh sau dựng và thử NBoard trong một bản phân phối khác, giống như CI:

~~~sh
docker run --rm --init --shm-size=1g --security-opt seccomp=unconfined \
    -v "$PWD:/src:ro" fedora:latest sh /src/.github/distro.sh
~~~

Đặt `NBOARD_TEST_TYPING_WORKERS=4` và chạy dưới `taskset -c 0,1` để thử khi CPU bận.

<details>
<summary><b>Dựng gói phát hành</b></summary>


Viết ghi chú vào `.github/release.md`, rồi bấm **Actions → Release → Run workflow** trên nhánh `main` hoặc đẩy một thẻ như `v0.3.0` để `.github/workflows/release.yml` dựng gói cho x86-64 và ARM64, cả glibc và musl, cùng các gói `-cli` và `SHA256SUMS`. Workflow tạo bản phát hành **nháp**, chỉ công khai sau khi được bấm xuất bản. Thẻ phải trùng số phiên bản trong `Cargo.toml`. Workflow dừng nếu gói cần glibc mới hơn 2.34.

Để dựng một gói ngay trên máy, chạy `make all` rồi `cargo run --offline --locked --example package -- --native`.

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

Danh sách từ tiếng Anh lấy từ SCOWL, xem [THIRD-PARTY.md](THIRD-PARTY.md). Một số ý tưởng, như nhận diện tiếng Anh theo ngữ cảnh, sửa phím gõ thừa và chế độ Vim, được gợi ra từ [Ngó Sen](https://github.com/ngosen/ngosen). NBoard tự viết phần này, không dùng mã hay dữ liệu của Ngó Sen.
