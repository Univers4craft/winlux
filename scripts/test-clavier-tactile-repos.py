#!/usr/bin/python3
"""Icône du clavier tactile au repos (#3419).

Avant : le greffon genmon n° 12 lançait `winlux-osk tray`, un Python neuf,
toutes les 5 s (10 en 60 s sur le vrai PC de damien, ≈ 52 ms de CPU chacun).
Après : la barre de Winlux (#799) garde winlux-tray chargé et calcule la
même ligne dans son propre processus, sans démarrer de Python.

Vérifié, sans affichage :
1. La ligne de winlux-tray est celle de `winlux-osk tray`, avec et sans
   clavier physique, réglage auto, toujours et jamais, et suit un clavier
   branché.
2. `winlux-osk panel` n'a plus de greffon à régler, et la barre affiche
   l'icône.
"""
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
tmp = Path(tempfile.mkdtemp(prefix="winlux-osk-repos."))
os.environ.update(WINLUX_OSK_ROOT=str(tmp), HOME=str(tmp / "home"), WINLUX_LANG="fr",
                  XDG_CACHE_HOME=str(tmp / "cache"), XDG_CONFIG_HOME=str(tmp / "home/.config"))
failures = []


def ok(condition, label):
    print(("OK   " if condition else "ÉCHEC ") + label, flush=True)
    if not condition:
        failures.append(label)


KEYBOARD = """I: Bus=0011 Vendor=0001 Product=0001 Version=ab41
N: Name="AT Translated Set 2 keyboard"
H: Handlers=sysrq kbd event0 leds
B: KEY=402000000 3803078f800d001 feffffdfffefffff fffffffffffffffe

"""
POWER = """I: Bus=0019 Vendor=0000 Product=0001 Version=0000
N: Name="Power Button"
H: Handlers=kbd event1
B: KEY=10000000000000 0

"""
(tmp / "proc/bus/input").mkdir(parents=True)
(tmp / "home/.config/winlux").mkdir(parents=True)
devices = tmp / "proc/bus/input/devices"
conf = tmp / "home/.config/winlux/osk.conf"
tray = runpy.run_path(str(HERE / "winlux-tray.py"), run_name="tray_osk_test")


def direct():
    return subprocess.run([sys.executable, "-B", str(HERE / "winlux-osk.py"), "tray"],
                          capture_output=True, text=True, timeout=30).stdout.strip()


# 1. Même ligne que l'ancien Python, et elle suit l'état.
cases = [("auto", POWER, True), ("auto", POWER + KEYBOARD, False), ("always", POWER + KEYBOARD, True), ("never", POWER, False)]
for mode, text, shown in cases:
    conf.write_text(f"OSK_ICON={mode}\n")
    devices.write_text(text)
    line = tray["render"]("osk")
    ok(line == direct() and ("<img>" in line) == shown,
       f"réglage {mode}, {'clavier branché' if KEYBOARD in text else 'sans clavier'} : même ligne que winlux-osk tray (#3419)")

# 2. winlux-osk panel ne règle plus aucun greffon : la barre de Winlux (#799)
# lit l'icône par winlux-tray elle-même.
osk = runpy.run_path(str(HERE / "winlux-osk.py"), run_name="osk_panel_test")
ok(osk["set_panel"](True) is True and osk["set_panel"](False) is True, "winlux-osk panel : sans greffon XFCE, rien à régler (#799)")
taskbar = (HERE / "winlux-taskbar.py").read_text()
ok('"osk"' in taskbar, "la barre de Winlux affiche l'icône du clavier tactile (#3419)")

shutil.rmtree(tmp, ignore_errors=True)
if failures:
    raise SystemExit(f"{len(failures)} échec(s)")
print("clavier tactile au repos : OK")
