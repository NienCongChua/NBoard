## Điểm mới so với 0.3.2

### Gõ tiếng Việt xen tiếng Anh và mã nguồn

- Gõ `Kroong Pawcs` để được “Krông Pắc”. NBoard cũng nhận ra “tung tóe” trong `ddi tung toes`.
- Khi bấm Space, NBoard sửa thêm một số trường hợp quên dấu cách như `vowjtooi` → “vợ tôi” và `tooiyeeu` → “tôi yêu”, đồng thời tránh tách nhầm các từ như `after` và `cartoon`.
- Tùy chọn sửa phím đảo thứ tự nay sửa được cả một số phím gõ lặp, ví dụ `ttieens` → “tiến”. Tùy chọn này mặc định tắt. Bật bằng `~/.local/bin/nboard set typo on`.
- Nhận diện tốt hơn các câu tiếng Anh như `Tom did his homework.` và dạng rút gọn như `didn't`. Khi gõ lặp phím để hủy dấu, `carr` cho “car”, `tesst` cho “test”.
- Trong bài kiểm thử lõi với cấu hình mặc định, `vans.com`, `vans.txt`, `vans_count` và `max(price)` giữ nguyên khi kết thúc bằng Space. Kết quả trong ứng dụng còn phụ thuộc khả năng sửa chữ đã ghi.

### Trình duyệt, VS Code và Wayland

- **Chromium trên X11** xử lý tốt hơn thứ tự phím ngay sau Tab, kể cả khi chuyển sang ô mật khẩu, và thao tác gõ đè lên phần gợi ý mà trang web liên tục tự điền.
- **VS Code trên X11** có thể soạn tạm khi trình soạn thảo không báo văn bản. Trong terminal tích hợp, NBoard chờ xterm.js nhận chữ trước khi gửi phím Enter. Lệnh `make vscode` nhận diện thêm lối mở có tên tệp khác tên chương trình.
- **GTK** phân biệt tốt hơn thao tác gõ đè vùng chọn với gợi ý tự điền trong Firefox. Trên x86-64 và ARM64, NBoard nhận diện thêm một số trường hợp terminal VTE ẩn dòng nhập.
- **GNOME và KDE Plasma** cải thiện việc sửa từ cũ khi Firefox báo chậm vị trí con trỏ. Trên KWin, NBoard còn xử lý tốt hơn khi sửa ở đầu văn bản hoặc sau một gợi ý đang được chọn.
- **Sway và niri** cải thiện xử lý phím sau Tab, phân biệt trang phản hồi chậm với trang tự xóa ô và giảm tình trạng dính dòng khi gõ ngay sau Enter trong Firefox.

## Cài đặt hoặc nâng cấp

Chạy bằng tài khoản thường trên Linux, không dùng `sudo`. Lệnh này cài **bản phát hành công khai mới nhất** và đặt NBoard làm bộ gõ mặc định.

```sh
curl -fsSL https://raw.githubusercontent.com/NienCongChua/NBoard/main/install.sh | sh
```

Trên X11 và KDE Plasma, đăng xuất rồi đăng nhập lại. Trên GNOME Wayland, có thể gõ ngay nếu dịch vụ khởi động thành công. Dùng `~/.local/bin/nboard status` để xem phiên bản, `~/.local/bin/nboard doctor` để kiểm tra cấu hình hoặc `~/.local/bin/nboard rollback` để hoàn tác việc đặt mặc định.

### Chọn gói 0.3.3

| Gói | Dành cho |
| --- | --- |
| `nboard-0.3.3-x86_64-linux-gnu.tar.gz` | x86-64, glibc từ 2.34 |
| `nboard-0.3.3-aarch64-linux-gnu.tar.gz` | ARM64, glibc từ 2.34 |
| `nboard-0.3.3-x86_64-linux-musl.tar.gz` | x86-64 dùng musl, ví dụ Alpine |
| `nboard-0.3.3-aarch64-linux-musl.tar.gz` | ARM64 dùng musl |
| `nboard-0.3.3-*-cli.tar.gz` | Chỉ dùng dòng lệnh, có bản tĩnh cho x86-64, ARM64, i686 và ARMv7 |

Khi tải thủ công, đặt gói và `SHA256SUMS` cùng phiên bản vào thư mục trống. Chạy `sha256sum -c --ignore-missing SHA256SUMS` và kiểm tra đúng tên gói báo `OK` trước khi giải nén. Xem [hướng dẫn cài đặt và tùy chỉnh](https://github.com/NienCongChua/NBoard/blob/main/docs/su-dung.md).

## Giới hạn cần lưu ý

- **Tên miền và email vẫn có thể bị đổi dấu.** Khi soạn tạm, phần trước dấu chấm có thể đã được ghi nên `vans.com` vẫn có thể thành `ván.com`. Email nhiều đoạn có thể giữ dấu ở phần đầu, nhất là trong Chromium và trên KWin. Dùng Ctrl+Space để tắt chuyển đổi trước khi gõ chuỗi cần giữ nguyên.
- **Chuyển ô và ứng dụng chậm.** Khi KWin gần như đứng hẳn hoặc trang web treo nhiều giây, phím sau Tab có thể mất hoặc đảo thứ tự. Trên KWin còn có báo cáo sai chữ khi gõ nhanh trong GTK 3 và khi Firefox xóa ô chậm sau Enter. Trên niri, nhiều cửa sổ Firefox cùng hoạt động vẫn có thể gặp lỗi dính dòng.
- **Chromium và VS Code** có thể mất phần chữ chờ xác nhận nếu ứng dụng không phản hồi. Trên X11, thời gian chờ của hàng đợi phím qua ATK là 4 giây. Terminal VS Code có thể sai chữ khi quá tải hoặc bỏ Enter nếu chưa xác nhận đủ chữ sau 1,2 giây. Kiểm tra cả nội dung và trạng thái lệnh trước khi bấm lại.
- **Ô mật khẩu.** XIM thuần và một số terminal không báo rõ ô nhạy cảm. Tránh nhập bí mật qua XIM và tắt chuyển đổi trước khi nhập mật khẩu trong terminal. Trên Sway hoặc labwc, nếu GTK cũ tắt trợ năng và phím đi qua nguyên dạng, chỉ dùng Ctrl+Shift+Space khi chắc chắn đó là ô văn bản thường.
- **Snap và Flatpak trên X11.** Một số ứng dụng Snap dùng GTK 4 hoặc Qt 5 đời cũ từng không gõ được tiếng Việt. Chưa có kết quả xác nhận đã khắc phục. Firefox Snap và Flatpak có thể chỉ soạn tạm, chưa sửa được từ đã ghi. GTK 3 qua cổng IBus có thể sửa nhầm chữ khi gõ đè vùng chọn. Xem thêm [giới hạn theo ứng dụng](https://github.com/NienCongChua/NBoard/blob/main/docs/tuong-thich.md).

## Phạm vi kiểm thử

Trong [lần chạy CI trước khi tăng phiên bản](https://github.com/NienCongChua/NBoard/actions/runs/52552944820), các bài giao diện chạy trong container trên màn hình ảo. [Debian 13](https://github.com/NienCongChua/NBoard/actions/runs/52552944820/job/162599794103) đã thử Chromium trên X11 và Sway. [Fedora 45](https://github.com/NienCongChua/NBoard/actions/runs/52552944820/job/162599793794) có thử GTK và XIM nhưng bỏ qua Chromium. Các bài Chromium này chưa kiểm tra riêng `vans.com` trong ô nhập.

Lần chạy này không bao gồm GNOME Shell, KWin, VS Code, Snap thật hay màn hình và GPU vật lý. Xem [đối chiếu mã, kiểm thử và các lỗi còn ghi nhận](https://github.com/NienCongChua/NBoard/blob/main/docs/doi-chieu.md).
