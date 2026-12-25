#!/usr/bin/python3
"""Barre des tâches à gauche ou à droite de l'écran (#110).

Ce que la position change hors de la barre elle-même :
1. Windows + X (rc.xml d'openbox) s'ouvre contre la barre verticale.
2. Le menu Démarrer lit la position du compte.
3. Les notifications ne gardent pas 48 px libres en bas quand la barre
   réserve un côté.
4. Paramètres > Personnalisation propose la position, en quatre langues.
La barre (ordre, ancrage, largeur) est vérifiée par test-taskbar-redesign.py.
"""
import os
from pathlib import Path
import runpy
import tempfile
from types import SimpleNamespace

ROOT = Path(__file__).resolve().parent.parent
failures = []


def ok(condition, label):
    print(("OK   " if condition else "ÉCHEC ") + label)
    if not condition:
        failures.append(label)


work = Path(tempfile.mkdtemp())
os.environ["XDG_CONFIG_HOME"] = str(work)
(work / "winlux").mkdir()
conf = work / "winlux/taskbar.conf"

run = runpy.run_path(str(ROOT / "scripts/winlux-run.py"), run_name="barre_position")
ok(run["menu_position"]("center", "40") == "<position><x>center</x><y>-40</y></position>",
   "Windows + X, barre en bas : inchangé, au-dessus de la barre")
ok(run["menu_position"]("left", "76", "left") == "<position><x>76</x><y>0</y></position>",
   "Windows + X, barre à gauche alignée en haut : contre la barre, en haut")
ok(run["menu_position"]("center", "76", "right") == "<position><x>-76</x><y>center</y></position>",
   "Windows + X, barre à droite centrée : contre la barre, au milieu de la hauteur")
ok(run["menu_position"]("center", "48", "top") == "<position><x>center</x><y>48</y></position>",
   "Windows + X, barre en haut : sous la barre")
conf.write_text("STYLE=classic\nPOSITION=right\n")
ok(run["_side"]() == "right", "Windows + X : position du compte relue")
conf.write_text("POSITION=haut\n")
ok(run["_side"]() == "bottom", "Windows + X : valeur inconnue, barre en bas")

menu = (ROOT / "scripts/winlux-start-menu.py").read_text(encoding="utf-8")
side = menu[menu.index("def taskbar_side"):]
side = side[:side.index("\ndef ", 1)]
space = {"Path": Path, "os": os}
exec(side, space)
conf.write_text("POSITION=left\n")
ok(space["taskbar_side"]() == "left", "menu Démarrer : barre à gauche relue")
conf.write_text("")
ok(space["taskbar_side"]() == "bottom", "menu Démarrer : barre en bas par défaut")
ok('self.menu_side = taskbar_side()' in menu and 'area.x + area.width - width - 12' in menu,
   "menu Démarrer : posé contre la barre verticale")

source = (ROOT / "scripts/winlux-notifications.py").read_text(encoding="utf-8")
toast = source[source.index("def toast_position"):]
toast = toast[:toast.index("\ndef ", 1)]
space = {"TOAST_MARGIN": 12}
exec(toast, space)
screen = SimpleNamespace(x=0, y=0, width=1920, height=1080)
ok(space["toast_position"](SimpleNamespace(x=76, y=0, width=1844, height=1080), screen, 360, 100) == (1920 - 360 - 12, 1080 - 100 - 12),
   "notification, barre à gauche : en bas à droite, sans marge de barre")
ok(space["toast_position"](SimpleNamespace(x=0, y=0, width=1920, height=1080), screen, 360, 100) == (1920 - 360 - 12, 1080 - 48 - 100 - 12),
   "notification, barre non réservée : 48 px gardés en bas")

popup = (ROOT / "scripts/winlux-popup.py").read_text(encoding="utf-8")
ok("left=area.x>screen.x" in popup and "x=area.x+12 if left" in popup,
   "réglages rapides et agenda : en bas à gauche avec une barre à gauche")

tray = (ROOT / "scripts/winlux-tray.py").read_text(encoding="utf-8")
ok('taskbar["POSITION"] in ("left", "right") or screen_width() < 1500' in tray
   and 'if taskbar_preferences()["POSITION"] in ("left", "right"):\n            floating = True' in tray,
   "barre verticale : loupe seule à la place de la zone de recherche, contrepoids d'un pixel")

pages = (ROOT / "scripts/winlux-settings-pages.py").read_text(encoding="utf-8")
ok('"taskbar-position", value' in pages and all(f'"{text}": (' in pages for text in
   ("À gauche de l’écran", "À droite de l’écran")),
   "Paramètres : réglage Position avec ses libellés traduits")

if failures:
    raise SystemExit(f"{len(failures)} échec(s)")
print("OK: barre des tâches à gauche ou à droite (#110)")
