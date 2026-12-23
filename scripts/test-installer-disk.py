#!/usr/bin/python3
"""Installer error page (HP ProBook 6450b, Forgejo #1206).

A failed command is explained in the installer's language with the tool's own
message, and the error page offers « Réessayer ».
With DISPLAY (xvfb-run), also drives the real error page and its Retry button.
"""
import importlib.util
import os
import subprocess
import sys
import tempfile
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
os.environ["WINLUX_OSK_ROOT"] = tempfile.mkdtemp(prefix="winlux-disk-root-")
spec = importlib.util.spec_from_file_location("installer", os.path.join(HERE, "winlux-installer.py"))
installer = importlib.util.module_from_spec(spec)
spec.loader.exec_module(installer)
installer.detect_disks = lambda: []

fails = 0


def ok(cond, msg):
    global fails
    print(("OK   " if cond else "ÉCHEC ") + msg)
    fails += 0 if cond else 1


installer.TRANSLATIONS  # noqa: B018
os.environ.pop("LANG", None)

# 1. A failed command keeps the tool's message.
err = subprocess.CalledProcessError(1, ["parted", "-s", "/dev/sda"], stderr="Error: boom")
ok("a échoué" in installer.command_failure_text(err) and "boom" in installer.command_failure_text(err),
   "échec générique : commande entière et sortie d'erreur")

# 5. Translations in the 6 languages.
for key in ("btn_retry", "err_command_failed", "err_command_timeout"):
    langs = [lang for lang, table in installer.TRANSLATIONS.items() if key in table]
    ok(len(langs) >= 6, f"{key} traduit ({len(langs)} langues)")

# 6. Error page: cross, no Reboot, Retry back to the summary. Only under
# xvfb-run (never on a real screen).
if os.environ.get("DISPLAY") and "xvfb-run" in os.environ.get("XAUTHORITY", ""):
    from gi.repository import GLib, Gtk  # noqa: E402
    app = installer.InstallerApp()
    app.cleanup_windows_import = lambda: None

    def pump(seconds):
        end = GLib.get_monotonic_time() + int(seconds * 1e6)
        while GLib.get_monotonic_time() < end:
            while Gtk.events_pending():
                Gtk.main_iteration_do(False)
            GLib.usleep(20000)

    def check():
        try:
            app.install_error("La commande « parted » a échoué (code 1).")
            pump(0.3)
            ok(app.done_icon.get_text() == "✕", "page d'erreur : croix")
            ok(app.done_retry_btn.get_visible() and not app.done_reboot_btn.get_visible(),
               "page d'erreur : Réessayer visible, Redémarrer caché")
            app.done_retry_btn.clicked()
            pump(0.3)
            ok(installer.STEP_KEYS[app.current_step] == "summary", "Réessayer ramène au résumé")
            ok(app.done_icon.get_text() == "✓" and not app.done_retry_btn.get_visible(),
               "page de fin remise à neuf")
        except Exception as exc:  # noqa: BLE001
            ok(False, f"exception : {exc}")
        finally:
            app.quit()

    app.connect("activate", lambda _a: GLib.timeout_add(600, lambda: check() or False))
    app.run([])
else:
    print("(sans xvfb-run : page d'erreur non pilotée)")

sys.exit(1 if fails else 0)
