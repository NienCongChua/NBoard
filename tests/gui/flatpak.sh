# Launched only by the private Xvfb + D-Bus integration runner.
set -eu
test -f "$HOME/private-test"
test -n "$XAUTHORITY"
dir="$HOME/flatpak-test"
mkdir -p "$dir/files/bin" "$dir/var"
# Use the host SDK so the probe has the same GTK ABI as the test runner.
ln -s /usr "$dir/usr"
cp "$1" "$dir/files/bin/probe"
printf '[Application]\nname=org.nboard.Probe\nruntime=org.nboard.Platform/%s/1\nsdk=org.nboard.Sdk/%s/1\n' "$(uname -m)" "$(uname -m)" > "$dir/metadata"
# A minimal host can supply its GTK IBus module separately.
if [ -n "${NBOARD_TEST_IBUS_LIBS:-}" ]; then
    mkdir "$dir/files/lib"
    cp "$NBOARD_TEST_IBUS_LIBS/im-ibus.so" "$NBOARD_TEST_IBUS_LIBS/libibus-1.0.so.5" "$dir/files/lib/"
    printf '"/app/lib/im-ibus.so"\n"ibus" "IBus" "ibus" "" "*"\n' > "$dir/files/im.cache"
fi
dbus-send --session --print-reply --dest=org.freedesktop.DBus / \
    org.freedesktop.DBus.StartServiceByName string:org.freedesktop.portal.IBus uint32:0
sleep 0.5
exec flatpak build --nofilesystem=host --socket=x11 --talk-name=org.freedesktop.portal.IBus \
    --env=GDK_BACKEND=x11 --env=GTK_IM_MODULE=ibus --env=IBUS_USE_PORTAL=1 \
    --env=NO_AT_BRIDGE=1 --env=LANG=C.UTF-8 "$dir" /bin/sh -ec '
        test -f /.flatpak-info
        export HOME=/tmp
        touch "$HOME/private-test"
        if test -f /app/im.cache; then export GTK_IM_MODULE_FILE=/app/im.cache; fi
        exec /app/bin/probe --child'
