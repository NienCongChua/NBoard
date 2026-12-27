#!/bin/sh
# Build and test NBoard inside a fresh container of a distribution, as root:
#
#   docker run --rm --init --shm-size=1g --security-opt seccomp=unconfined \
#       -v "$PWD:/src:ro" debian:13 sh /src/.github/distro.sh
#
# Chromium needs its sandbox, which the default seccomp profile forbids.
#
# "package DIR" builds the release package of this machine into DIR instead.
set -eu
. /etc/os-release
export DEBIAN_FRONTEND=noninteractive
# Xlib drops accented text in the C locale.
export LANG=C.UTF-8
rust=
case "$ID" in
debian | ubuntu)
    apt-get update -qq
    apt-get install -qqy --no-install-recommends ca-certificates curl gcc libc6-dev \
        libgtk-3-0 libx11-6 libxtst6 libwayland-client0 libxkbcommon0 ibus-gtk3 dbus \
        xvfb xauth x11-utils xclip fontconfig fonts-dejavu-core sway at-spi2-core >/dev/null
    # Ubuntu has Chromium only as a snap.
    [ "$ID" = ubuntu ] || apt-get install -qqy --no-install-recommends chromium >/dev/null
    # Exercise a terminal without surrounding text on the Debian 13 runners.
    if [ "$ID:$VERSION_ID" = debian:13 ] && [ "${1:-}" != package ]; then
        apt-get install -qqy --no-install-recommends foot >/dev/null
    fi
    # The Rust of these is older than 1.74.
    case "$VERSION_ID" in
    12 | 22.04) rust=1.74.0 ;;
    *) apt-get install -qqy cargo >/dev/null ;;
    esac
    ;;
fedora)
    dnf install -qy --setopt=install_weak_deps=False cargo gcc gtk3 libX11 libXtst libwayland-client libxkbcommon ibus-gtk3 gtk3-immodule-xim \
        dbus-daemon xorg-x11-server-Xvfb xorg-x11-xauth xwininfo xclip dejavu-sans-fonts \
        util-linux procps-ng sway labwc chromium at-spi2-core >/dev/null
    ;;
arch)
    pacman -Syu --noconfirm --needed rust gcc gtk3 libxtst wayland libxkbcommon ibus dbus \
        xorg-server-xvfb xorg-xauth xorg-xwininfo xclip ttf-dejavu \
        sway labwc niri foot chromium firefox at-spi2-core >/dev/null
    ;;
opensuse*)
    zypper -nq install cargo gcc libgtk-3-0 libX11-6 libXtst6 libwayland-client0 \
        libxkbcommon0 ibus-gtk3 gtk3-immodule-xim dbus-1-daemon xorg-x11-server-Xvfb xvfb-run xauth xwininfo \
        xclip dejavu-fonts util-linux gawk sway labwc chromium at-spi2-core >/dev/null
    ;;
alpine)
    # Its Chromium does not start in a container, with or without NBoard.
    apk add -q cargo gcc musl-dev gtk+3.0 libx11 libxtst wayland-libs-client libxkbcommon \
        ibus-gtk3 dbus xvfb xvfb-run xauth xwininfo xclip font-dejavu coreutils tar curl sway labwc
    ;;
*)
    echo "Unknown distribution: $ID" >&2
    exit 1
    ;;
esac
# A container may not start programs with file capabilities. A copy has none.
for program in sway labwc niri; do
    file=$(command -v $program) || continue
    cp "$(readlink -f "$file")" /tmp/plain && mv /tmp/plain "$(readlink -f "$file")"
done
# This Rust comes with the notices of its library, which belong in a package.
[ "${1:-}" != package ] || rust=stable
# The checkout may belong to another user, and builds do not touch it.
work=$(mktemp -d)
tar -C /src --exclude=./target --exclude=./dist --exclude=./.git -cf - . | tar -C "$work" -xf -
id tester >/dev/null 2>&1 || useradd -m tester 2>/dev/null || adduser -D tester
chown -R tester "$work"
cat >"$work/.ci.sh" <<'RUN'
set -eu
cd "$(dirname "$0")"
if [ -n "$1" ]; then
    libc=gnu
    if [ -e "/lib/ld-musl-$(uname -m).so.1" ]; then
        libc=musl
        # A static program cannot load the libraries of the desktop.
        export RUSTFLAGS="-C target-feature=-crt-static"
    fi
    curl -fsSL "https://static.rust-lang.org/rustup/dist/$(uname -m)-unknown-linux-$libc/rustup-init" -o rustup-init
    chmod +x rustup-init
    ./rustup-init -qy --profile minimal --default-toolchain "$1"
    . "$HOME/.cargo/env"
fi
rustc --version
if [ "$2" = package ]; then
    cargo build --offline --locked --workspace --release
    cd target/release
    newest=$(objdump -T nboard nboard-qt nboard-xim nboard-wayland libnboard_gtk.so |
        sed -n 's/.*GLIBC_\([0-9.]*\).*/\1/p' | sort -t. -k1,1n -k2,2n | tail -n 1)
    cd ../..
    # install.sh offers the packages from this version on.
    case "$newest" in
    "" | 2.? | 2.[12]? | 2.3[0-4]) echo "Needs glibc ${newest:-none}" ;;
    *) echo "Needs glibc $newest, newer than 2.34" >&2 && exit 1 ;;
    esac
    cargo run --offline --locked --example package -- --native
    tar -tzf dist/nboard-*.tar.gz | grep -q RUST-LIBRARY-NOTICES || {
        echo "The notices of the Rust library are missing" >&2
        exit 1
    }
    exit 0
fi
cargo test --offline --locked --workspace
cargo build --offline --locked --workspace
suites=NBOARD_TEST_NOTHING=1
# The IBus client of Ubuntu 22.04 never reports the text of a field, so words
# are composed and the field looks different from what this test expects.
grep -q '"22.04"' /etc/os-release || suites="$suites NBOARD_TEST_PORTAL=1"
if command -v chromium >/dev/null; then
    suites="$suites NBOARD_TEST_CHROMIUM=1 NBOARD_TEST_SWAY=1"
else
    echo "== Sway without Chromium"
    if grep -q '"22.04"' /etc/os-release; then
        echo "== Sway with the direct GTK 3 module, including passwords"
        NBOARD_TEST_SWAY=1 NBOARD_TEST_SWAY_NO_BROWSER=1 NBOARD_TEST_SWAY_GTK_MODULE=1 cargo test --offline --locked --features gui-tests --test gui
        export NBOARD_TEST_MUTE_GTK=1
        echo "== Sway with the accessibility service, including passwords"
        NBOARD_TEST_SWAY=1 NBOARD_TEST_SWAY_NO_BROWSER=1 NBOARD_TEST_ATSPI=1 cargo test --offline --locked --features gui-tests --test gui
        echo "== Sway without the accessibility service, including passwords"
        NBOARD_TEST_SWAY=1 NBOARD_TEST_SWAY_NO_BROWSER=1 NBOARD_TEST_NO_ATSPI=1 cargo test --offline --locked --features gui-tests --test gui
        echo "== GTK before the keyboard and across a restart"
        NBOARD_TEST_EARLY_GTK=1 NBOARD_TEST_SWAY=1 NBOARD_TEST_SWAY_NO_BROWSER=1 NBOARD_TEST_NO_ATSPI=1 cargo test --offline --locked --features gui-tests --test gui
        echo "== GTK without a host module or accessibility"
        NBOARD_TEST_ISOLATED_GTK=1 NBOARD_TEST_SWAY=1 NBOARD_TEST_SWAY_NO_BROWSER=1 NBOARD_TEST_NO_ATSPI=1 cargo test --offline --locked --features gui-tests --test gui
    fi
    NBOARD_TEST_SWAY=1 NBOARD_TEST_SWAY_NO_BROWSER=1 cargo test --offline --locked --features gui-tests --test gui
fi
for only in $suites; do
    echo "== gui $only"
    env "$only" cargo test --offline --locked --features gui-tests --test gui
done
if command -v niri >/dev/null; then
    echo "== GTK and foot on niri"
    NBOARD_TEST_COMPOSITOR=niri NBOARD_TEST_SWAY=1 NBOARD_TEST_SWAY_NO_BROWSER=1 cargo test --offline --locked --features gui-tests --test gui
fi
if command -v firefox >/dev/null; then
    echo "== Firefox in Sway, including passwords"
    NBOARD_TEST_SWAY=1 NBOARD_TEST_SLOW_FIREFOX=1 cargo test --offline --locked --features gui-tests --test gui
fi
if command -v foot >/dev/null; then
    echo "== Sway stalls with GTK and foot"
    NBOARD_TEST_SWAY=1 NBOARD_TEST_SWAY_STALL=1 cargo test --offline --locked --features gui-tests --test gui
fi
if command -v chromium >/dev/null; then
    echo "== Sway with the Chromium started by NBoard"
    NBOARD_TEST_SWAY=1 NBOARD_TEST_SWAY_BROWSER=1 cargo test --offline --locked --features gui-tests --test gui
    echo "== The same without the accessibility service"
    NBOARD_TEST_SWAY=1 NBOARD_TEST_SWAY_BROWSER=1 NBOARD_TEST_NO_ATSPI=1 cargo test --offline --locked --features gui-tests --test gui
    echo "== Chromium startup and automatic focus change"
    NBOARD_TEST_CHROMIUM=1 NBOARD_TEST_STARTUP=1 cargo test --offline --locked --features gui-tests --test gui
fi
echo "== compositors"
cargo test --offline --locked --features gui-tests --test compositors
RUN
su tester -s /bin/sh -c "sh '$work/.ci.sh' '$rust' '${1:-}'"
if [ "${1:-}" = package ]; then
    cp "$work"/dist/nboard-*.tar.gz "$2/"
fi
echo "NBoard: $PRETTY_NAME passed"
