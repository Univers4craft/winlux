#!/usr/bin/python3
"""Paramètres › Comptes : « Session ouverte » et « Supprimer » suivent les
ouvertures et fermetures de session des autres comptes sans quitter la page
(#874)."""
import os
from pathlib import Path
import runpy
import sys
import tempfile

HERE = Path(__file__).resolve().parent
run = Path(tempfile.mkdtemp())
os.environ["WINLUX_RUN_DIR"] = str(run)
os.environ["WINLUX_LANG"] = "fr"
if not os.environ.get("DISPLAY"):
    print("SKIP: test-accounts-live (pas d’affichage)")
    sys.exit(0)

import gi  # noqa: E402
gi.require_version("Gtk", "3.0")
from gi.repository import GLib, Gtk  # noqa: E402

pages = runpy.run_path(str(HERE / "winlux-settings-pages.py"), run_name="accounts_live_test")
PAGE_ACCOUNTS = pages["PAGE_ACCOUNTS"]
failures = []


def check(condition, message):
    print(("OK    " if condition else "ÉCHEC ") + message)
    if not condition:
        failures.append(message)


class Page(Gtk.Window, pages["ExtraPages"]):
    SESSIONS_WATCH_MS = 50

    def __init__(self):
        super().__init__()
        self.page = PAGE_ACCOUNTS
        self.rebuilds = 0

    def extra_refresh(self):
        # Comme la vraie page : reconstruite, elle relit les sessions.
        self.rebuilds += 1
        self.watch_open_sessions(self.open_sessions())
        return False


def spin(ms):
    loop = GLib.MainLoop()
    GLib.timeout_add(ms, loop.quit)
    loop.run()


sessions = run / "sessions"
sessions.mkdir()
(sessions / "testeur").write_text("")
page = Page()
check(page.open_sessions() == {"testeur"}, "sessions lues dans /run/winlux/sessions")
page.watch_open_sessions(page.open_sessions())
spin(200)
check(page.rebuilds == 0, "rien ne change : la page n’est pas reconstruite")
(sessions / "bob").write_text("")
spin(200)
check(page.rebuilds == 1, "bob ouvre sa session : la page est reconstruite une fois (%d)" % page.rebuilds)
spin(200)
check(page.rebuilds == 1, "pas de reconstruction en boucle")

dialog = Gtk.Dialog(transient_for=page)
dialog.show()
(sessions / "bob").unlink()
spin(200)
check(page.rebuilds == 1, "boîte de dialogue ouverte : la page attend")
dialog.destroy()
spin(200)
check(page.rebuilds == 2, "boîte fermée : bob a fermé sa session, la page est reconstruite")

page.page = PAGE_ACCOUNTS + 1
spin(150)
check(getattr(page, "_sessions_watch", None) is None, "autre page : la surveillance s’arrête")

source = (HERE / "winlux-settings-pages.py").read_text(encoding="utf-8")
body = source[source.index("    def page_accounts("):source.index("    # ── Comptes : options de connexion")]
check("self.watch_open_sessions(open_sessions)" in body, "la page Comptes surveille les sessions ouvertes")

print("ÉCHECS : %d" % len(failures) if failures else "Comptes : sessions suivies : OK")
sys.exit(1 if failures else 0)
