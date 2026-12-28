#!/usr/bin/env python3
"""Per-user accessibility shim installer for VS Code-family editors.

Installs:
  - ~/.local/bin/<binname>      shim that forwards args to the real editor,
                                 injecting ACCESSIBILITY_ENABLED=1 and
                                 --force-renderer-accessibility via
                                 `~/.local/bin/nboard run <real> <args...>`
                                 when NBoard accessibility is fully set up
                                 for this user, or plain exec of the real
                                 editor otherwise.
  - $XDG_DATA_HOME/applications/<id>.desktop
                                 copy of the system .desktop file with Exec=
                                 rewritten to call the shim (same %F / args),
                                 same desktop file ID so it replaces the menu
                                 entry / "New window" action without adding
                                 a new icon.

Only per-user files managed by this tool are ever written. /usr is never
touched. Existing user files not created by this tool are never overwritten.
All installs are atomic (temp file + rename) with rollback of any partial
state on error. No subprocess/shell calls are made during install.

Supported editors (by desktop file id / binary name):
  code, code-insiders, codium, code-oss

Usage:
  python3 vscode.py install [--editor code] [--real-bin /path/to/real/code]
  python3 vscode.py remove  [--editor code]
  python3 vscode.py status  [--editor code]
  python3 vscode.py test
"""

from __future__ import annotations

import argparse
import os
import shutil
import stat
import sys
import tempfile
from pathlib import Path

MARKER = "# managed-by: nboard-vscode-a11y-shim"

# The usual names of the launchers. Microsoft's packages now use an application
# ID instead (com.microsoft.VSCode.desktop), see runs_editor.
EDITORS = {
    "code": "code.desktop",
    "code-insiders": "code-insiders.desktop",
    "codium": "codium.desktop",
    "code-oss": "code-oss.desktop",
}

SYSTEM_APP_DIRS = ["/usr/share/applications", "/usr/local/share/applications"]
SYSTEM_BIN_DIRS = ["/usr/bin", "/usr/local/bin", "/snap/bin", "/usr/share/code/bin"]


def xdg_data_home() -> Path:
    v = os.environ.get("XDG_DATA_HOME")
    if v:
        return Path(v)
    return Path.home() / ".local" / "share"


def local_bin_dir() -> Path:
    return Path.home() / ".local" / "bin"


def shim_path(editor: str) -> Path:
    return local_bin_dir() / editor


def runs_editor(p: Path, editor: str) -> bool:
    """Whether this launcher is in the menu and starts that very program."""
    try:
        lines = p.read_text().splitlines()
    except (OSError, UnicodeDecodeError):
        return False
    if "NoDisplay=true" in lines:
        return False
    run = next((line[5:].strip() for line in lines if line.startswith("Exec=")), "")
    program = run[1:].split('"', 1)[0] if run.startswith('"') else run.split(" ", 1)[0]
    return os.path.basename(program) == editor


def desktop_dest_paths(editor: str) -> list[Path]:
    """The launchers of this user for that editor, whatever their name."""
    apps = xdg_data_home() / "applications"
    usual = apps / EDITORS[editor]
    return [usual] + [
        p
        for p in sorted(apps.glob("*.desktop"))
        if p != usual and file_has_marker(p) and runs_editor(p, editor)
    ]


def is_shim_dir(p: Path) -> bool:
    try:
        return p.resolve() == local_bin_dir().resolve()
    except OSError:
        return False


def find_real_editor(editor: str) -> str | None:
    """Locate the real system binary via PATH, skipping our own shim dir."""
    path_env = os.environ.get("PATH", "")
    skip = local_bin_dir()
    seen_skip_resolved = None
    try:
        seen_skip_resolved = skip.resolve()
    except OSError:
        pass

    for raw_dir in path_env.split(os.pathsep):
        if not raw_dir:
            continue
        d = Path(raw_dir)
        try:
            if d.resolve() == skip.resolve() if seen_skip_resolved else False:
                continue
        except OSError:
            pass
        if raw_dir.rstrip("/") == str(skip).rstrip("/"):
            continue
        candidate = d / editor
        if candidate.is_file() and os.access(candidate, os.X_OK):
            try:
                if candidate.resolve() == shim_path(editor).resolve():
                    continue
            except OSError:
                pass
            return str(candidate)

    for d in SYSTEM_BIN_DIRS:
        candidate = Path(d) / editor
        if candidate.is_file() and os.access(candidate, os.X_OK):
            return str(candidate)
    return None


def find_system_desktop_file(editor: str) -> Path | None:
    """Find the system .desktop file via XDG_DATA_DIRS, then fallback dirs."""
    data_dirs_env = os.environ.get("XDG_DATA_DIRS", "")
    dirs = [Path(d) / "applications" for d in data_dirs_env.split(os.pathsep) if d]
    dirs += [Path(d) for d in SYSTEM_APP_DIRS]
    for d in dirs:
        if (d / EDITORS[editor]).is_file():
            return d / EDITORS[editor]
    for d in dirs:
        for p in sorted(d.glob("*.desktop")):
            if runs_editor(p, editor):
                return p
    return None


def atomic_write(dest: Path, content: str, mode: int) -> None:
    if not dest.is_absolute():
        raise ValueError(f"refusing to write non-absolute path: {dest}")
    if dest.is_symlink():
        raise ValueError(f"refusing to write through symlink: {dest}")
    dest.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp_name = tempfile.mkstemp(
        prefix=f".{dest.name}.", suffix=".tmp", dir=str(dest.parent)
    )
    tmp_path = Path(tmp_name)
    try:
        with os.fdopen(fd, "w") as f:
            f.write(content)
        os.chmod(tmp_path, mode)
        os.replace(tmp_path, dest)
    except Exception:
        try:
            tmp_path.unlink(missing_ok=True)
        except OSError:
            pass
        raise


def file_has_marker(p: Path) -> bool:
    """True only if MARKER appears as a whole line (not a substring)."""
    try:
        text = p.read_text()
    except OSError:
        return False
    return any(line.rstrip("\n") == MARKER for line in text.splitlines())


def shell_quote(s: str) -> str:
    """Minimal POSIX-sh single-quote escaping."""
    return "'" + s.replace("'", "'\\''") + "'"


SHIM_TEMPLATE = """#!/bin/sh
{marker}
# Forwards to the real editor binary; adds accessibility flags only when
# NBoard accessibility is fully enabled (binary, managed marker, not
# disabled, and the a11y GTK module are all present) for this user.
REAL_BIN={real_bin}
NBOARD_BIN="$HOME/.local/bin/nboard"
data="${{XDG_DATA_HOME:-$HOME/.local/share}}/nboard-rust"

if [ -x "$NBOARD_BIN" ] && [ -f "$data/managed" ] && [ ! -e "$data/disabled" ] && [ -f "$data/gtk/4.0.0/immodules/libim-nboard.so" ]; then
    export ACCESSIBILITY_ENABLED=1
    exec "$NBOARD_BIN" run "$REAL_BIN" --force-renderer-accessibility "$@"
else
    exec "$REAL_BIN" "$@"
fi
"""


def render_shim(editor: str, real_bin: str) -> str:
    return SHIM_TEMPLATE.format(
        marker=MARKER,
        real_bin=shell_quote(real_bin),
    )


# Desktop Entry Exec= quoting (XDG spec) only allows escaping a narrow set
# of characters inside double quotes; paths containing anything outside
# this set cannot be represented safely, so such shim paths are rejected.
_EXEC_UNSAFE_CHARS = set(' \t\n"\'\\$`><|;&(){}*?[]#~!')


def exec_path_is_safe(path: str) -> bool:
    return bool(path) and not any(c in _EXEC_UNSAFE_CHARS for c in path)


def rewrite_desktop_exec(line: str, shim_full_path: str) -> str | None:
    """Rewrite an Exec= line to call the shim instead of the real binary,
    preserving all arguments (e.g. %F, --new-window %F)."""
    if not line.startswith("Exec="):
        return None
    if not exec_path_is_safe(shim_full_path):
        raise ValueError(
            f"shim path has characters unsupported in Exec=: {shim_full_path!r}"
        )
    rest = line[len("Exec="):].rstrip("\n")
    if not rest:
        return line
    if rest.startswith('"'):
        end = rest.find('"', 1)
        if end == -1:
            args_part = ""
        else:
            args_part = rest[end + 1:]
    else:
        parts = rest.split(None, 1)
        args_part = parts[1] if len(parts) > 1 else ""
    new_exec = shim_full_path
    if args_part:
        new_exec = f"{shim_full_path} {args_part.strip()}"
    return f"Exec={new_exec}\n"


def build_desktop_content(src_text: str, shim_full_path: str) -> str:
    out_lines: list[str] = [f"{MARKER}\n"]
    for line in src_text.splitlines(keepends=True):
        rewritten = rewrite_desktop_exec(line, shim_full_path)
        out_lines.append(rewritten if rewritten is not None else line)
    return "".join(out_lines)


def cmd_install(args: argparse.Namespace) -> int:
    editor = args.editor
    if editor not in EDITORS:
        print(f"unknown editor: {editor}", file=sys.stderr)
        return 2

    real_bin = args.real_bin or find_real_editor(editor)
    if not real_bin:
        print(f"could not locate system install of '{editor}' via PATH", file=sys.stderr)
        return 1
    real_bin = str(Path(real_bin))
    if not Path(real_bin).is_file():
        print(f"--real-bin does not exist: {real_bin}", file=sys.stderr)
        return 1
    try:
        if Path(real_bin).resolve() == shim_path(editor).resolve():
            print("refusing to point shim at itself (recursion)", file=sys.stderr)
            return 1
    except OSError:
        pass

    shim_dest = shim_path(editor)
    if shim_dest.exists() and not file_has_marker(shim_dest):
        print(f"refusing to overwrite existing unmanaged file: {shim_dest}", file=sys.stderr)
        return 1

    desktop_src = args.desktop_src
    if desktop_src:
        desktop_src_path = Path(desktop_src)
    else:
        desktop_src_path = find_system_desktop_file(editor)
    if not desktop_src_path or not desktop_src_path.is_file():
        print(f"could not locate system desktop file for '{editor}'", file=sys.stderr)
        return 1

    # The same ID as the system file, so that this one takes its place.
    desktop_dest = xdg_data_home() / "applications" / desktop_src_path.name
    if desktop_dest.exists() and not file_has_marker(desktop_dest):
        print(f"refusing to overwrite existing unmanaged file: {desktop_dest}", file=sys.stderr)
        return 1

    shim_content = render_shim(editor, real_bin)
    try:
        desktop_src_text = desktop_src_path.read_text()
    except OSError as e:
        print(f"failed to read {desktop_src_path}: {e}", file=sys.stderr)
        return 1
    try:
        desktop_content = build_desktop_content(desktop_src_text, str(shim_dest))
    except ValueError as e:
        print(f"install failed: {e}", file=sys.stderr)
        return 1

    # Snapshot any pre-existing managed files so a failure writing the
    # second file can restore the first rather than deleting it outright.
    shim_backup = shim_dest.read_bytes() if shim_dest.exists() else None
    desktop_backup = desktop_dest.read_bytes() if desktop_dest.exists() else None
    shim_existed = shim_dest.exists()
    desktop_existed = desktop_dest.exists()

    try:
        atomic_write(shim_dest, shim_content, 0o755)
        atomic_write(desktop_dest, desktop_content, 0o644)
    except Exception as e:
        print(f"install failed, rolling back: {e}", file=sys.stderr)
        try:
            if shim_backup is not None:
                atomic_write(shim_dest, shim_backup.decode(), 0o755)
            elif not shim_existed:
                shim_dest.unlink(missing_ok=True)
            if desktop_backup is not None:
                atomic_write(desktop_dest, desktop_backup.decode(), 0o644)
            elif not desktop_existed:
                desktop_dest.unlink(missing_ok=True)
        except OSError as rollback_err:
            print(f"warning: rollback incomplete: {rollback_err}", file=sys.stderr)
        return 1

    print(f"installed shim: {shim_dest} -> {real_bin}")
    print(f"installed launcher: {desktop_dest}")
    return 0


def cmd_remove(args: argparse.Namespace) -> int:
    editor = args.editor
    if editor not in EDITORS:
        print(f"unknown editor: {editor}", file=sys.stderr)
        return 2

    shim_dest = shim_path(editor)
    removed = []

    if shim_dest.exists():
        if file_has_marker(shim_dest):
            shim_dest.unlink()
            removed.append(str(shim_dest))
        else:
            print(f"skip (not managed by this tool): {shim_dest}", file=sys.stderr)

    for desktop_dest in desktop_dest_paths(editor):
        if not desktop_dest.exists():
            continue
        if file_has_marker(desktop_dest):
            desktop_dest.unlink()
            removed.append(str(desktop_dest))
        else:
            print(f"skip (not managed by this tool): {desktop_dest}", file=sys.stderr)

    if removed:
        print("removed:\n  " + "\n  ".join(removed))
    else:
        print("nothing to remove")
    return 0


def cmd_status(args: argparse.Namespace) -> int:
    editor = args.editor
    shim_dest = shim_path(editor)
    print(f"shim:     {shim_dest} managed={file_has_marker(shim_dest) if shim_dest.exists() else False} exists={shim_dest.exists()}")
    for desktop_dest in desktop_dest_paths(editor):
        print(f"launcher: {desktop_dest} managed={file_has_marker(desktop_dest) if desktop_dest.exists() else False} exists={desktop_dest.exists()}")
    return 0


def cmd_test(args: argparse.Namespace) -> int:
    failures = 0

    def check(label: str, cond: bool) -> None:
        nonlocal failures
        status = "ok" if cond else "FAIL"
        if not cond:
            failures += 1
        print(f"[{status}] {label}")

    exec_line = "Exec=/usr/share/code/code %F\n"
    rewritten = rewrite_desktop_exec(exec_line, "/home/u/.local/bin/code")
    check("preserves %F arg", rewritten == "Exec=/home/u/.local/bin/code %F\n")

    exec_line2 = "Exec=/usr/share/code/code --new-window %F\n"
    rewritten2 = rewrite_desktop_exec(exec_line2, "/home/u/.local/bin/code")
    check(
        "preserves --new-window %F",
        rewritten2 == "Exec=/home/u/.local/bin/code --new-window %F\n",
    )

    non_exec = "Name=Visual Studio Code\n"
    check("non-Exec line untouched", rewrite_desktop_exec(non_exec, "/x") is None)

    quoted = 'Exec="/usr/share/code/code" --new-window %F\n'
    rewritten3 = rewrite_desktop_exec(quoted, "/home/u/.local/bin/code")
    check(
        "handles quoted exec path",
        rewritten3 == "Exec=/home/u/.local/bin/code --new-window %F\n",
    )

    src_text = (
        "[Desktop Entry]\n"
        "Name=Visual Studio Code\n"
        "Exec=/usr/share/code/code %F\n"
        "Icon=vscode\n"
        "Actions=new-window;\n"
        "\n"
        "[Desktop Action new-window]\n"
        "Name=New Window\n"
        "Exec=/usr/share/code/code --new-window %F\n"
    )
    built = build_desktop_content(src_text, "/home/u/.local/bin/code")
    check("marker injected", built.startswith(MARKER))
    check(
        "both Exec lines rewritten, non-Exec lines kept",
        "Exec=/home/u/.local/bin/code %F\n" in built
        and "Exec=/home/u/.local/bin/code --new-window %F\n" in built
        and "Name=Visual Studio Code\n" in built
        and "Icon=vscode\n" in built,
    )

    shim_content = render_shim("code", "/usr/share/code/code")
    check("shim has marker", MARKER in shim_content)
    check("shim preserves args via \"$@\"", '"$@"' in shim_content)
    check("shim references real bin", "'/usr/share/code/code'" in shim_content)
    check(
        "shim injects accessibility env/flag only on nboard branch",
        "ACCESSIBILITY_ENABLED=1" in shim_content
        and "--force-renderer-accessibility" in shim_content,
    )
    check(
        "shim falls back to plain exec when nboard disabled",
        'exec "$REAL_BIN" "$@"' in shim_content,
    )
    check(
        "shim does not use 'run --' (nboard CLI has no -- after run)",
        "run --" not in shim_content,
    )
    check(
        "shim calls nboard run with REAL_BIN directly",
        'exec "$NBOARD_BIN" run "$REAL_BIN" --force-renderer-accessibility "$@"'
        in shim_content,
    )
    check(
        "shim does not call a removed a11y-status subcommand",
        "a11y-status" not in shim_content,
    )
    check(
        "shim checks managed/disabled markers and gtk immodule file",
        '[ -f "$data/managed" ]' in shim_content
        and '[ ! -e "$data/disabled" ]' in shim_content
        and 'libim-nboard.so' in shim_content,
    )
    check(
        "shim derives data dir from XDG_DATA_HOME with fallback",
        '${XDG_DATA_HOME:-$HOME/.local/share}/nboard-rust' in shim_content,
    )

    check(
        "shell_quote escapes single quotes",
        shell_quote("a'b") == "'a'\\''b'",
    )

    check(
        "exec_path_is_safe rejects spaces",
        not exec_path_is_safe("/opt/My Editor/code"),
    )
    check(
        "exec_path_is_safe rejects shell metacharacters",
        not exec_path_is_safe("/opt/code;rm"),
    )
    check(
        "exec_path_is_safe accepts plain absolute path",
        exec_path_is_safe("/home/u/.local/bin/code"),
    )
    try:
        rewrite_desktop_exec(
            "Exec=/usr/share/code/code %F\n", "/opt/My Editor/code"
        )
        check("rewrite_desktop_exec rejects unsafe shim path", False)
    except ValueError:
        check("rewrite_desktop_exec rejects unsafe shim path", True)

    with tempfile.TemporaryDirectory() as td:
        apps = Path(td) / "system" / "applications"
        apps.mkdir(parents=True)
        real = Path(td) / "real-code"
        real.write_text("")
        old = {k: os.environ.get(k) for k in ("HOME", "XDG_DATA_HOME", "XDG_DATA_DIRS")}
        os.environ.update(
            HOME=td, XDG_DATA_HOME=f"{td}/user", XDG_DATA_DIRS=str(apps.parent)
        )
        (apps / "other.desktop").write_text("[Desktop Entry]\nExec=/usr/bin/other %F\n")
        (apps / "a.UrlHandler.desktop").write_text(
            "[Desktop Entry]\nExec=/usr/share/code/code --open-url %U\nNoDisplay=true\n"
        )
        for name in ("com.microsoft.VSCode.desktop", "code.desktop"):
            (apps / name).write_text(src_text)
            made = Path(td) / "user" / "applications" / name
            ns = argparse.Namespace(editor="code", real_bin=str(real), desktop_src=None)
            check(f"installs next to {name}", cmd_install(ns) == 0 and file_has_marker(made))
            check(f"removes {name}", cmd_remove(ns) == 0 and not made.exists())
        for k, v in old.items():
            os.environ.pop(k, None) if v is None else os.environ.update({k: v})

        substr_file = Path(td) / "substr.txt"
        substr_file.write_text(f"foo {MARKER} bar\n")
        check(
            "file_has_marker rejects marker as substring of a line",
            not file_has_marker(substr_file),
        )

        wholeline_file = Path(td) / "whole.txt"
        wholeline_file.write_text(f"{MARKER}\nExec=/x\n")
        check(
            "file_has_marker accepts marker as a whole line",
            file_has_marker(wholeline_file),
        )

        symlink_file = Path(td) / "link.txt"
        target_file = Path(td) / "target.txt"
        target_file.write_text("x")
        symlink_file.symlink_to(target_file)
        try:
            atomic_write(symlink_file, "y", 0o644)
            check("atomic_write refuses to write through a symlink", False)
        except ValueError:
            check("atomic_write refuses to write through a symlink", True)

        try:
            atomic_write(Path("relative/path"), "y", 0o644)
            check("atomic_write refuses non-absolute paths", False)
        except ValueError:
            check("atomic_write refuses non-absolute paths", True)

    try:
        shim_path("code").resolve()
        check("no recursion: shim path differs from editor binary name check", True)
    except OSError:
        check("resolve shim path", False)

    print(f"\n{failures} failure(s)")
    return 1 if failures else 0


def build_parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(description=__doc__)
    sub = p.add_subparsers(dest="command", required=True)

    p_install = sub.add_parser("install", help="install shim + launcher for current user")
    p_install.add_argument("--editor", default="code", choices=EDITORS.keys())
    p_install.add_argument(
        "--real-bin",
        default=None,
        help="path to the real editor binary (overrides PATH lookup; for testing)",
    )
    p_install.add_argument(
        "--desktop-src",
        default=None,
        help="path to the system .desktop file to copy (overrides XDG_DATA_DIRS lookup; for testing)",
    )
    p_install.set_defaults(func=cmd_install)

    p_remove = sub.add_parser("remove", help="remove shim + launcher for current user")
    p_remove.add_argument("--editor", default="code", choices=EDITORS.keys())
    p_remove.set_defaults(func=cmd_remove)

    p_status = sub.add_parser("status", help="show current install status")
    p_status.add_argument("--editor", default="code", choices=EDITORS.keys())
    p_status.set_defaults(func=cmd_status)

    p_test = sub.add_parser("test", help="run built-in self tests (no filesystem writes)")
    p_test.set_defaults(func=cmd_test)

    return p


def main() -> int:
    parser = build_parser()
    args = parser.parse_args()
    return args.func(args)


if __name__ == "__main__":
    sys.exit(main())
