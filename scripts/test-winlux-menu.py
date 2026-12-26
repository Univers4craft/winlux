#!/usr/bin/python3
"""winlux-menu : menu GTK au style de la session (Forgejo #822, #824).

Sous un Xvfb à soi (jamais l'écran de la session) :
1. le menu s'ouvre, ancré au point demandé (coin bas gauche au-dessus de la barre) ;
2. un clic sur une entrée lance sa commande, puis le menu se ferme et le
   processus se termine ;
3. un deuxième appel pendant qu'un menu est ouvert le referme (bascule) ;
4. lignes assez hautes pour l'accent d'une majuscule (« Écran ») : au moins
   la hauteur de la police plus 10 px de marge (Openbox : 0) ;
5. winlux-run show-menu quick et desktop transmettent des libellés traduits.
"""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parent.parent
MENU = ROOT / "scripts/winlux-menu.py"
failures = []


def ok(condition, label):
    print(("OK    " if condition else "ÉCHEC ") + label)
    if not condition: failures.append(label)


# ── 5. Descriptions transmises par winlux-run (sans écran) ──
with tempfile.TemporaryDirectory() as folder:
    fake = Path(folder) / "menu"
    fake.write_text(f"#!/bin/sh\ncat > {folder}/spec.json\necho \"$@\" > {folder}/args\n")
    fake.chmod(0o755)
    for lang, name, word in (("en", "quick", "Task manager"), ("de", "desktop", "Aktualisieren")):
        env = {k: v for k, v in os.environ.items() if k != "DISPLAY"}
        env.update(WINLUX_LANG=lang, WINLUX_MENU=str(fake))
        subprocess.run([sys.executable, str(ROOT / "scripts/winlux-run.py"), "show-menu", name], env=env, timeout=30)
        spec = json.loads((Path(folder) / "spec.json").read_text())
        labels = json.dumps(spec, ensure_ascii=False)
        ok(word in labels, f"show-menu {name} en {lang} : « {word} »")
    args = (Path(folder) / "args").read_text()
    ok("--at" not in args, "menu du bureau : sous le pointeur")

tools = [shutil.which(name) for name in ("Xvfb", "xdotool")]
if not all(tools):
    print("Xvfb ou xdotool absent : menu réel non lancé")
    sys.exit(1 if failures else 0)

display = ":%d" % (150 + os.getpid() % 100)
server = subprocess.Popen(["Xvfb", display, "-screen", "0", "1280x800x24"],
                          stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
work = Path(tempfile.mkdtemp(prefix="winlux-menu-"))
env = {**os.environ, "DISPLAY": display, "XDG_RUNTIME_DIR": str(work), "GTK_THEME": "Adwaita",
       "NO_AT_BRIDGE": "1"}
marker = work / "lancé"
spec = {"items": [
    {"label": "Écran de veille", "command": f"touch {marker}", "icon": "preferences-desktop-screensaver"},
    {"separator": True},
    {"label": "Sous-menu", "items": [{"label": "Rien", "command": "true"}]},
    {"label": "Grisé", "command": "true", "sensitive": False},
]}
(work / "spec.json").write_text(json.dumps(spec))


def xdo(*args):
    return subprocess.run(["xdotool", *map(str, args)], env=env, capture_output=True, text=True, timeout=10).stdout


def find_menu(timeout=6):
    end = time.time() + timeout
    while time.time() < end:
        for wid in xdo("search", "--onlyvisible", "--class", "winlux-menu").split():
            geometry = xdo("getwindowgeometry", "--shell", wid)
            values = dict(line.split("=", 1) for line in geometry.split() if "=" in line)
            if int(values.get("HEIGHT", 0)) > 40:
                return {k: int(v) for k, v in values.items() if v.isdigit()}
        time.sleep(0.2)
    return None


try:
    time.sleep(1.0)
    menu = subprocess.Popen([sys.executable, str(MENU), "--at", "4,760", "--anchor", "bottom-left", str(work / "spec.json")],
                            env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    geometry = find_menu()
    ok(geometry is not None, "1. le menu s'ouvre")
    if geometry:
        ok(abs(geometry["X"] - 4) <= 8 and abs(geometry["Y"] + geometry["HEIGHT"] - 760) <= 8,
           f"1. coin bas gauche posé en (4, 760) : {geometry}")
        # 4 entrées (dont un séparateur) : hauteur par ligne ≥ police (~15 px) + marges.
        ok(geometry["HEIGHT"] >= 3 * 30, f"4. lignes hautes (accent des majuscules) : {geometry['HEIGHT']} px")
        xdo("mousemove", geometry["X"] + 40, geometry["Y"] + 22)
        time.sleep(0.3)
        xdo("click", 1)
    try:
        menu.wait(timeout=6)
    except subprocess.TimeoutExpired:
        menu.kill()
    time.sleep(0.5)
    ok(marker.exists(), "2. clic sur l'entrée : commande lancée")
    ok(menu.returncode == 0, f"2. processus terminé après le choix (code {menu.returncode})")

    first = subprocess.Popen([sys.executable, str(MENU), str(work / "spec.json")], env=env,
                             stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    opened = find_menu() is not None
    second = subprocess.run([sys.executable, str(MENU), str(work / "spec.json")], env=env, timeout=10,
                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        first.wait(timeout=5)
        closed = True
    except subprocess.TimeoutExpired:
        first.kill(); closed = False
    ok(opened and closed and second.returncode == 0, "3. deuxième appel : le menu ouvert se referme")
finally:
    server.terminate()
    server.wait(timeout=10)
    shutil.rmtree(work, ignore_errors=True)

sys.exit(1 if failures else 0)
