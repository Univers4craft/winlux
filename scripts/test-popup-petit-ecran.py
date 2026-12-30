#!/usr/bin/python3
"""#1344 : à 200 % sur un petit écran, le panneau Notifications et calendrier
tient dans l'écran.

Sous Xvfb, avec un écran de 640 × 400 (1280 × 800 à 200 %), puis de
1366 × 768 : le panneau s'ouvre sans dépasser la zone utile, l'en-tête
(« Ne pas déranger ») reste visible, et sur le petit écran seulement le
calendrier se replie de lui-même ; le bouton le rouvre. Sans Xvfb ou sans
GTK, le test le dit et s'arrête."""
import os
import runpy
import shutil
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
if os.environ.get("WINLUX_POPUP_ECRAN"):
    m = runpy.run_path(str(HERE / "winlux-popup.py"), run_name="popup_petit_ecran")
    from gi.repository import GLib
    app = m["Popup"]("calendar")

    def mesure():
        area = app.anchor[0]
        x, y = app.window.get_position()
        width, height = app.window.get_size()
        inside = y >= area.y and y + height <= area.y + area.height and x >= area.x
        header = app.dnd.get_mapped()
        print(f"{inside} {header} {app.month_box.get_visible()} {area.height} {height}")
        app.toggle_calendar()
        GLib.timeout_add(500, apres)
        return False

    def apres():
        print(f"{app.month_box.get_visible()}")
        app.quit()
        return False
    # Sans gestionnaire de fenêtres, le focus X suit le pointeur : le panneau
    # rétréci perdrait le focus et se fermerait ; seule sa mise en page compte.
    app.hide = lambda *_: True
    app.connect("activate", lambda *_: GLib.timeout_add(1500, mesure))
    app.run([])
    raise SystemExit(0)

if not shutil.which("Xvfb"):
    print("(Xvfb absent : panneau non vérifié ici)"); raise SystemExit(0)
try:
    subprocess.run([sys.executable, "-c", "import gi; gi.require_version('Gtk','3.0'); from gi.repository import Gtk"],
                   check=True, capture_output=True, timeout=30)
except (subprocess.SubprocessError, OSError):
    print("(GTK absent : panneau non vérifié ici)"); raise SystemExit(0)
problems = []
for screen, small in (("640x400x24", True), ("1366x768x24", False)):
    for numero in range(120, 160):
        if not Path(f"/tmp/.X11-unix/X{numero}").exists(): break
    serveur = subprocess.Popen(["Xvfb", f":{numero}", "-nolisten", "tcp", "-screen", "0", screen],
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        for _ in range(100):
            if Path(f"/tmp/.X11-unix/X{numero}").exists(): break
            time.sleep(0.05)
        env = dict(os.environ, DISPLAY=f":{numero}", NO_AT_BRIDGE="1", WINLUX_POPUP_ECRAN="1")
        run = subprocess.run([sys.executable, "-B", __file__], env=env, capture_output=True, text=True, timeout=60)
        out = run.stdout.split()
        print(screen, ": dans l'écran, en-tête visible, calendrier ouvert, hauteur utile, hauteur :", out[:5], "après le bouton :", out[5:])
        if len(out) != 6:
            problems.append(f"{screen} : pas de mesure ({run.stderr[-400:]})"); continue
        inside, header, calendar, _room, _height, after = out
        if inside != "True": problems.append(f"{screen} : le panneau dépasse de l'écran")
        if header != "True": problems.append(f"{screen} : en-tête des notifications invisible")
        if calendar != ("False" if small else "True"):
            problems.append(f"{screen} : calendrier {'ouvert' if calendar == 'True' else 'replié'}")
        if after == calendar: problems.append(f"{screen} : le bouton ne replie ni ne rouvre le calendrier")
    finally:
        serveur.terminate(); serveur.wait()
if problems:
    print("ÉCHEC :", "; ".join(problems)); raise SystemExit(1)
print("OK: panneau Notifications et calendrier dans l'écran, calendrier repliable (#1344)")
