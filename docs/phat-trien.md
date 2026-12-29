# Phát triển và kiểm thử

[Trang chính](../README.md) · [Yêu cầu biên dịch](su-dung.md#biên-dịch-từ-mã-nguồn) · [Đối chiếu tính năng và giới hạn](doi-chieu.md)

## Bắt đầu

Chạy từ thư mục gốc của kho trên Linux. Các lệnh Cargo trong [Makefile](../Makefile) dùng `--locked --offline` khi dựng và thử. `make test` không tự chạy các bài giao diện cần tính năng `gui-tests` hoặc `webkit-tests`.

```sh
make all          # dựng toàn bộ workspace ở chế độ release
make test         # kiểm thử workspace
make check        # kiểm tra định dạng và chạy Clippy với -D warnings
make stress       # kiểm thử tải của lõi ở chế độ release
make bench        # đo thời gian xử lý mỗi phím
```

`make dictionary` chạy riêng bài `word_boundaries` bị bỏ qua mặc định. Cần `/usr/share/dict/american-english` hoặc đặt `NBOARD_WORDS` trỏ tới danh sách từ. `python3 scripts/vscode.py test` kiểm tra cách tạo và gỡ lối mở trong thư mục tạm, không khởi động VS Code.

Với bản sửa lỗi, thêm ca tái hiện trước, chạy `make check`, `make test` và các bài giao diện liên quan. Giữ tương thích Rust 1.74, không thêm crate bên ngoài. Khi chưa xác nhận được ô nhập, tránh sửa nhầm ô khác hoặc biến đổi phím trong ô mật khẩu. Xem [thông tin cần có khi báo lỗi](../README.md#đóng-góp).

## Kiểm thử giao diện

Bộ thử dùng Xvfb và thư mục nhà tạm. Chuẩn bị GTK 3, libX11, libXtst, `xvfb-run`, `xauth`, `dbus-run-session`, `xwininfo`, `xclip` cùng ứng dụng hoặc môi trường cần thử. Các trang thử Chromium được phục vụ qua HTTP trên `127.0.0.1` với cổng tạm. Dùng văn bản giả cho cả ô thường và ô mật khẩu.

| Lệnh | Phạm vi |
| --- | --- |
| `make integration` | GTK và XIM, vùng chọn, mật khẩu, cài đặt và hoàn tác. Bài đổi bộ gõ chỉ chạy khi `im-config -l` liệt kê `xim` |
| `make widgets` | GTK 3 và Qt 5, NFC và NFD, Ctrl+Space, gạch chân, gõ tắt dài và quyền tệp. Cần Python 3, PyGObject và PyQt5. Dùng `NBOARD_TEST_QT=6 make widgets` với PyQt6 và `NBOARD_TEST_PYTHON` để chọn Python |
| `make browser` | Chromium X11, ô trên trang, thanh địa chỉ, gợi ý URL và ứng dụng chậm |
| `make browser-startup`, `make browser-repeat` | Lúc khởi động, tự đổi ô và gõ lặp |
| `make browser-plain` | Phiên X11 đặt `QT_ACCESSIBILITY=0` và bỏ hai biến trợ năng ưu tiên cao hơn. Không tự xác nhận cây thực tế trong mọi bản trình duyệt |
| `NBOARD_TEST_ELECTRON=/duong/dan/electron make browser-plain` | Cửa sổ Electron riêng, gõ dồn và sửa dấu |
| `make browser-suggest` | `contenteditable`, gợi ý của trang và mật khẩu sau Tab |
| `make typing-test` | Trang tự xóa ô sau Space, 0–120 ms mỗi phím. Thử tải bằng `NBOARD_TEST_TYPING_WORKERS=4 taskset -c 0,1 make typing-test` khi có hai CPU này |
| `make firefox`, `make firefox-bar` | Firefox với trang khựng 145 ms, sửa giữa từ và tự điền thanh địa chỉ |
| `make office`, `make webkit` | LibreOffice Writer với Backspace và AutoCorrect, WebKitGTK 6 trên GTK 4 |
| `make code-test`, `make code-suggest` | VS Code với hồ sơ tạm, terminal và danh sách gợi ý. Chọn tệp thực thi qua `NBOARD_TEST_CODE_BIN` |
| `make code-stall` | Tạm dừng tiến trình hiển thị của hồ sơ thử riêng trong 900 hoặc 1.150 ms |
| `make code-load`, `make code-editor-load` | Nhiều terminal VS Code đồng thời hoặc trình soạn thảo khi tự lưu |
| `make wayland`, `make kwin`, `make sway`, `make gnome` | Weston, KWin, Sway và GNOME Shell trong phiên lồng trên X11 |
| `NBOARD_TEST_GTK_ONLY=1 make gnome`, `NBOARD_TEST_GTK_ONLY=1 make kwin` | Chỉ thử GTK trong GNOME Shell hoặc KWin |
| `make compositors` | `default` và `rollback` với Sway, labwc, river và niri. Có thể bỏ qua chương trình chưa cài |
| `make slow-firefox` | Lần lượt Sway, KWin và GNOME. Trang chậm, Tab sang ô mật khẩu và xóa ô sau Enter. Nếu một bước lỗi, Make có thể dừng trước bước sau |
| `NBOARD_TEST_SWAY_NO_BROWSER=1 make sway` | GTK trên Sway khi không có Chromium |
| `make sway-stall`, `make sway-browser` | Sway bị khựng hoặc Chromium do NBoard khởi động trên Wayland |
| `make portal` | GTK 3 qua cổng IBus và dịch vụ Qt tại địa chỉ Snap có thể dùng. Cần thử gói Snap thật riêng |
| `NBOARD_TEST_FLATPAK=1 make integration` | GTK trong `flatpak build` với SDK từ `/usr`. Cần Flatpak, GTK 3 và ibus-gtk3. Có thể trỏ `NBOARD_TEST_IBUS_LIBS` tới thư mục chứa `im-ibus.so` và `libibus-1.0.so.5` |
| `make latency` | Thời gian tới khi ô khớp với phím vừa gửi hoặc phím kế tiếp, ở chế độ tắt và Telex. Báo số mẫu, p50, p95, p99. Thêm `NBOARD_TEST_LATENCY=1` cho từng bài hỗ trợ, ví dụ `NBOARD_TEST_LATENCY=1 make browser` |

Dùng `NBOARD_TEST_COMPOSITOR=labwc make sway` hoặc thay `labwc` bằng `river`, `niri` hay `cosmic-comp`. Chọn trình duyệt bằng `NBOARD_TEST_BROWSER=brave make browser`. Kiểm tra riêng [tên miền và email](doi-chieu.md#tên-miền-và-email) vì các bài trình duyệt không bao gồm mọi chuỗi trong bài lõi.

[CI](../.github/workflows/ci.yml) dùng [distro.sh](../.github/distro.sh) trong container dùng một lần. Script cài phụ thuộc và tạo tài khoản thử bên trong container. Không chạy trực tiếp trên máy đang dùng. Xem các dòng `== gui` và `PASS` trong log để biết bài nào thực sự chạy.

## Cấu trúc mã nguồn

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

## Đóng gói

Để kiểm tra gói cho chính máy đang dùng, chạy `make all` rồi `cargo run --offline --locked --example package -- --native`. [Công cụ đóng gói](../examples/package.rs) kiểm tra kiến trúc ELF, bộ nạp và thư viện C. Chế độ đóng gói đầy đủ cần các bản dựng GNU và musl cho bốn kiến trúc, thư viện Alpine và sysroot tương ứng. Hai lệnh sau dành cho môi trường đã chuẩn bị sẵn các bản dựng.

```sh
cargo run --offline --locked --example package -- --alpine /duong-dan/den/sysroots
cargo run --offline --locked --example package
```

[Workflow Release](../.github/workflows/release.yml) có quy trình riêng. Bản dựng đồ họa dùng Debian 12 và Alpine trên x86-64 và ARM64. Bước kiểm tra glibc từ chối yêu cầu mới hơn 2.34. Các bản CLI tĩnh có thêm i686 và ARMv7.

Khi chuẩn bị phát hành, đối chiếu phiên bản trong [Cargo.toml](../Cargo.toml), tên gói trong [ghi chú](../.github/release.md) và thẻ `v<phiên bản>` nếu dùng thẻ. Workflow chạy thủ công hoặc từ thẻ có thể tạo bản nháp với các gói và `SHA256SUMS` nếu bản phát hành chưa tồn tại. Việc công bố là bước riêng. Gói do công cụ hiện tại tạo chỉ kèm `README.md`, `LICENSE` và `THIRD-PARTY.md` trong nhóm tài liệu của dự án. Hình và hướng dẫn chi tiết nằm trong kho mã.

## Nguồn tham khảo

Copyright (c) 2026 Richard. Xem [MITNC-1.0](../LICENSE), đặc biệt Mục 2, và [mẫu the-shop/mitnc](https://github.com/the-shop/mitnc). Rust, các thư viện hệ thống và phần mềm chạy cùng có giấy phép riêng.

Danh sách từ tiếng Anh lấy từ SCOWL, xem [THIRD-PARTY.md](../THIRD-PARTY.md). Nhận diện tiếng Anh theo ngữ cảnh, sửa phím thừa và chế độ Vim lấy cảm hứng từ [Ngó Sen](https://github.com/ngosen/ngosen). NBoard tự viết các phần này, không dùng mã hoặc dữ liệu của Ngó Sen.
