#!/bin/sh
# Install NBoard for the current user with one command:
#
#   curl -fsSL https://raw.githubusercontent.com/NienCongChua/NBoard/main/install.sh | sh
#
# The script picks the newest release for this machine's architecture and C
# library, checks its SHA-256 sum, installs it under ~/.local and makes NBoard
# the default input method: at once on GNOME (Wayland), from the next login on
# KDE Plasma and X11. It never uses sudo.
# Without a prebuilt package it builds from source when Rust is installed.
#
# Options (environment variables):
#   NBOARD_NO_DEFAULT=1  install only, keep the current input method
#   NBOARD_SOURCE=1      always build from source
set -eu

REPO=${NBOARD_REPO:-NienCongChua/NBoard}
RELEASES=${NBOARD_RELEASES:-https://github.com/$REPO/releases/latest/download}
MIN_GLIBC=2.34

say() { printf '%s\n' "$*"; }
die() {
    printf 'NBoard: %s\n' "$*" >&2
    exit 1
}

fetch() {
    if command -v curl >/dev/null 2>&1; then
        curl -fsSL --retry 2 -o "$2" "$1"
    elif command -v wget >/dev/null 2>&1; then
        wget -q -O "$2" "$1"
    elif command -v python3 >/dev/null 2>&1; then
        python3 -c 'import sys, urllib.request; urllib.request.urlretrieve(sys.argv[1], sys.argv[2])' "$1" "$2"
    else
        die "Cần curl, wget hoặc python3 để tải NBoard."
    fi
}

[ "$(uname -s)" = Linux ] || die "NBoard chỉ hỗ trợ Linux."
if [ "$(id -u)" = 0 ]; then
    die "Hãy chạy bằng tài khoản thường, không dùng sudo. NBoard cài riêng cho từng tài khoản."
fi
[ -n "${HOME:-}" ] && [ -d "$HOME" ] || die "Không tìm thấy thư mục nhà (HOME)."
for tool in tar sha256sum mktemp; do
    command -v "$tool" >/dev/null 2>&1 || die "Thiếu chương trình $tool."
done

case "$(uname -m)" in
x86_64 | amd64) cpu=x86_64 ;;
i386 | i486 | i586 | i686) cpu=i686 ;;
aarch64 | arm64) cpu=aarch64 ;;
armv7* | armv8l) cpu=armv7 ;;
*) die "Chưa hỗ trợ kiến trúc $(uname -m)." ;;
esac

# glibc or musl, and whether this glibc is new enough for the packages.
libc=gnu
glibc_ok=1
if ls /lib/ld-musl-* >/dev/null 2>&1 || ldd --version 2>&1 | grep -qi musl; then
    libc=musl
    # Every Alpine desktop has it, a bare system does not.
    [ -e /usr/lib/libgcc_s.so.1 ] || [ -e /lib/libgcc_s.so.1 ] ||
        die "Thiếu thư viện libgcc. Cài bằng: apk add libgcc (hoặc gói tương đương), rồi chạy lại."
else
    version=$(getconf GNU_LIBC_VERSION 2>/dev/null | sed -n 's/^glibc //p')
    if [ -n "$version" ]; then
        oldest=$(printf '%s\n%s\n' "$MIN_GLIBC" "$version" | sort -t. -k1,1n -k2,2n | head -n 1)
        [ "$oldest" = "$MIN_GLIBC" ] || glibc_ok=
    fi
fi
abi=
[ "$cpu" = armv7 ] && abi=eabihf

work=$(mktemp -d "${TMPDIR:-/tmp}/nboard-install.XXXXXX")
trap 'rm -rf "$work"' EXIT
trap 'exit 1' INT TERM

say "NBoard: tìm bản phát hành mới nhất cho $cpu ($libc)..."
fetch "$RELEASES/SHA256SUMS" "$work/SHA256SUMS" || die "Không tải được danh sách gói từ $RELEASES."
release=$(sed -n 's/.*\(nboard-[0-9][0-9.]*\)-.*/\1/p' "$work/SHA256SUMS" | head -n 1)
[ -n "$release" ] || die "Danh sách gói không hợp lệ."
package=
if [ -z "${NBOARD_SOURCE:-}" ] && [ -n "$glibc_ok" ]; then
    package=$(sed -n "s/^[0-9a-f]\{64\}  \($release-$cpu-linux-$libc$abi\.tar\.gz\)\$/\1/p" "$work/SHA256SUMS" | head -n 1)
fi

if [ -n "$package" ]; then
    say "NBoard: tải $package..."
    fetch "$RELEASES/$package" "$work/$package" || die "Không tải được $package."
    (cd "$work" && grep "  $package\$" SHA256SUMS | sha256sum -c - >/dev/null) ||
        die "Gói tải về không khớp SHA-256, đã dừng cài đặt."
    tar -xzf "$work/$package" -C "$work"
    installer="$work/${package%.tar.gz}/nboard"
else
    # No prebuilt package for this system: build the same release from source.
    command -v cargo >/dev/null 2>&1 || {
        if [ -z "$glibc_ok" ]; then
            say "Gói dựng sẵn cần glibc $MIN_GLIBC trở lên."
        else
            say "Chưa có gói dựng sẵn cho $cpu ($libc)."
        fi
        say "Có thể cài Rust từ https://rustup.rs cùng thư viện phát triển libX11,"
        say "wayland-client và xkbcommon, rồi chạy lại lệnh này để NBoard tự biên dịch."
        exit 1
    }
    tag="v${release#nboard-}"
    say "NBoard: biên dịch $tag từ mã nguồn..."
    fetch "https://github.com/$REPO/archive/refs/tags/$tag.tar.gz" "$work/source.tar.gz" ||
        die "Không tải được mã nguồn $tag."
    mkdir "$work/source"
    tar -xzf "$work/source.tar.gz" -C "$work/source" --strip-components=1
    (cd "$work/source" && cargo build --release --workspace --locked --offline) ||
        die "Biên dịch thất bại. Kiểm tra các thư viện phát triển libX11, wayland-client và xkbcommon."
    installer="$work/source/target/release/nboard"
fi

"$installer" install >/dev/null
nboard="$HOME/.local/bin/nboard"
say "NBoard: đã cài $("$nboard" --help | head -n 1) vào $HOME/.local."

if [ -n "${NBOARD_NO_DEFAULT:-}" ]; then
    say "Giữ nguyên bộ gõ hiện tại. Đặt NBoard làm mặc định bằng: $nboard default"
else
    "$nboard" default || say "Chưa đặt được NBoard làm mặc định. Xem thông báo phía trên."
    say ""
    if [ "${XDG_SESSION_TYPE:-x11}" = wayland ] && "$nboard" doctor 2>/dev/null; then
        say "Gõ được tiếng Việt ngay, không cần đăng xuất."
    else
        say "Đăng xuất rồi đăng nhập lại để bắt đầu gõ tiếng Việt."
    fi
    say "Nếu chưa gõ được, chạy: $nboard doctor"
fi
say "Gõ Telex: aa=â aw=ă ee=ê oo=ô ow=ơ uw=ư dd=đ, dấu s f r x j, bỏ dấu z. Ctrl+Space bật hoặc tắt."
say "Gỡ cài đặt: $nboard uninstall"
