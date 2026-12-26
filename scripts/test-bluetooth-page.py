#!/usr/bin/python3
"""Paramètres › Bluetooth : sans adaptateur, la page le dit (#815)."""
import os
from pathlib import Path
import runpy
import sys
import tempfile

HERE = Path(__file__).resolve().parent
run = Path(tempfile.mkdtemp())
os.environ["WINLUX_RUN_DIR"] = str(run)
os.environ.setdefault("WINLUX_LANG", "fr")
if not os.environ.get("DISPLAY"):
    print("SKIP: test-bluetooth-page (pas d’affichage)")
    sys.exit(0)

import gi  # noqa: E402
gi.require_version("Gtk", "3.0")
from gi.repository import Gtk  # noqa: E402

pages = runpy.run_path(str(HERE / "winlux-settings-pages.py"), run_name="bluetooth_test")
failures = []


def check(condition, message):
    print(("OK    " if condition else "ÉCHEC ") + message)
    if not condition:
        failures.append(message)


class Page(Gtk.Window, pages["ExtraPages"]):
    def __init__(self):
        super().__init__()
        self.body = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        self.add(self.body)
        self.status = {"gamepads": "0", "cameras": "0", "microphone": "Aucun micro détecté", "input_devices": "6"}

    def execute(self, *args):
        pass


def texts(widget):
    out = []
    if isinstance(widget, Gtk.Label): out.append(widget.get_text())
    if isinstance(widget, Gtk.Container):
        for child in widget.get_children(): out += texts(child)
    return out


def shown(bluetooth):
    (run / "bluetooth.txt").write_text(bluetooth)
    page = Page()
    page.page_bluetooth()
    return texts(page.body)


none = shown("present=0\n")
check(any("aucun adaptateur Bluetooth" in t for t in none), f"sans adaptateur : dit pourquoi ({none})")
check("Appareils connectés à ce PC" in none, "sans adaptateur : les autres appareils restent listés")
present = shown("present=1\npowered=1\n")
check(not any("aucun adaptateur" in t for t in present), "avec adaptateur : pas de message d’absence")
check("Bluetooth" in present, "avec adaptateur : ligne Bluetooth et son interrupteur")
row = pages["_TR"]["Bluetooth n’est pas disponible sur ce PC : aucun adaptateur Bluetooth n’a été trouvé."]
check(len(row) == 3 and all(row), "message traduit en anglais, espagnol et allemand")
if failures:
    sys.exit(f"{len(failures)} échec(s)")
print("OK: page Bluetooth (avec et sans adaptateur)")
