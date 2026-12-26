#!/usr/bin/python3
"""Page Compte local : la connexion automatique grise les mots de passe (#1200).

Avec la case cochée, un mot de passe administrateur (root) est demandé et le
compte devient standard : jamais d'administrateur sans mot de passe.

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
        expect(not app.admin_box.get_visible(), "mot de passe administrateur affiché sans connexion automatique")
        capture("avant")
        admin, admin_confirm = entries["admin_password"], entries["admin_password_confirm"]

        app.autologin_check.set_active(True)
        pump(0.2)
        expect(app.config["autologin"], "choix de connexion automatique non retenu")
        expect(not pw.get_sensitive() and not confirm.get_sensitive(), "champs encore actifs, case cochée")
        expect(not app.account_labels["password"].get_sensitive(), "libellé du mot de passe encore actif")
        expect(pw.get_text() == "" and confirm.get_text() == "", "champs non vidés, case cochée")
        expect(app.config["password"] == "", "mot de passe gardé dans la configuration")
        # Mot de passe administrateur obligatoire, avec sa confirmation.
        expect(app.admin_box.get_visible() and admin.get_mapped(), "pas de mot de passe administrateur, case cochée")
        expect(not app.btn_next.get_sensitive(), "« Suivant » permis sans mot de passe administrateur")
        admin.set_text("racine")
        admin_confirm.set_text("autre")
        pump(0.1)
        expect(not app.btn_next.get_sensitive(), "« Suivant » permis, mots de passe administrateur différents")
        expect(app.account_error.get_text() == installer.tr("password_mismatch"), "différence non signalée")
        admin_confirm.set_text("racine")
        pump(0.1)
        expect(app.btn_next.get_sensitive(), "« Suivant » bloqué avec un mot de passe administrateur valide")
        expect(app.account_error.get_text() == "", "message d'erreur affiché, case cochée")
        expect(app.config["admin_password"] == "racine", "mot de passe administrateur non retenu")
        capture("apres")

        app.autologin_check.set_active(False)
        pump(0.1)
        expect(pw.get_sensitive() and confirm.get_sensitive(), "champs encore grisés, case décochée")
        expect(not app.btn_next.get_sensitive(), "« Suivant » permis sans mot de passe, case décochée")
        expect(not app.admin_box.get_visible(), "mot de passe administrateur resté, case décochée")
        expect(app.config["admin_password"] == "" and admin.get_text() == "", "mot de passe administrateur gardé")
        pw.set_text("secret")
        confirm.set_text("autre")
        pump(0.1)
        expect(not app.btn_next.get_sensitive(), "« Suivant » permis avec deux mots de passe différents")
        confirm.set_text("secret")
        pump(0.1)
        expect(app.btn_next.get_sensitive(), "« Suivant » grisé avec deux mots de passe identiques")

        os.chown = lambda *_a, **_k: None  # pas root ici

        def accounts(root):
            files = {}
            for name in ("shadow", "group"):
                with open(f"{root}/etc/{name}") as f:
                    files[name] = {line.split(":")[0]: line.split(":") for line in f.read().splitlines()}
            return files

        # Avec mot de passe : compte administrateur (sudo), root inchangé.
        with tempfile.TemporaryDirectory() as root:
            app.configure_user(root)
            files = accounts(root)
            expect(files["shadow"]["damien"][1].startswith("$6$"), "mot de passe du compte non chiffré")
            expect("damien" in files["group"]["sudo"][3].split(","), "compte avec mot de passe hors du groupe sudo")
            expect(os.path.exists(f"{root}/etc/sudoers.d/damien"), "pas de règle sudo pour l'administrateur")

        # Connexion automatique : compte standard sans mot de passe (champ
        # vide), root avec le mot de passe administrateur.
        app.autologin_check.set_active(True)
        pump(0.1)
        admin.set_text("racine")
        admin_confirm.set_text("racine")
        pump(0.1)
        with tempfile.TemporaryDirectory() as root:
            os.makedirs(f"{root}/etc/sudoers.d")
            with open(f"{root}/etc/group", "w") as f:
                f.write("root:x:0:\nsudo:x:27:damien,autre\nplugdev:x:46:\n")
            with open(f"{root}/etc/sudoers.d/damien", "w") as f:
                f.write("damien ALL=(ALL:ALL) ALL\n")
            app.configure_user(root)
            files = accounts(root)
            expect(files["shadow"]["damien"][1] == "", f"compte sans champ vide : {files['shadow']['damien']}")
            root_hash = files["shadow"]["root"][1]
            expect(root_hash.startswith("$6$"), f"root sans mot de passe administrateur : {root_hash}")
            import ctypes
            import ctypes.util
            lib = ctypes.CDLL(ctypes.util.find_library("crypt") or "libcrypt.so.1")
            lib.crypt.restype = ctypes.c_char_p
            expect(lib.crypt(b"racine", root_hash.encode()).decode() == root_hash, "mot de passe root différent")
            expect(files["group"]["sudo"][3].split(",") == ["autre"], f"compte resté dans sudo : {files['group']['sudo']}")
            expect("damien" in files["group"]["plugdev"][3].split(","), "autres groupes perdus")
            expect(not os.path.exists(f"{root}/etc/sudoers.d/damien"), "règle sudo laissée au compte standard")
            expect(os.path.exists(f"{root}/etc/winlux/root-enabled"), "su sans le mot de passe root")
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
