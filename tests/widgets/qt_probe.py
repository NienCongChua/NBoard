import os
import sys
import time
if os.getenv("NBOARD_TEST_QT") == "6":
    from PyQt6.QtWidgets import QApplication, QLineEdit, QVBoxLayout, QWidget
    from PyQt6.QtCore import qVersion, QPoint
else:
    from PyQt5.QtWidgets import QApplication, QLineEdit, QVBoxLayout, QWidget
    from PyQt5.QtCore import qVersion, QPoint
from common import send, check, focus, click

app = QApplication([])
rescue = sys.argv[1]
print("Qt", qVersion(), "rescue", rescue, flush=True)


def spin(t=0.08):
    deadline = time.monotonic() + t
    while time.monotonic() < deadline:
        app.processEvents()
        time.sleep(0.001)


def run(keys, pace=0.045):
    for k in keys:
        send(k)
        spin(pace)
    spin(0.18)


def setup(initial, caret=-1):
    box.setText(initial)
    box.setCursorPosition(caret if caret >= 0 else len(initial.encode("utf-16-le"))//2)
    box.deselect()
    spin()


win = QWidget()
layout = QVBoxLayout(win)
box = QLineEdit()
box.setMinimumWidth(320)
layout.addWidget(box)
win.show()
win.activateWindow()
box.setFocus()
spin()
focus(int(win.winId()))
spin()
if rescue == "on":
    setup("")
    run("tieengs vieetj")
    check("Qt baseline", box.text(), "tiếng việt")
    setup("")
    run("ddawng.nhaapj@vieetj.vn vans", 0)
    check("Qt address", box.text(), "ddawng.nhaapj@vieetj.vn ván")
    # One burst, including a focus change to a password field. The first
    # field needs a final correction and the second must get literal keys.
    secret = QLineEdit()
    secret.setEchoMode(QLineEdit.EchoMode.Password)
    layout.addWidget(secret)
    setup("")
    run([*"vieet", 0xff09, *"ddaauf"], 0)
    check("Qt before Tab", box.text(), "vieet")
    check("Qt after Tab", secret.text(), "ddaauf")
    box.setFocus()
    secret.hide()
    spin()
    setup("🙂 mua dầu ăn", 10)
    run("ds")
    check("Qt emoji", box.text(), "🙂 mua đấu ăn")
    setup("tiếng", 2)
    run("f")
    check("Qt ti|ếng + f", box.text(), "tiềng")
    setup("🙂 tie\u0302\u0301ng kia", 5)
    run("f")
    check("Qt NFD after emoji", box.text(), "🙂 tiềng kia")
    setup("tieengs ")
    run(["toggle"])
    run("tieengs")
    box.setCursorPosition(7)
    spin()
    run(["toggle"])
    check("Qt duplicate word at another caret", box.text(), "tieengs tieengs")
    setup("cũ")
    box.selectAll()
    spin()
    run("wngs")
    check("Qt selection", box.text(), "ứng")
    setup("")
    run("tieengs vieetj", 0)
    check("Qt burst", box.text(), "tiếng việt")
    setup("")
    box.setEchoMode(QLineEdit.EchoMode.Password)
    spin()
    run("ddaauf")
    check("Qt password", box.text(), "ddaauf")
    box.setEchoMode(QLineEdit.EchoMode.Normal)
    spin()

for how in ("in_place", "click1", "click2", "click3", "select", "replace"):
    setup("1234567 ")
    run(["toggle"])
    run("tieengs")
    assert box.text() == "1234567 tieengs", box.text()
    if how.startswith("click"):
        # Find a real X11 pointer position immediately following the 7.
        y = box.height() // 2
        xs = [x for x in range(box.width()) if box.cursorPositionAt(QPoint(x, y)) == 7]
        pt = box.mapToGlobal(QPoint(xs[len(xs)//2], y))
        click(pt.x(), pt.y())
        spin(0.3)
        assert box.cursorPosition() == 7, box.cursorPosition()
    elif how == "select":
        box.setSelection(1, 4)
        spin()
    elif how == "replace":
        box.setText("1234567")
        spin()
    want = "1234567 tiếng" if how == "in_place" and rescue == "on" else box.text()
    run(["toggle"])
    check("Qt rescue=" + rescue + " " + how, box.text(), want)
