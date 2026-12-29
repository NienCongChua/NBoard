# Cài đặt và sử dụng NBoard

[Trang chính](../README.md) · [Ứng dụng và Wayland](tuong-thich.md) · [Phát triển](phat-trien.md)

Các lệnh dưới đây chạy trong terminal Linux bằng tài khoản thường. Sau khi cài, nếu `~/.local/bin` chưa có trong `PATH`, thay `nboard` ở đầu lệnh bằng `~/.local/bin/nboard`.

## Cài đặt

Dùng [lệnh cài nhanh](../README.md#cài-đặt) để cài hoặc nâng cấp. Nếu máy có `wget` thay cho `curl`, dùng lệnh sau.

```sh
wget -qO- https://raw.githubusercontent.com/NienCongChua/NBoard/main/install.sh | sh
```

Muốn giữ bộ gõ mặc định hiện tại, đặt biến cho **tiến trình sh** ở bên phải dấu ống.

```sh
curl -fsSL https://raw.githubusercontent.com/NienCongChua/NBoard/main/install.sh | NBOARD_NO_DEFAULT=1 sh
```

[install.sh](../install.sh) cần `tar`, `sha256sum` và `mktemp`. Script đọc `SHA256SUMS` của bản phát hành mới nhất, chọn gói đồ họa phù hợp và kiểm tra mã băm trước khi giải nén. Nếu không có gói phù hợp, glibc quá cũ hoặc đặt `NBOARD_SOURCE=1` cho `sh`, script tải mã nguồn theo **thẻ phát hành** để biên dịch. Bước kiểm tra SHA-256 của gói dựng sẵn không áp dụng cho tệp nguồn này.

### Chọn gói thủ công

| Gói trên [Releases](https://github.com/NienCongChua/NBoard/releases/latest) | Kiến trúc | Điều kiện |
| --- | --- | --- |
| `linux-gnu` | x86-64, ARM64 | glibc từ 2.34 |
| `linux-musl` | x86-64, ARM64 | Hệ dùng musl như Alpine, có `libgcc_s.so.1` |
| Đuôi `-cli.tar.gz` | x86-64, ARM64, i686, ARMv7 | Chỉ có chương trình dòng lệnh, không cài được bộ gõ đồ họa |

Dùng `uname -m` để tra kiến trúc (`aarch64` là ARM64). Với i686 hoặc ARMv7, muốn dùng giao diện đồ họa cần tự biên dịch. Script dừng nếu không nhận ra kiến trúc.

1. Tải gói và `SHA256SUMS` của cùng bản phát hành vào thư mục trống. Chạy `sha256sum -c --ignore-missing SHA256SUMS` và kiểm tra đúng tên gói báo `OK`.
2. Giải nén gói đồ họa. Giữ `nboard`, `nboard-qt`, `nboard-xim`, `nboard-wayland` và `libnboard_gtk.so` cạnh nhau. Trình cài kiểm tra loại tệp ELF, kiến trúc và thư viện C.
3. Trong thư mục vừa giải nén, chạy `./nboard install` rồi `~/.local/bin/nboard status`. Chọn [đặt mặc định](#đặt-mặc-định) hoặc [mở riêng một ứng dụng](tuong-thich.md#mở-riêng-một-ứng-dụng).

### Biên dịch từ mã nguồn

Để dùng mã trên `main`, cần Git, Rust từ 1.74, Cargo, trình liên kết C, `libX11.so.6`, `libwayland-client.so.0` và `libxkbcommon.so.0`. Máy chỉ dùng X11 có thể thêm `--exclude nboard-wayland` vào lệnh Cargo.

```sh
git clone https://github.com/NienCongChua/NBoard.git
cd NBoard
cargo build --workspace --release --locked --offline
./target/release/nboard install
```

Nếu có Make, dùng `make install` thay cho hai lệnh cuối. Bản tự dựng có thể cần glibc mới hơn gói phát hành. Lệnh `install` tạo lối mở, liên kết `~/.local/bin/nboard` và chép chương trình vào `${XDG_DATA_HOME:-$HOME/.local/share}/nboard-rust`. Nếu thấy thư mục cấu hình Zed, trình cài có thể thêm [phím tắt sửa từ](tuong-thich.md#zed) kể cả khi bỏ qua bước đặt mặc định.

## Đặt mặc định

Lệnh cài nhanh đã thử bước này. Sau khi cài thủ công hoặc nếu muốn đổi sau, chạy `~/.local/bin/nboard default`. Lệnh có thể cấu hình nhiều môi trường tìm thấy trên máy. Các thay đổi nằm trong tài khoản hiện tại.

| Phiên | Thay đổi và lúc có hiệu lực |
| --- | --- |
| X11 | Thêm khối đánh dấu vào `~/.xsessionrc`, `~/.xinputrc` hoặc `~/.xprofile` tùy cách khởi động phiên. Sau khi đăng nhập lại, `echo "$GTK_IM_MODULE"` thường cho `nboard:ibus` nếu NBoard được chọn. |
| GNOME | Dịch vụ systemd của người dùng hoặc mục tự khởi động. Dùng ngay nếu khởi động lại dịch vụ thành công, nếu không thì đăng nhập lại. IBus của GNOME tạm nhường chỗ. |
| KDE Plasma Wayland | Lưu lựa chọn cũ và đổi `InputMethod` trong `kwinrc`. Đăng nhập lại. |
| Sway, Hyprland, niri, labwc, river, COSMIC | Thêm lệnh khởi động. Có thể chạy ngay trong phiên đang dùng, tùy tệp cấu hình và bộ gõ khác. Xem [từng môi trường](tuong-thich.md#wayland). |
| Flatpak và Snap | Đăng ký cổng IBus trên D-Bus khi có thể. Mở lại ứng dụng. |

`nboard status` cho biết phiên bản và chế độ. `nboard doctor` kiểm tra phiên, biến môi trường, tiến trình và kết nối. Nếu kiểm tra đạt mà vẫn chưa gõ được, [thử sửa từ trong chính ô nhập](#sửa-chữ).

### IBus và Fcitx 5

Khi chạy `nboard default` hoặc `nboard use nboard`, NBoard có thể lưu lựa chọn cũ trong `~/.xinputrc` rồi yêu cầu im-config đặt lựa chọn thành `none`. Nếu chỉ muốn thử NBoard, dùng [lệnh mở riêng](tuong-thich.md#mở-riêng-một-ứng-dụng) sau khi cài với `NBOARD_NO_DEFAULT=1`.

Khi đăng nhập X11, khối lệnh của NBoard đọc dòng `run_im` cuối từ `~/.xinputrc`, hoặc từ `/etc/X11/xinit/xinputrc` nếu không đọc được tệp người dùng. Nếu đã chọn IBus, Fcitx 5 hay một bộ gõ khác, khối này nhường cho bộ gõ đó. Lựa chọn trống, `none`, `auto` hoặc `default` cho phép NBoard hoạt động.

Trên hệ dùng im-config như Mint, Ubuntu hay Debian, có thể dùng **Input Method** của hệ thống hoặc chọn **một** lệnh sau.

| Lệnh | Tác dụng |
| --- | --- |
| `nboard use` | Xem lựa chọn và danh sách im-config tìm thấy |
| `nboard use ibus` hoặc `nboard use fcitx5` | Nhường cho bộ gõ đã cài từ lần đăng nhập X11 sau |
| `nboard use nboard` | Đặt lại NBoard làm mặc định |

Nên kiểm tra `nboard use` trước. Khi chuyển sang bộ gõ khác, NBoard gỡ tích hợp desktop trước khi kiểm tra tên bộ gõ. Thiếu im-config, lệnh chỉ trả lại cấu hình đăng nhập. Với đường dẫn thư mục nhà có khoảng trắng, NBoard từ chối gọi im-config để đổi lựa chọn. Kiểm tra `~/.xinputrc` nếu phải chọn thủ công. Đăng nhập lại sau khi đổi.

### Hoàn tác và gỡ cài đặt

- `nboard rollback` tắt NBoard, gỡ tích hợp mặc định và trả lại lựa chọn cũ đã lưu nếu còn phù hợp. Bản sao tệp đăng nhập X11 nằm trong `nboard-rust/login-backup`. Nếu đã sửa khối do NBoard tạo, kiểm tra thông báo lỗi và bản sao trước khi chỉnh tay.
- `nboard enable` bật lại NBoard. Nếu còn dấu ghi nhớ `use-at-login` từ lần đặt mặc định trước, lệnh này chạy lại bước `default` và có thể thay bộ gõ đang chọn. Menu ứng dụng cũng có **NBoard – Tắt bộ gõ** và **NBoard – Bật lại Telex**.
- `nboard zed remove` gỡ riêng phím tắt Zed. Nếu từng dùng `make vscode`, chạy [lệnh gỡ lối mở tương ứng](tuong-thich.md#vs-code) từ thư mục mã nguồn.
- `nboard uninstall` gỡ chương trình và các lối mở do trình cài quản lý. Cấu hình cá nhân và dữ liệu đã học có thể còn lại. Mở lại ứng dụng hoặc đăng nhập lại.

## Sửa chữ

Xem [bảng phím Telex và VNI](../README.md#cách-gõ). VNI nhận cả cụm phím số khi Num Lock bật. Số đứng riêng như `2026` giữ nguyên.

| Gõ thử | Kết quả với thiết lập tương ứng |
| --- | --- |
| `ddaauf soong`, `muaw`, `chuaw`, `luuw`, `cuuws` | đầu sông, mưa, chưa, lưu, cứu |
| `HDDQT`, `ddc`, `DDH` rồi Space | HĐQT, đc, ĐH |
| `Tieng61 Viet65` với VNI | Tiếng Việt |
| `a` rồi bấm `s` ba lần | a → á → as → ass |
| `w`, `ww`, `www` với Telex | ư, w, www |
| `asssistant`, `cofffee` | assistant, coffee |
| `daauf`, Space, Backspace, `d` | đầu |
| `vieet`, Space, Backspace, `j` | việt |
| `tir`, Backspace, `eengs` | tiếng |
| `dduowjcd`, `nhuwg`, `coongty` rồi Space | được, nhưng, công ty |

**Ghi trực tiếp** cho phép sửa chữ trong văn bản nếu ứng dụng xác nhận vị trí và cho thay đúng phạm vi. Đặt con trỏ sau “dầu” trong “mua dầu ăn”, gõ `d` rồi `s` để thử đổi thành “đầu” rồi “đấu”. Để thử thay hai phía, đặt con trỏ giữa “i” và “ế” trong “🙂 tiếng kia”, gõ `f`. Kết quả mong đợi là “🙂 tiềng kia” với con trỏ sau “ề”. Nếu chỉ sửa được bên trái, đặt con trỏ cuối từ. Với dấu Unicode tách rời (NFD), ứng dụng phải di chuyển và xóa đúng cụm chữ. NBoard có thể chuyển nguyên phím để tránh xóa lố.

**Soạn tạm** giữ từ đang gõ cho đến khi ghi vào ứng dụng. Ứng dụng có thể tự vẽ gạch chân. Sau khi chốt, NBoard thường không sửa lại từ đó bằng chuột. Nếu ứng dụng nhiều lần bỏ qua yêu cầu xóa, NBoard có thể chuyển sang soạn tạm. Mô-đun GTK thử ghi trực tiếp lại khi đổi ô, trừ khi ép soạn tạm bằng `NBOARD_PREEDIT=1`.

**Backspace** thường xóa một ký tự hiển thị. Ngay sau khi NBoard mở rộng gõ tắt, tự sửa từ hoặc khôi phục chữ lúc bật tiếng Việt, Backspace có thể hoàn tác cả thay đổi. Khi sửa phím thanh bấm nhầm cạnh phím đúng trên QWERTY, lõi xét tối đa 12 phím của từ.

**Câu trộn hai ngôn ngữ** phụ thuộc ngữ cảnh. Gõ từng cụm rồi bấm Space để thử `test case nayf` → “test case này”, `ddi xe bus` → “đi xe bus” và `cho con bus` → “cho con bú”. Nếu NBoard giữ tiếng Anh mà bạn cần chữ Việt, thử `is`, Backspace, `s` để được “í”. Kiểm tra lại tên miền và email, nhất là khi [soạn tạm đã chốt chữ trước dấu chấm](doi-chieu.md#tên-miền-và-email).

## Tùy chỉnh

Mở `nboard settings` để gõ thử và xem trang **Kiểm tra máy**. Không có GTK 3 vẫn dùng được `nboard set`. Cấu hình và từ gõ tắt nằm trong `config` và `macros` dưới `${XDG_CONFIG_HOME:-$HOME/.config}/nboard`. Khi nạp cấu hình, NBoard bỏ qua từng tệp lớn hơn 1 MiB. Các lần kiểm tra thay đổi cách nhau ít nhất 500 ms. Kiểu gõ mới áp dụng giữa các từ.

| Lệnh mẫu | Tác dụng |
| --- | --- |
| `nboard set` | Xem các khóa, giá trị và thiết lập riêng |
| `nboard set method simple` | Telex với `w` đứng riêng vẫn là w. Có thể chọn `telex` (mặc định) hoặc `vni` |
| `nboard set tone new` | Viết “hoà, thuý” thay cho “hòa, thúy” của `old` |
| `nboard set vietnamese off code` | Đặt tiếng Việt mặc định tắt cho lần mở VS Code sau |
| `nboard set vietnamese default code` | Bỏ lựa chọn riêng trên |
| `nboard set remember on` | Nhớ Ctrl+Space theo ứng dụng trong `~/.local/state/nboard` hoặc dưới `XDG_STATE_HOME`. Lựa chọn đã lưu ưu tiên hơn `vietnamese` khi khởi động |
| `nboard set vim on code` | Sau Esc hoặc `Ctrl+[`, chuyển nguyên phím đến lệnh chèn như `i`, `a`, `o`, `cw`. Nếu phím tự định nghĩa làm lệch chế độ, thử Esc rồi `i` |

Chỉ `method`, `vietnamese`, `macros`, `vim`, `chat` và `latex` nhận tên tệp chạy ở cuối lệnh, ví dụ `code`, `firefox` hoặc `zed-editor`. Cần đường nhập nhận diện được ứng dụng. Qua GNOME Shell hoặc `nboard-wayland` (KWin, Sway…), NBoard dùng thiết lập chung.

- Mặc định bật `english`, `code`, `repair`, `macros`, `vietnamese` và `rescue`. Khi bật lại bằng Ctrl+Space, `rescue` có thể đổi `tieengs` thành “tiếng”. Trên Qt, nếu vị trí con trỏ hoặc đoạn chữ cuối chưa được xác nhận hay đã đổi, NBoard chỉ bật cho lần gõ tiếp theo.
- Mặc định tắt `remember`, `vim`, `short` (`log` → “long”), `chat` (`ko` → “không”), `typo` (phím đảo hoặc lặp như `phmi`, `ttieens`), `latex` (`\alpha` → α) và `guess`. Dùng `nboard set typo on` để thử, `nboard set typo off` để tắt.
- `guess` đoán dấu ở mức thử nghiệm. Kiểm tra lại kết quả. Nếu dùng `nboard learn van-ban.txt`, NBoard lưu từ, cặp từ và số lần gặp từ tệp đã chọn vào `~/.local/share/nboard/phrases` hoặc dưới `XDG_DATA_HOME`. Dùng `nboard learn --forget` để xóa dữ liệu đã học. Mở lại ứng dụng sau khi thay đổi dữ liệu này.

### Gõ tắt và chuyển mã

```sh
nboard macro add vn 'Việt Nam'
nboard macro list
nboard macro import UKMacro.txt
nboard macro remove vn
```

Chọn từng lệnh theo nhu cầu. Khóa gồm 1–32 chữ cái ASCII. NBoard mở rộng từ khi gặp ranh giới như Space, Enter hoặc dấu câu và điều chỉnh chữ hoa theo cách gõ. Tệp UniKey hoặc EVKey dùng mỗi dòng một mục `khóa:nội dung`, UTF-8 hoặc UTF-16LE có BOM. Lệnh nhập bỏ qua dòng sai và thay mục trùng khóa.

```sh
nboard convert 'Tooi yeeu tieengs Vieetj'
nboard charset tcvn3 unicode cu.txt > moi.txt
```

`convert` dùng Telex mặc định và nhận văn bản từ tham số hoặc stdin. `charset` nhận bảng mã nguồn rồi bảng mã đích, gồm `unicode`, `tcvn3` (.VnTime) và `vni` (VNI Windows). Ghi ra tệp khác để giữ bản gốc. TCVN3 dùng phông riêng cho chữ hoa nên chữ hoa có dấu thanh có thể thành chữ thường.
