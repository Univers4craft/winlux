#!/usr/bin/python3
"""Forgejo #1322 : « Changer d'utilisateur » (winlux-lock switch) ouvre
l'écran de connexion avec l'autre compte déjà sélectionné, pas celui de la
session : alice change d'utilisateur, « Bob Neuf » est au centre et « Se
connecter » a le focus. Un verrouillage ordinaire (signin) garde alice.
root, qui ne paraît que dans la session Live, n'est jamais choisi d'office.

À lancer avec xvfb-run."""
import gc
import os
from pathlib import Path
import runpy
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
if not os.environ.get("DISPLAY"):
    print("SKIP : pas d'affichage (lancer sous xvfb-run)")
    sys.exit(0)

tmp = Path(tempfile.mkdtemp(prefix="winlux-lock-switch-"))
os.environ["WINLUX_LOCK_ROOT"] = str(tmp)
os.environ["WINLUX_OSK_ROOT"] = str(tmp)
os.environ["WINLUX_SESSION_USER"] = "alice"
os.environ["WINLUX_LANG"] = "fr"
os.environ["HOME"] = str(tmp / "home/alice")
(tmp / "etc/winlux").mkdir(parents=True)
(tmp / "run/winlux").mkdir(parents=True)
(tmp / "home/alice").mkdir(parents=True)
(tmp / "proc/bus/input").mkdir(parents=True)
(tmp / "proc/bus/input/devices").write_text(
    'I: Bus=0011 Vendor=0001 Product=0001 Version=ab41\nN: Name="AT Translated Set 2 keyboard"\n'
    "H: Handlers=sysrq kbd event0 leds\nB: KEY=402000000 3803078f800d001 feffffdfffefffff fffffffffffffffe\n\n")
(tmp / "etc/passwd").write_text("root:x:0:0:root:/root:/bin/bash\nalice:x:1000:1000:Alice:/home/alice:/bin/bash\n"
                                "bob:x:1001:1001:Bob Neuf:/home/bob:/bin/bash\n")
users = tmp / "etc/winlux/users.conf"
lock = runpy.run_path(str(HERE / "winlux-lock.py"), run_name="lock_switch_user")

import gi  # noqa: E402
gi.require_version("Gtk", "3.0")
from gi.repository import GLib, Gtk  # noqa: E402

failures = []
real_main, real_quit = Gtk.main, Gtk.main_quit


def check(condition, label):
    print(("OK   " if condition else "ÉCHEC ") + label)
    if not condition:
        failures.append(label)


def find_lock():
    found = [o for o in gc.get_objects() if type(o).__name__ == "Lock" and hasattr(o, "password_entry")]
    return found[-1] if found else None


def pump(seconds):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        while Gtk.events_pending():
            Gtk.main_iteration_do(False)
        time.sleep(0.01)


def run(start, scenario):
    def step():
        app = find_lock()
        try:
            if app is None:
                failures.append(f"{start} : écran verrouillé introuvable")
            else:
                pump(0.5)
                scenario(app)
        except Exception as exc:  # noqa: BLE001
            failures.append(f"{start} : exception : {exc}")
        finally:
            for window in Gtk.Window.list_toplevels():
                window.destroy()
            real_quit()
        return False

    def fake_main():
        GLib.timeout_add(800, step)
        GLib.timeout_add_seconds(30, lambda: (failures.append(f"{start} : délai dépassé"), real_quit()) and False)
        real_main()

    Gtk.main = fake_main
    try:
        lock["run_lock"](start)
    finally:
        Gtk.main = real_main
    gc.collect()


users.write_text("alice:root:shadow\nbob:user:shadow\n")
run("switch", lambda app: (
    check(app.view == "signin" and app.user == "bob", f"changer d'utilisateur : Bob sélectionné ({app.user})"),
    check(app.entry is None and not app.password_row.get_visible() and app.signin_button.get_visible(),
          "Bob : « Se connecter », pas de mot de passe sur l'écran d'alice"),
    check(app.signin_button.has_focus() or app.signin_button.is_focus(), "« Se connecter » a le focus")))
run("signin", lambda app: check(app.user == "alice", f"verrouillage ordinaire : alice reste sélectionnée ({app.user})"))
users.write_text("alice:root:shadow\nroot:root:shadow\n")
run("switch", lambda app: check(app.user == "alice", f"Live, seul root en plus : alice reste sélectionnée ({app.user})"))

if failures:
    for failure in failures:
        print("ÉCHEC :", failure)
    sys.exit(1)
print("OK : « Changer d'utilisateur » sélectionne l'autre compte (#1322)")
