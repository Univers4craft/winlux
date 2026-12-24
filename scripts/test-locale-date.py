#!/usr/bin/python3
"""Paramètres › Heure et langue : la date du système une seule fois (#817)."""
import os
from pathlib import Path
import runpy
import sys

HERE = Path(__file__).resolve().parent
os.environ.setdefault("WINLUX_LANG", "fr")
if not os.environ.get("DISPLAY"):
    print("SKIP: test-locale-date (pas d’affichage)")
    sys.exit(0)

import gi  # noqa: E402
gi.require_version("Gtk", "3.0")
from gi.repository import Gtk  # noqa: E402

pages = runpy.run_path(str(HERE / "winlux-settings-pages.py"), run_name="locale_date_test")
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
        self.status = {}

    def execute(self, *args):
        pass


class Certificates:
    """Section « Date et heure » de winlux-certificates, réduite à sa date."""
    @staticmethod
    def time_section(host):
        host.section("Date et heure")
        box = host.card()
        host.hint("Date du système : 20/12/2026 23:23", box)
        return Gtk.Switch()


def texts(widget):
    out = []
    if isinstance(widget, Gtk.Label): out.append(widget.get_text())
    if isinstance(widget, Gtk.Container):
        for child in widget.get_children(): out += texts(child)
    return out


def shown(module):
    page_globals = pages["ExtraPages"].page_locale.__globals__
    saved = page_globals["certificates_page"]
    page_globals["certificates_page"] = lambda: module
    try:
        page = Page()
        page.page_locale()
        return texts(page.body)
    finally:
        page_globals["certificates_page"] = saved


both = shown(Certificates)
dates = [t for t in both if t.startswith(("Date et heure actuelles", "Date du système"))]
check(len(dates) == 1 and dates[0].startswith("Date du système"), f"une seule date avec la section Date et heure : {dates}")
alone = shown(None)
check(any(t.startswith("Date et heure actuelles") for t in alone), "sans winlux-certificates : la date reste affichée")
if failures:
    sys.exit(f"{len(failures)} échec(s)")
print("OK: Heure et langue, date affichée une fois")
