#!/usr/bin/python3
"""Page Compte local : deux mots de passe différents bloquent « Suivant » (#1279).

À lancer avec xvfb-run. Avant le correctif, « Suivant » restait actif malgré
« Les mots de passe ne correspondent pas. » : le premier champ, faute de
frappe comprise, devenait le mot de passe du compte.
"""
import importlib.util
import os
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
# Pas de /proc/bus/input dans cette racine : aucun clavier physique, comme
# sur une tablette.
os.environ["WINLUX_OSK_ROOT"] = tempfile.mkdtemp(prefix="winlux-password-root-")
spec = importlib.util.spec_from_file_location("installer", os.path.join(HERE, "winlux-installer.py"))
installer = importlib.util.module_from_spec(spec)
spec.loader.exec_module(installer)
installer.detect_disks = lambda: []

from gi.repository import GLib, Gtk  # noqa: E402

app = installer.InstallerApp()
failures = []


def expect(cond, message):
    if not cond:
        failures.append(message)


def pump(seconds=0.0):
    end = GLib.get_monotonic_time() + int(seconds * 1e6)
    while True:
        while Gtk.events_pending():
            Gtk.main_iteration_do(False)
        if GLib.get_monotonic_time() >= end:
            return
        GLib.usleep(20000)


def check():
    try:
        app.current_step = installer.step_index("account")
        app.update_step()
        pump(0.3)
        e = app.account_entries
        e["fullname"].set_text("Test User")
        e["username"].set_text("tester")
        e["password"].set_text("secret12")
        e["password_confirm"].set_text("secret13")
        pump(0.2)
        expect(not app.btn_next.get_sensitive(), "mots de passe différents mais « Suivant » actif")
        expect(app.account_error.get_text() == installer.tr("password_mismatch"), "message de différence absent")
        e["password_confirm"].set_text("secret12")
        pump(0.2)
        expect(app.btn_next.get_sensitive(), "mots de passe identiques mais « Suivant » grisé")
        expect(app.account_error.get_text() == "", "message resté affiché")
        e["password"].set_text("secret1")
        pump(0.2)
        expect(not app.btn_next.get_sensitive(), "premier champ modifié après coup mais « Suivant » actif")
    except Exception as exc:  # noqa: BLE001
        import traceback
        traceback.print_exc()
        failures.append(f"exception : {exc}")
    finally:
        app.quit()


def startup(_app):
    GLib.timeout_add(600, lambda: check() or False)


app.connect("activate", startup)
app.run([])
if failures:
    for failure in failures:
        print("ÉCHEC :", failure)
    sys.exit(1)
print("OK : la confirmation du mot de passe doit être identique pour continuer")
