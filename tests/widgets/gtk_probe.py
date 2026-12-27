import sys
import time
import unicodedata
import gi
from common import focus, send, check

gi.require_version("Gtk", "3.0")
gi.require_version("GdkX11", "3.0")
from gi.repository import Gtk, GdkX11, Pango


def spin(t=0.04):
    deadline = time.monotonic() + t
    while time.monotonic() < deadline:
        while Gtk.events_pending():
            Gtk.main_iteration_do(False)
        time.sleep(0.001)


def probe(name, initial, keys, expect, sel=None, caret=-1, hidden=False):
    win = Gtk.Window()
    entry = Gtk.Entry()
    win.add(entry)
    entry.set_visibility(not hidden)
    win.show_all()
    win.present()
    entry.grab_focus()
    spin()
    focus(win.get_window().get_xid())
    spin()
    entry.set_text(initial)
    entry.set_position(caret)
    if sel is not None:
        entry.select_region(*sel)
    spin()
    for k in keys:
        send(k)
    spin(0.35)
    if mode == "preedit" and name == "decoration":
        layout = entry.get_layout()
        check("GTK composing text", layout.get_text(), "tiếng")
        attrs = layout.get_attributes()
        if attrs is not None:
            it = attrs.get_iterator()
            while True:
                assert not it.get(Pango.AttrType.UNDERLINE)
                if not it.next():
                    break
        print("PASS GTK preedit has no underline")
        send(".")
        spin(0.15)
    check("GTK " + name, entry.get_text(), expect)
    win.destroy()
    spin(0.01)


mode = sys.argv[1]
macro = "BEGIN" + "x" * 592 + "END"
print("GTK", Gtk.get_major_version(), Gtk.get_minor_version(), Gtk.get_micro_version(), mode)
if mode == "telex":
    probe("typed", "", "tieengs vieetj", "tiếng việt")
    probe("address", "", "ddawng.nhaapj@vieetj.vn vans", "ddawng.nhaapj@vieetj.vn ván")
    probe("password", "", "tieengs vieetj", "tieengs vieetj", hidden=True)
    for form in ("NFC", "NFD"):
        for word, key, want in [
            ("dầu", "d", "đầu"), ("đây", "f", "đầy"), ("Việt", "z", "Viêt"),
            ("tôi", "s", "tối"), ("cà", "s", "cá"), ("bạn", "s", "bán")
        ]:
            left = "🙂 " + unicodedata.normalize(form, word)
            probe(form + " " + word + "+" + key, left + " kia", key,
                  "🙂 " + want + " kia", caret=len(left))
    probe("w_in_empty", "", "wngs", "ứng")
    probe("w_replace", "cũ", "wngs", "ứng", sel=(0, -1))
    probe("selection", "mua dầu ăn", "ddaauf", "mua đầu ăn", sel=(4, 7))
    probe("after_word", "mua dầu ăn", "ds", "mua đấu ăn", caret=7)
    probe("middle_ok", "đây", "f", "đầy", caret=2)
    probe("ti|ếng + f", "tiếng", "f", "tiềng", caret=2)
    probe("ho|àn + s", "hoàn", "s", "hoán", caret=2)
    probe("đư|ờng + s", "đường", "s", "đướng", caret=2)
    probe("macro_direct", "", "abc .", macro + " .")
elif mode == "vni":
    probe("digits", "", "tieng61 viet65", "tiếng việt")
    probe("keypad", "", [0xff7f, *"tieng", 0xffb6, 0xffb1, " ", *"viet", 0xffb6, 0xffb5], "tiếng việt")
    probe("keypad_number", "", [0xffb2, 0xffb0, 0xffb2, 0xffb6], "2026")
elif mode == "preedit":
    probe("decoration", "", "tieengs", "tiếng.")
    probe("preedit_short", "", "tieengs .", "tiếng .")
    probe("preedit_512", "", "b"*512 + ".", "b"*512 + ".")
    probe("preedit_513", "", "b"*513 + ".", "b"*513 + ".")
    probe("preedit_macro", "", "abc .", macro + " .")
