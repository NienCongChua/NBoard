"""Send synthetic events to the dedicated Xvfb instance created by run.sh."""
import ctypes as C
import os
import unicodedata

assert os.getenv("XAUTHORITY") and os.getenv("DISPLAY", "").startswith(":")
assert os.getenv("NBOARD_WIDGET_TEST") == "1", "Run with make widgets on a private Xvfb"
X = C.CDLL("libX11.so.6")
T = C.CDLL("libXtst.so.6")
X.XOpenDisplay.restype = C.c_void_p
d = C.c_void_p(X.XOpenDisplay(None))
assert d.value
T.XTestFakeKeyEvent.argtypes = [C.c_void_p, C.c_uint, C.c_int, C.c_ulong]
T.XTestFakeButtonEvent.argtypes = [C.c_void_p, C.c_uint, C.c_int, C.c_ulong]
T.XTestFakeMotionEvent.argtypes = [C.c_void_p, C.c_int, C.c_int, C.c_int, C.c_ulong]


def focus(window):
    X.XSetInputFocus(d, C.c_ulong(window), 2, 0)
    X.XSync(d, 0)


def send(k):
    if k == "toggle":
        mod = X.XKeysymToKeycode(d, 0xffe3)
        assert T.XTestFakeKeyEvent(d, mod, 1, 0)
        k = 32
    else:
        # A second letter on its key.
        mod = X.XKeysymToKeycode(d, 0xffe1) if k == "@" else None
        if mod:
            assert T.XTestFakeKeyEvent(d, mod, 1, 0)
    code = X.XKeysymToKeycode(d, ord(k) if isinstance(k, str) else k)
    assert code, k
    for v in (1, 0):
        assert T.XTestFakeKeyEvent(d, code, v, 0)
    if mod:
        assert T.XTestFakeKeyEvent(d, mod, 0, 0)
    X.XSync(d, 0)


def click(x, y):
    assert T.XTestFakeMotionEvent(d, -1, x, y, 0)
    for v in (1, 0):
        assert T.XTestFakeButtonEvent(d, 1, v, 0)
    X.XSync(d, 0)


def check(name, result, expect):
    def show(s):
        if len(s) > 70:
            return f"{s[:8]!r}…{s[-6:]!r} ({len(s)} chars, {len(s.encode())} bytes)"
        return repr(s)
    ok = unicodedata.normalize("NFC", result) == expect
    print("PASS" if ok else "DIFF", name, show(result), "expected", show(expect), flush=True)
    assert ok, name
