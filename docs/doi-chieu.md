# Đối chiếu tính năng và giới hạn

[Trang chính](../README.md) · [Cách sử dụng](su-dung.md) · [Tương thích](tuong-thich.md) · [Chạy kiểm thử](phat-trien.md)

Mốc đối chiếu là [main tại c1edd5e](https://github.com/NienCongChua/NBoard/commit/c1edd5e456f1ac1bee7713540e09b474d87118cd) so với [v0.3.2 tại bd59535](https://github.com/NienCongChua/NBoard/releases/tag/v0.3.2). Hai mốc cùng ghi `0.3.2` trong `Cargo.toml` nhưng cách nhau 25 commit. Khi thử bản tự dựng, ghi cả kết quả `git rev-parse --short HEAD`.

- **Còn đúng** khi mã hoặc kiểm thử xác nhận tính năng hay giới hạn trong phạm vi ghi ở bảng.
- **Đã sửa một phần** khi có thay đổi cho tình huống cụ thể. Phần chưa có bằng chứng vẫn cần kiểm tra.
- **Chưa xác minh** khi chỉ có báo cáo cũ, phép thử riêng hoặc chưa có bài kiểm thử tương ứng. Các cảnh báo này vẫn cần lưu ý.

## Tên miền và email

| Tình huống | Kết luận và bằng chứng |
| --- | --- |
| `vans@example.com` | **Đã sửa ở v0.3.2 trong phạm vi nhận diện `@`.** `bd59535` phục hồi phím đã gõ khi còn đủ thông tin. [Bài lõi](../tests/features.rs) `addresses_keep_the_name_as_typed` có cả trường hợp tắt `code` cho `ván@example.com`. [CI Debian 13 của v0.3.2](https://github.com/NienCongChua/NBoard/actions/runs/52160574705/job/161292296319) đã chạy bài email. |
| `vans.com`, `vans.txt`, `vans_count` rồi Space | **Đã sửa một phần sau v0.3.2.** `0869785` thêm nhận diện đuôi đã biết và dấu hiệu mã. `39bcd3f` thêm `signs_of_code_keep_the_word_before_them`. Bài này đạt trên CI với cấu hình mặc định, kể cả đối chứng `vans.tooi` → “ván.tôi”. Xem [Session::address, dotted và as_typed](../src/lib.rs) và [danh sách đuôi](../src/english.rs). |
| Chữ đã ghi trước dấu chấm | **Còn giới hạn.** [Composer](../src/compose.rs) có thể chốt phần đầu ngay tại dấu chấm. Bài `an_address_is_committed_as_typed` cho `ddawng.nhaapj@vieetj.com` → `đăng.nhaapj@vieetj.com`. Bài `matches_the_batch_converter` trong [GTK](../gtk/src/preedit.rs) chủ động bỏ qua trường hợp chữ sau dấu chấm. |
| Email nhiều đoạn trong Chromium và KWin | **Chưa xác minh hết.** [Chromium X11](../tests/gui/chromium.rs) có ca `vans@vieetj.com` khi soạn tạm. [Bài GTK trên Wayland](../tests/gui/sway.rs) bỏ qua email nhiều đoạn trên KWin. Phần đầu như `ddawng.` có thể vẫn mang dấu. |

Trong chế độ sửa trực tiếp, `dotted` xét đuôi lúc kết thúc từ nếu bật `code`. Với một số đuôi, phần trước phải là từ tiếng Anh đã biết. `join` chỉ lưu tiền tố dài tối đa 20 ký tự trước dấu nối. Muốn đổi phần đã hiển thị, ứng dụng còn phải cho thay đoạn ấy. Gợi ý URL trên thanh địa chỉ và nhận diện tên miền khi gõ là hai phép thử khác nhau.

**Phép thử riêng được báo lại, chưa tái chạy.** Không thấy ca `vans.com` trong các bài GUI đã lưu ở hai mốc. Bảng dưới ghi nhận đúng cấu hình được báo, chưa có log gốc trong kho để kiểm tra độc lập.

| Môi trường | Kết quả được báo với `vans.com` |
| --- | --- |
| Chromium 159, X11, main, có cây trợ năng | `vans.com` |
| Chromium 159, X11, main, soạn tạm không có cây trợ năng | `ván.com` |
| Chromium 159, X11, v0.3.2 | Vẫn gặp lỗi trong phép thử |
| GTK 3 qua IBus và XIM trong phép thử | `vans.com` |

Để đối chiếu lại, dùng cùng phiên X11, cùng bản trình duyệt và cùng loại ô trống. Gõ từng phím, ghi kết quả trước và sau Space cho từng chuỗi trong bảng. Ghi cả phiên bản, trạng thái cây trợ năng thực tế và chế độ soạn. Thử riêng GTK 3 qua IBus, XIM và từng đường Wayland. `make browser` và `make browser-plain` giúp kiểm tra môi trường, chưa thay thế phép thử này.

## Lõi và thiết lập

Các tên bài ở bảng dưới thuộc [tests/features.rs](../tests/features.rs), [tests/telex.rs](../tests/telex.rs), [tests/properties.rs](../tests/properties.rs) hoặc mô-đun được dẫn. Bài lõi chạy với dữ liệu mẫu, kết quả trong từng ứng dụng còn tùy đường nhập.

| Nhóm | Phân loại và căn cứ |
| --- | --- |
| Telex, VNI, chữ hoa, HĐQT, hàng số và bàn phím số | **Còn đúng.** [Lõi gõ](../src/telex.rs), `vietnamese`, `every_syllable_can_be_typed`, `vni_digits_and_numbers` và `keypad_digits_are_vni_keys_only_when_they_mean_digits`. `209ce1e` thêm phím số, `bd59535` bổ sung Đắk, Lắk. |
| Lặp phím để hủy dấu và sửa phím cạnh nhau | **Còn đúng.** `repeated_key_cancels_tone_then_appends_visibly`, `adjacent_key_recovery` và `backspace_gives_the_keys_back`. `20b7926` giữ thao tác hủy có chủ ý. Backspace ngay sau một số thay đổi tự động có thể hoàn tác cả từ. |
| Tiếng Anh, đường dẫn, tùy chọn dòng lệnh, tên biến | **Còn đúng có điều kiện.** `english_in_a_vietnamese_sentence` thử hai nghĩa của `bus`, `code_is_left_alone` thử đường dẫn, `--force` và `getUserById`. Vẫn có thể đoán sai. Ví dụ cũ `file nayf too large` → “file này tô large” chưa được kiểm lại nguyên câu. |
| Sửa phím thừa, thiếu chữ, dính từ khi Space | **Còn đúng.** `slips_are_repaired_at_the_end_of_a_word`. **Đã sửa một phần** việc tách nhầm từ Anh như `server`, `after` ở `f5d1b44` và `a1690d1`. |
| Gõ ngắn, chat, LaTeX, phím đảo hoặc lặp, đoán dấu | **Còn đúng.** `optional_shorthand_and_symbols`, `a_key_hit_twice_is_repaired_when_asked_for` và `marks_are_guessed_when_asked`. `39bcd3f` mở rộng `typo` cho phím lặp. [Đoán dấu](../src/guess.rs) vẫn thử nghiệm, các tùy chọn này tắt sẵn. |
| Gõ tắt, nhập UniKey và EVKey | **Còn đúng với định dạng hỗ trợ.** [Lệnh nhập](../src/commands.rs), [`files_are_read_line_by_line`](../src/settings.rs) và `macros_keep_the_case`. Chưa xác minh mọi phiên bản tệp xuất. |
| Thiết lập riêng, nhớ Ctrl+Space, Vim và cửa sổ GTK 3 | **Còn đúng có điều kiện.** `7832e6c`, [cấu hình](../src/settings.rs), [cửa sổ](../src/window.rs), `vim_commands_pass_until_insert_mode`. Cần nhận diện được ứng dụng. Phím Vim tự định nghĩa có thể làm lệch trạng thái. Thay đổi không nhất thiết áp dụng ngay phím kế tiếp. |
| Unicode, TCVN3 và VNI Windows | **Còn đúng.** [Bảng mã](../src/charset.rs) và `charsets_round_trip_for_every_syllable`. TCVN3 không phân biệt hoa thường cho chữ có dấu thanh. |
| Ghi trực tiếp, sửa từ cũ, NFC và NFD | **Đã sửa một phần.** `aac4825`, `1fb7884`, `31959f4` và `editing_on_both_sides_never_touches_the_neighbours`. Cần đúng văn bản, con trỏ và đơn vị xóa. [Bài GTK và Qt](../tests/widgets/run.sh) thử ô thật nhưng không chạy trong CI dưới đây. |
| Soạn tạm khi lệnh xóa bị bỏ qua | **Còn đúng.** `8a77a60` thêm soạn tạm, `8de3155` cho [GTK](../gtk/src/preedit.rs) thử lại khi đổi ô. Xem `automatic_fallback_is_scoped_to_the_focused_field`. CI có ca trên GTK 3 X11 và Sway. Ứng dụng vẫn có thể gạch chân. |
| Ctrl+Space khôi phục từ đã gõ | **Còn đúng có điều kiện.** `words_typed_before_switching_on_are_rescued`. `cb6f711`, `2e472d1` và [bài Qt](../qt/src/main.rs) `rescue_requires_the_latest_text_at_the_original_caret` giới hạn sửa nếu chưa xác nhận được con trỏ. |
| Gợi ý, kiểm chính tả và Windows | **Còn thiếu ở mốc này.** [Tùy chọn](../src/settings.rs) và [lệnh](../src/main.rs) không có danh sách gợi ý hay từ điển kiểm chính tả tiếng Việt. [Trình cài](../install.sh) và [workflow](../.github/workflows/release.yml) nhắm Linux. Gợi ý của trình duyệt và IntelliSense là của ứng dụng. |

## Ứng dụng chậm và chuyển ô

| Tình huống | Phân loại và căn cứ |
| --- | --- |
| Chromium, Electron, thanh địa chỉ, trang tự xóa ô và Tab | **Đã sửa một phần.** `c43db3d` và `8e3e3bb` xử lý thứ tự phím, Enter và gợi ý. `3e04b76` bổ sung bài kiểm thử. CI có ca Chromium khựng 900 ms. [Đường ATK](../gtk/src/accessible.rs) vẫn có giới hạn hàng đợi 4 giây. Chưa loại trừ mất phím sau Tab khi trang treo nhiều giây. |
| VS Code, IntelliSense và terminal | **Đã sửa một phần.** `1f39626` sửa nhận diện lối mở, `7b4381b` xử lý trình soạn thảo im lặng, `2eb1c29` chờ xterm.js. [Terminal](../gtk/src/terminal.rs) có nhánh bỏ Enter khi hết 1.200 ms mà chưa xác nhận. Tải cao vẫn cần thử lại. |
| Firefox trên GNOME, KWin, Sway và niri | **Đã sửa một phần.** `7b79481` xử lý con trỏ và gợi ý trên KWin, `af7d7e8` xử lý con trỏ cũ trên GNOME. Riêng với input-method-v2 như Sway và niri, `9f196e0`, `4895453`, `4ba54e1` và `8de512c` cải thiện con trỏ, chữ đầu sau Tab, trang chậm và Enter. [Cơ chế chuyển ô](../src/turn.rs) vẫn có thể chuyển nguyên phím khi gõ dồn. |
| KWin gần treo | **Chưa xác minh đã hết lỗi.** `d0f990a` và `391def1` ghi nhận mất hoặc đảo phím sau Tab với GTK 3 trên KWin 5.27 và 6.8 khi chỉ chạy 1–3 ms giữa những lần dừng 60–150 ms. Ở phép thử cũ, từ 5 ms hoặc khi chỉ ứng dụng trễ 200 ms, mật khẩu vẫn đúng. Đây là số đo của cấu hình đó. |

[Báo cáo PR #11](https://github.com/NienCongChua/NBoard/pull/11) ghi nhận trên Ubuntu 24.04 trong container rằng `make kwin` vẫn cho “dầu ds” thay vì “đấu” ở 10 ms mỗi phím. Trong `make slow-firefox` trên KWin, trang mất 380 ms để xóa ô sau Enter có thể cho “ãin” thay vì “xin”. Hai lỗi cũng xuất hiện ở v0.3.2. Báo cáo còn nêu lỗi `make portal`, `make dictionary`, kết quả thiếu ổn định ở `make code-load` và mất Enter làm dính dòng khi chạy đồng thời sáu cửa sổ Firefox trên niri. Những ca này chưa được tái chạy ở đây. Kết quả portal đạt trên CI ở cấu hình khác chưa loại trừ lỗi đã báo.

## Tích hợp và phân phối

| Nhóm | Phân loại và căn cứ |
| --- | --- |
| Cài theo tài khoản, hoàn tác, IBus, Fcitx 5, `doctor` | **Còn đúng có điều kiện.** [Trình cài](../src/install.rs), [đăng nhập](../src/install/login.rs), [desktop](../src/install/desktop.rs), [chẩn đoán](../src/install/doctor.rs), `12d8f89` và [bài tích hợp](../tests/gui.rs). Đổi bộ gõ phụ thuộc im-config và phiên đăng nhập. Không thấy dòng `PASS nboard use with im-config` trong log CI này. `doctor` không kiểm tra từng ô. |
| GTK, Qt, XIM, Firefox, VTE, Writer và WebKitGTK | **Còn đường hỗ trợ trong mã.** [GTK](../gtk/src/lib.rs), [Qt](../qt/src/main.rs), [XIM](../xim/src/protocol.rs), [Writer](../gtk/src/office.rs), [WebKitGTK](../gtk/src/webkit.rs). **Chưa xác minh** toàn bộ ứng dụng và phiên bản nêu dưới đây. XIM thuần thiếu thông tin mật khẩu và văn bản. `39bcd3f` bổ sung nhận diện dòng ẩn của VTE khi đọc được PTY trên x86-64 hoặc ARM64 với `ICANON` bật và `ECHO` tắt. |
| GNOME, KWin, Weston, Sway, Hyprland, niri, labwc, river và COSMIC | **Còn đúng theo giao thức.** [GNOME](../qt/src/gnome.rs), [Wayland](../wayland/src/wire.rs), [khởi động](../src/install/compositors.rs) và [bài cấu hình](../tests/compositors.rs). Weston cần cấu hình tay. Bài thử có thể bỏ qua chương trình vắng mặt. |
| GTK cũ, trợ năng và mật khẩu Wayland | **Đã sửa một phần.** `31959f4`, `ef076a3`, [xử lý ô](../wayland/src/v2.rs), [mô-đun GTK](../gtk/src/peer.rs), `hidden_text_is_a_password`. Ubuntu 22.04 có thử ô bị cô lập. Giữ cảnh báo [ô không rõ loại](tuong-thich.md#ô-không-báo-rõ-loại). |
| Flatpak và Snap | **Đã sửa một phần.** `c841d34` thêm cổng, `ef076a3` có thể [đổi thiết lập từng Flatpak](../src/sandbox.rs), `c78c679` xử lý lỗi Snap với AppArmor gặp ở v0.3.0. [Dịch vụ IBus](../qt/src/gnome.rs) vẫn có nhánh soạn tạm cho Firefox. **Chưa xác minh** việc khắc phục lỗi gõ đè vùng chọn của GTK 3 qua cổng, GTK 4 Snap, Qt 5 cũ và plugin Qt 5.9. |
| Quyền riêng tư | **Còn đúng ở phạm vi lõi.** [Lõi](../src/lib.rs) ghép dấu cục bộ, không cần clipboard, kết nối mạng hay theo dõi bàn phím toàn hệ thống. Khi sửa từ trong [Zed](../xim/src/probe.rs), NBoard có thể [đọc vùng chọn PRIMARY](../xim/src/main.rs). Trên Wayland, bộ gõ nhận phím qua giao thức nhập liệu và có thể hỏi trợ năng. Không nên suy rộng kết luận về lõi cho mọi tích hợp. [Học từ tệp](../src/guess.rs) lưu dữ liệu cục bộ. Trình cài cần mạng. |
| Rust và phụ thuộc | **Còn đúng.** [Cargo.lock](../Cargo.lock) chỉ có năm gói trong workspace. CI Debian 12 và Ubuntu 22.04 dùng rustc 1.74.0. Giao diện vẫn cần thư viện hệ thống. |
| Gói dựng sẵn | **Còn đúng với v0.3.2.** [SHA256SUMS](https://github.com/NienCongChua/NBoard/releases/download/v0.3.2/SHA256SUMS) có bốn gói desktop cho x86-64 và ARM64, GNU hoặc musl, cùng bốn CLI gồm cả i686 và ARMv7. Hai bản GNU trong [lần dựng gói](https://github.com/NienCongChua/NBoard/actions/runs/52165270298) đều ghi `Needs glibc 2.34`. |

## CI đã chạy gì

[CI của c1edd5e](https://github.com/NienCongChua/NBoard/actions/runs/52420366761) có 12 job thành công. Một job chạy `make check`. Mỗi job trong 11 môi trường Linux có 244 bài workspace đạt, 0 lỗi và 1 bài bỏ qua (`word_boundaries` cần danh sách từ cục bộ), tính trước phần GUI.

- Cả 11 đều đạt các bài GTK 3 trên Sway, GTK và XIM trên X11, cài đặt và hoàn tác. 10 job có bài cổng IBus, trừ [Ubuntu 22.04](https://github.com/NienCongChua/NBoard/actions/runs/52420366761/job/162154483780).
- Debian 12, [Debian 13](https://github.com/NienCongChua/NBoard/actions/runs/52420366761/job/162154483927) (cả ARM64), [Arch](https://github.com/NienCongChua/NBoard/actions/runs/52420366761/job/162154483551) và openSUSE Tumbleweed có Chromium X11, Sway và khởi động. Arch còn có GTK và foot trên niri, Firefox với trang chậm trên Sway.
- [Fedora 45](https://github.com/NienCongChua/NBoard/actions/runs/52420366761/job/162154483931) ghi `== Sway without Chromium`, không chạy nhóm `NBOARD_TEST_CHROMIUM=1` dù [script](../.github/distro.sh) có cài gói Chromium. Script kiểm tra `command -v chromium` trước khi thêm bài. Ubuntu 22.04, 24.04, 26.04 và Alpine 3.25 (cả ARM64) cũng chạy không có Chromium.
- Lần CI này không chạy `browser-plain`, `browser-suggest`, `typing-test`, VS Code, GNOME Shell hay KWin. Tắt dịch vụ AT-SPI trong bài Sway không tương đương với Chromium X11 không có cây trợ năng.

## Phạm vi thử nghiệm trước đây

Các ghi nhận dưới đây đến từ [README ở mốc đối chiếu](https://github.com/NienCongChua/NBoard/blob/c1edd5e456f1ac1bee7713540e09b474d87118cd/README.md) và lịch sử dự án. Chưa xác minh lại từng tổ hợp trên mã hiện tại.

- X11 và Linux Mint 22. Các phiên bản từng được nêu gồm Chromium 152–159, Chrome 159, Brave 1.101, Edge 159, Vivaldi 8.3, Firefox 152–162, VS Code 1.125–1.151, Qt 5.15 và 6.12, Writer và Calc 24.2, WebKitGTK 6, xfce4-terminal, Zed 1.18.1 và xed qua XIM.
- X11 với Flatpak gồm GNOME Text Editor, Mousepad và KWrite. Snap trên máy ảo Ubuntu 24.04 có AppArmor ghi nhận Firefox 162, Chromium và QOwnNotes (Qt 6.10) gõ được. Các lỗi [GTK 4 và Qt cũ](tuong-thich.md#flatpak-và-snap) vẫn cần kiểm tra riêng.
- Máy ảo từng thử đăng nhập Plasma, labwc, GNOME, COSMIC và Hyprland. Màn hình khóa được báo đã thử với GNOME và Plasma. Hyprland có foot, Alacritty, Kitty và GTK 3. niri với GPU ảo virgl có foot, Firefox 162 và Chromium 159.
- Có báo cáo thử Sway, river, niri, cosmic-comp và GNOME Shell trong container. Chưa có bằng chứng ở hai mốc về việc dùng màn hình và GPU vật lý hay thử trực tiếp trên máy ARM hoặc i686 thật. Job ARM64 trong CI chỉ xác nhận phạm vi runner đó.
