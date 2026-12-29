<p align="center">
  <img src="assets/logo.svg" width="88" height="88" alt="Logo NBoard">
</p>

<h1 align="center">NBoard</h1>

<p align="center">
  <b>Bộ gõ tiếng Việt Telex và VNI cho Linux</b><br>
  X11 và Wayland · Rust 1.74+ · Cài riêng cho từng tài khoản
</p>

<p align="center">
  <a href="#cài-đặt">Cài đặt</a> ·
  <a href="#cách-gõ">Cách gõ</a> ·
  <a href="docs/su-dung.md#tùy-chỉnh">Tùy chỉnh</a> ·
  <a href="docs/tuong-thich.md">Ứng dụng và Wayland</a> ·
  <a href="#giới-hạn-đã-biết">Giới hạn</a> ·
  <a href="docs/phat-trien.md">Phát triển</a>
</p>

<p align="center">
  <img src="assets/demo.svg" width="640" alt="Gõ Ddaay laf tieengs Vieetj được Đây là tiếng Việt">
</p>

NBoard xử lý tiếng Việt ngay trên máy, cho phép sửa từ đã gõ trong ô hỗ trợ và nhập bảng gõ tắt từ UniKey hoặc EVKey. Bạn có thể đặt kiểu gõ riêng cho các ứng dụng mà NBoard nhận diện được.

## Cài đặt

Chạy trong terminal Linux bằng tài khoản thường, không dùng `sudo`. [Trình cài](install.sh) tải [bản phát hành mới nhất](https://github.com/NienCongChua/NBoard/releases/latest), kiểm tra SHA-256 của gói dựng sẵn và đặt NBoard làm bộ gõ mặc định. Nếu thiếu gói phù hợp, trình cài có thể biên dịch từ thẻ phát hành khi máy có Rust và các thư viện cần thiết.

```sh
curl -fsSL https://raw.githubusercontent.com/NienCongChua/NBoard/main/install.sh | sh
```

- **Để thử trước**, thay `| sh` bằng `| NBOARD_NO_DEFAULT=1 sh`, rồi mở riêng ứng dụng bằng `~/.local/bin/nboard run xed --standalone` nếu có xed. Trình cài vẫn có thể thêm [phím tắt cho Zed](docs/tuong-thich.md#zed).
- **KDE Plasma và X11** cần đăng xuất rồi đăng nhập lại. **GNOME Wayland** có thể dùng ngay nếu dịch vụ khởi động thành công. NBoard tạm thay IBus trong phiên GNOME. Xem [cách đổi bộ gõ](docs/su-dung.md#ibus-và-fcitx-5) nếu đang dùng IBus hoặc Fcitx 5.
- [Cài bằng wget, chọn gói hoặc biên dịch từ mã nguồn](docs/su-dung.md#cài-đặt). Các thay đổi trên `main` có thể chưa có trong bản phát hành.

## Cách gõ

Thử `Ddaay laf tieengs Vieetj` trong ô văn bản thường. Nếu thấy **Đây là tiếng Việt**, Telex đang hoạt động. Dùng **Ctrl+Space** để bật hoặc tắt chuyển đổi.

| Thao tác | Telex | VNI |
| --- | --- | --- |
| Sắc, huyền, hỏi, ngã, nặng | `s f r x j` | `1 2 3 4 5` |
| â, ă, ê, ô, ơ, ư, đ | `aa aw ee oo ow uw dd` | `a6 a8 e6 o6 o7 u7 d9` |
| Bỏ dấu thanh | `z` | `0` |

Để thử sửa từ cũ, đặt con trỏ ngay sau “dầu” rồi gõ `d` trong chế độ Telex. Nếu ô cho sửa, “dầu” thành “đầu”.

Mở **NBoard – Cài đặt** (GTK 3) hoặc chọn lệnh trong terminal.

| Tùy chỉnh | Lệnh |
| --- | --- |
| Mở cửa sổ cài đặt | `~/.local/bin/nboard settings` |
| Đổi sang VNI | `~/.local/bin/nboard set method vni` |
| Trở về Telex | `~/.local/bin/nboard set method telex` |
| Gõ `vn` rồi Space để được “Việt Nam” | `~/.local/bin/nboard macro add vn 'Việt Nam'` |

Xem [cách sửa chữ, gõ tắt, dùng Vim và chuyển bảng mã](docs/su-dung.md#sửa-chữ) hoặc [cách mở Chromium, Firefox, VS Code, GTK, Qt và XIM](docs/tuong-thich.md).

## Giới hạn đã biết

- **Tên miền, email và mã nguồn** có thể bị đổi dấu. Trong bài kiểm thử trên `main`, lõi giữ được `vans.com` khi bấm Space. Trên `v0.3.2` hoặc khi soạn tạm, kết quả vẫn có thể là `ván.com`. Tắt chuyển đổi trước khi gõ chuỗi cần giữ nguyên. [Xem các trường hợp đã thử](docs/doi-chieu.md#tên-miền-và-email).
- **Sửa từ cũ** cần ứng dụng báo đúng văn bản và vị trí con trỏ. Khi soạn tạm, từ có thể bị gạch chân và không sửa lại được sau khi đã ghi. [Firefox Snap và Flatpak trên X11, GTK 4 Snap và Qt cũ](docs/tuong-thich.md#flatpak-và-snap) còn hạn chế.
- **Mật khẩu** có thể không được nhận diện qua XIM hoặc trong terminal. Tránh nhập bí mật qua XIM. Tắt chuyển đổi trước khi nhập mật khẩu trong terminal.
- **Khi trang web hoặc KWin bị treo**, phím sau Tab có thể mất hoặc đảo thứ tự. Khi [Chromium hoặc VS Code](docs/tuong-thich.md#chromium-và-electron) không phản hồi, NBoard có thể bỏ phần chữ chưa được xác nhận. Thời gian chờ với phím đang xếp hàng là 4 giây.
- **Câu trộn tiếng Anh và tiếng Việt** có thể bị đoán sai. Đoán dấu là tính năng thử nghiệm, mặc định tắt. NBoard chưa có danh sách gợi ý hoặc từ điển kiểm tra chính tả tiếng Việt.
- **Nền tảng** hiện chỉ có Linux. Gói đồ họa dựng sẵn dành cho x86-64 và ARM64. i686 và ARM 32-bit cần biên dịch từ mã nguồn.

## Khi chưa gõ được

| Mục đích | Lệnh |
| --- | --- |
| Xem phiên bản và trạng thái | `~/.local/bin/nboard status` |
| Kiểm tra cấu hình phiên đăng nhập | `~/.local/bin/nboard doctor` |
| Tắt NBoard và hoàn tác cấu hình mặc định | `~/.local/bin/nboard rollback` |
| Bật lại chế độ trước đó, có thể đặt lại mặc định | `~/.local/bin/nboard enable` |
| Gỡ chương trình | `~/.local/bin/nboard uninstall` |

Sau khi đổi bộ gõ, mở lại ứng dụng hoặc đăng nhập lại. Xem [cách gỡ các tùy chỉnh riêng](docs/su-dung.md#hoàn-tác-và-gỡ-cài-đặt). [Hướng dẫn theo môi trường](docs/tuong-thich.md) và [phạm vi kiểm thử](docs/doi-chieu.md) giúp phân biệt lỗi cấu hình với hạn chế của ô nhập.

## Đóng góp

Khi [báo lỗi](https://github.com/NienCongChua/NBoard/issues), ghi phiên bản NBoard, bản Linux, X11 hay Wayland, môi trường desktop, tên và phiên bản ứng dụng, chuỗi phím, kết quả thực tế và mong đợi. Chỉ dùng dữ liệu mẫu. Xem [hướng dẫn phát triển và kiểm thử](docs/phat-trien.md).

**English** · NBoard is a Vietnamese Telex and VNI input method for Linux. The installer selects the latest release. Press Ctrl+Space to toggle conversion. Editing earlier words depends on the application. Run `~/.local/bin/nboard rollback` to undo the default input method changes.

## Giấy phép

© 2026 Richard · [MITNC-1.0, có điều khoản loại trừ tại Mục 2](LICENSE) · [Danh sách từ SCOWL](THIRD-PARTY.md) · [Nguồn tham khảo](docs/phat-trien.md#nguồn-tham-khảo)

Nếu đọc từ gói tải về thiếu thư mục `docs/`, xem [tài liệu trong kho mã](https://github.com/NienCongChua/NBoard).
