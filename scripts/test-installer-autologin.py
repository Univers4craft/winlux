#!/usr/bin/python3
"""Page Compte local : la connexion automatique grise les mots de passe (#1200).

À lancer avec xvfb-run (1366x768). Case cochée : les champs « Mot de passe »
et « Confirmer » sont vidés et grisés, « Suivant » est permis sans mot de
passe. Case décochée : les champs redeviennent actifs et « Suivant » demande
un mot de passe identique à sa confirmation. L'installation écrit alors un
champ vide dans /etc/shadow (compte sans mot de passe, accepté par le verrou).
WINLUX_CAPTURE=prefixe enregistre prefixe-avant.png et prefixe-apres.png.
"""
import importlib.util
import os
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
os.environ["WINLUX_OSK_ROOT"] = tempfile.mkdtemp(prefix="winlux-autologin-root-")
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


def capture(suffix):
    app.show_touch_keyboard(False)
    pump(0.3)
    prefix = os.environ.get("WINLUX_CAPTURE")
    if not prefix:
        return
    from gi.repository import Gdk
    win = app.win.get_window()
    Gdk.pixbuf_get_from_window(win, 0, 0, win.get_width(), win.get_height()).savev(
        f"{prefix}-{suffix}.png", "png", [], [])


def check():
    try:
        entries = app.account_entries
        pw, confirm = entries["password"], entries["password_confirm"]
        app.current_step = installer.step_index("account")
        app.update_step()
        pump(0.3)
        entries["username"].set_text("damien")
        pw.set_text("secret")
        confirm.set_text("secret")
        pump(0.1)
        expect(app.btn_next.get_sensitive(), "« Suivant » grisé avec un mot de passe valide")
        expect(pw.get_sensitive() and confirm.get_sensitive(), "champs grisés sans connexion automatique")
        capture("avant")

        app.autologin_check.set_active(True)
        pump(0.2)
        expect(app.config["autologin"], "choix de connexion automatique non retenu")
        expect(not pw.get_sensitive() and not confirm.get_sensitive(), "champs encore actifs, case cochée")
        expect(not app.account_labels["password"].get_sensitive(), "libellé du mot de passe encore actif")
        expect(pw.get_text() == "" and confirm.get_text() == "", "champs non vidés, case cochée")
        expect(app.config["password"] == "", "mot de passe gardé dans la configuration")
        expect(app.btn_next.get_sensitive(), "« Suivant » bloqué sans mot de passe, case cochée")
        expect(app.account_error.get_text() == "", "message d'erreur affiché, case cochée")
        capture("apres")

        app.autologin_check.set_active(False)
        pump(0.1)
        expect(pw.get_sensitive() and confirm.get_sensitive(), "champs encore grisés, case décochée")
        expect(not app.btn_next.get_sensitive(), "« Suivant » permis sans mot de passe, case décochée")
        pw.set_text("secret")
        confirm.set_text("autre")
        pump(0.1)
        expect(not app.btn_next.get_sensitive(), "« Suivant » permis avec deux mots de passe différents")
        confirm.set_text("secret")
        pump(0.1)
        expect(app.btn_next.get_sensitive(), "« Suivant » grisé avec deux mots de passe identiques")

        # Compte écrit sans mot de passe : champ vide dans /etc/shadow.
        app.autologin_check.set_active(True)
        pump(0.1)
        os.chown = lambda *_a, **_k: None  # pas root ici
        with tempfile.TemporaryDirectory() as root:
            app.configure_user(root)
            with open(f"{root}/etc/shadow") as f:
                lines = [line for line in f.read().splitlines() if line.startswith("damien:")]
            expect(len(lines) == 1 and lines[0].split(":")[1] == "",
                   f"/etc/shadow sans champ vide pour le compte : {lines}")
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
print("OK : connexion automatique, mots de passe grisés, vidés et hors validation")
