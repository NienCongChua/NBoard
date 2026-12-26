#!/bin/bash
# Usage: bash run.sh /path/to/unpacked/nboard
set -euo pipefail
bin=$(realpath "${1:?Hãy chỉ đường dẫn tới chương trình nboard nằm trong gói đầy đủ}")
test -x "$bin"
cd "$(dirname "$0")"
python=${NBOARD_TEST_PYTHON:-/usr/bin/python3}
export PYTHONDONTWRITEBYTECODE=1 NBOARD_WIDGET_TEST=1
for program in xvfb-run dbus-run-session xauth "$python"; do
    command -v "$program" >/dev/null || { echo "Thiếu $program" >&2; exit 2; }
done
root=$(mktemp -d)
trap 'rm -rf -- "$root"' EXIT
export HOME=$root XDG_CONFIG_HOME=$root/.config XDG_DATA_HOME=$root/.local/share
export XDG_CACHE_HOME=$root/.cache XDG_STATE_HOME=$root/.local/state XDG_RUNTIME_DIR=$root/run
mkdir -m700 "$XDG_RUNTIME_DIR"
export XDG_DATA_DIRS=/usr/local/share:/usr/share
unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET GTK_IM_MODULE GTK_IM_MODULE_FILE DBUS_SESSION_BUS_ADDRESS XAUTHORITY NBOARD_SESSION NBOARD_PREEDIT NBOARD_XIM_FD IBUS_ADDRESS IBUS_ADDRESS_FILE
unset PYTHONOPTIMIZE PYTHONPATH
export GDK_BACKEND=x11 QT_QPA_PLATFORM=xcb GSETTINGS_BACKEND=memory XDG_SESSION_TYPE=x11 NO_AT_BRIDGE=1
"$bin" install >/dev/null
nb=$root/.local/bin/nboard
# No changes to login settings. Each GUI test gets an isolated display and bus.
run() {
    local mode=$1; shift
    xvfb-run -a dbus-run-session -- "$nb" "$mode" "$python" "$@"
}
"$nb" set method telex
"$nb" macro add abc "$("$python" -c "print('BEGIN'+'x'*592+'END')")"
run run gtk_probe.py telex
"$nb" set method vni
run run gtk_probe.py vni
"$nb" set method telex
export NBOARD_PREEDIT=1
run run gtk_probe.py preedit
unset NBOARD_PREEDIT
"$nb" set rescue on
run qt qt_probe.py on
"$nb" set rescue off
run qt qt_probe.py off
(
  umask 022
  cd "$XDG_CONFIG_HOME/nboard"
  chmod 600 config macros
  stat -c 'before %a %n' config macros
  "$nb" set method simple
  "$nb" macro add xyz 'thử'
  for name in config macros; do
    test "$(stat -c %a "$name")" = 600
    echo "PASS $name retains mode 0600"
  done
)
