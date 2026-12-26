#!/usr/bin/python3
"""Écran verrouillé : la liste des comptes suit les comptes du PC (#886).

Test VM du 21 décembre 2026 : l'écran verrouillé d'une session restée
ouverte lisait la liste des comptes une seule fois, à son lancement ;
« Carole », créée ensuite, n'y figurait pas, et ne pouvait pas se
reconnecter depuis cet écran après « Se déconnecter ». Ici : un compte
ajouté puis retiré de users.conf pendant que l'écran est à l'horloge
apparaît puis disparaît au réveil suivant.

À lancer avec xvfb-run.
"""
import gc
import os
from pathlib import Path
import runpy
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
tmp = Path(tempfile.mkdtemp(prefix="winlux-lock-refresh-"))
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

lock = runpy.run_path(str(HERE / "winlux-lock.py"), run_name="lock_refresh_gui")
(tmp / "etc/passwd").write_text("root:x:0:0:root:/root:/bin/bash\nalice:x:1000:1000:Alice:/home/alice:/bin/bash\n"
                                "bob:x:1001:1001:Bob Martin:/home/bob:/bin/bash\n"
                                "carole:x:1002:1002:Carole Petit:/home/carole:/bin/bash\n")
users = tmp / "etc/winlux/users.conf"
users.write_text("alice:root:shadow\nbob:user:shadow\n")

import gi  # noqa: E402
gi.require_version("Gtk", "3.0")
from gi.repository import GLib, Gtk  # noqa: E402

failures = []
real_main, real_quit = Gtk.main, Gtk.main_quit


def find_lock():
    for obj in gc.get_objects():
        if type(obj).__name__ == "Lock" and hasattr(obj, "password_entry"):
            return obj
    return None


def pump(seconds):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        while Gtk.events_pending():
            Gtk.main_iteration_do(False)
        time.sleep(0.01)


def check(condition, label):
    print(("OK   " if condition else "ÉCHEC ") + label)
    if not condition:
        failures.append(label)


def labels(app):
    return [b.get_label() for b in app.accounts.get_children() if b.get_mapped()]


def sleep_and_wake(app):
    app.last_typing -= 31
    pump(1.5)
    app.show_signin()
    pump(0.5)


def scenario():
    app = find_lock()
    try:
        if app is None:
            failures.append("écran verrouillé introuvable")
            return False
        pump(0.5)
        app.show_signin()
        pump(0.5)
        check(labels(app) == ["Alice", "Bob Martin"], f"au lancement : Alice et Bob ({labels(app)})")
        # Un administrateur crée Carole pendant que cet écran attend.
        users.write_text("alice:root:shadow\nbob:user:shadow\ncarole:user:shadow\n")
        sleep_and_wake(app)
        check(labels(app) == ["Alice", "Bob Martin", "Carole Petit"],
              f"compte créé entre-temps : Carole apparaît au réveil ({labels(app)})")
        app.select_account("carole")
        check(app.user == "carole", "Carole peut être choisie")
        # Carole supprimée : son bouton disparaît, le propriétaire revient.
        users.write_text("alice:root:shadow\nbob:user:shadow\n")
        app.show_clock()
        app.select_account("carole")
        app.show_signin()
        pump(0.5)
        check(labels(app) == ["Alice", "Bob Martin"], f"compte supprimé : Carole disparaît ({labels(app)})")
        check(app.user == "alice", "compte supprimé : le propriétaire est de nouveau choisi")
        # Seul compte restant : plus de liste du tout.
        users.write_text("alice:root:shadow\n")
        sleep_and_wake(app)
        check(labels(app) == [], f"un seul compte : pas de liste ({labels(app)})")
    except Exception as exc:  # noqa: BLE001
        failures.append(f"exception : {exc}")
    finally:
        real_quit()
    return False


def fake_main():
    GLib.timeout_add(800, scenario)
    GLib.timeout_add_seconds(40, lambda: (failures.append("délai dépassé"), real_quit()) and False)
    real_main()


Gtk.main, Gtk.main_quit = fake_main, real_quit
try:
    lock["run_lock"]("signin")
finally:
    Gtk.main = real_main

if failures:
    for failure in failures:
        print("ÉCHEC :", failure)
    sys.exit(1)
print("OK : écran verrouillé, la liste des comptes suit les comptes du PC")
