#!/usr/bin/python3
"""Bloc-notes et Visionneuse d'images de Winlux à la place de Mousepad et
Ristretto (#799, étape 5) : lanceurs, associations de fichiers, épingles du
menu Démarrer et commandes qui ouvraient Mousepad."""
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parent.parent
# Jamais sur l'écran réel : le menu Démarrer est seulement importé.
for variable in ("DISPLAY", "WAYLAND_DISPLAY"):
    os.environ.pop(variable, None)
SCRIPTS = ROOT / "scripts"
APPS = ROOT / "integration/native/applications"
failures = []


def ok(condition, label):
    print(("OK   " if condition else "ÉCHEC ") + label)
    if not condition:
        failures.append(label)


def entry(name):
    values = {}
    for line in (APPS / name).read_text(encoding="utf-8").splitlines():
        key, sep, value = line.partition("=")
        if sep:
            values[key] = value
    return values


notepad, photos = entry("winlux-notepad.desktop"), entry("winlux-photos.desktop")
ok(notepad.get("Exec") == "/usr/bin/winlux-shell-app notepad %f" and "text/plain" in notepad.get("MimeType", "").split(";"),
   "lanceur du Bloc-notes : fichiers texte")
ok(photos.get("Exec") == "/usr/bin/winlux-shell-app photos %f"
   and {"image/png", "image/jpeg", "image/gif", "image/webp"} <= set(photos.get("MimeType", "").split(";")),
   "lanceur de la Visionneuse d'images : photos")
if shutil.which("desktop-file-validate"):
    result = subprocess.run(["desktop-file-validate", str(APPS / "winlux-notepad.desktop"), str(APPS / "winlux-photos.desktop")],
                            capture_output=True, text=True)
    ok(result.returncode == 0, f"lanceurs valides ({result.stdout.strip()})")

with tempfile.TemporaryDirectory() as directory:
    work = Path(directory)
    log = work / "log"
    runtime = work / "winlux"
    runtime.write_text(f"#!/bin/sh\nprintf '%s|' \"$@\" >> {log}\necho >> {log}\nenv | grep '^WINLUX_SHELL_' >> {log} || true\n")
    runtime.chmod(0o755)
    env = {**os.environ, "WINLUX_RUNTIME": str(runtime), "HOME": str(work / "home")}
    (work / "home/Images").mkdir(parents=True)
    image = work / "home/Images/vacances d’été.png"
    image.write_bytes(b"")
    subprocess.run(["sh", str(SCRIPTS / "winlux-shell-app.sh"), "photos", str(image)], env=env, check=True)
    text = log.read_text()
    ok(text.startswith("/opt/winlux/tests/imageviewer.exe|C:\\Images\\vacances d’été.png|"),
       f"winlux-shell-app photos : la visionneuse ouvre l'image ({text.splitlines()[0]!r})")
    log.unlink()
    shell = work / "winlux-shell-app"
    shutil.copy(SCRIPTS / "winlux-shell-app.sh", shell)
    shell.chmod(0o755)
    subprocess.run([str(shell), "editor", str(work / "home/notes.txt")], env=env, check=True)
    text = log.read_text()
    ok("WINLUX_SHELL_APP=notepad" in text and "WINLUX_SHELL_PATH=C:\\notes.txt" in text,
       "winlux-shell-app editor : le Bloc-notes, plus Mousepad")

action = (SCRIPTS / "winlux-desktop-action.sh").read_text()
ok("mousepad" not in action and "winlux-shell-app notepad \"$target\"" in action,
   "Nouveau document texte du Bureau : ouvert dans le Bloc-notes")

start = runpy.run_path(str(SCRIPTS / "winlux-start-menu.py"), run_name="winlux_start_menu_test")
ok("winlux-notepad.desktop" in start["DEFAULTS"] and "org.xfce.mousepad.desktop" not in start["DEFAULTS"],
   "menu Démarrer : Bloc-notes épinglé par défaut")
ok(start["migrate_pins"](["org.xfce.mousepad.desktop", "winlux-notepad.desktop", "org.xfce.ristretto.desktop"])
   == ["winlux-notepad.desktop", "winlux-photos.desktop"], "menu Démarrer : épingles de Mousepad et Ristretto reprises")
ok("org.xfce.mousepad.desktop" not in (ROOT / "integration/native/jeux/winlux-games.py").read_text(),
   "Jeux : épingle par défaut du Bloc-notes")

with tempfile.TemporaryDirectory() as directory:
    home = Path(directory)
    (home / ".config").mkdir()
    (home / ".config/mimeapps.list").write_text(
        "[Default Applications]\ntext/plain=org.xfce.mousepad.desktop;winlux-notepad.desktop;\n"
        "image/png=org.xfce.ristretto.desktop;gimp.desktop;\ntext/html=firefox.desktop;\n"
        "[Added Associations]\ntext/plain=org.xfce.mousepad.desktop;\n")
    env = {**os.environ, "HOME": str(home), "WINLUX_NATIVE_SOURCE": str(ROOT / "integration/native")}
    subprocess.run([sys.executable, "-B", str(SCRIPTS / "winlux-native-config.py")], env=env, check=True,
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    lines = (home / ".config/mimeapps.list").read_text().splitlines()
    ok("text/plain=winlux-notepad.desktop;" in lines and "image/png=winlux-photos.desktop;gimp.desktop;" in lines
       and "text/html=firefox.desktop;" in lines and not any("mousepad" in line or "ristretto" in line for line in lines),
       f"compte existant : associations Mousepad / Ristretto reprises, les autres gardées ({lines})")
with tempfile.TemporaryDirectory() as directory:
    home = Path(directory)
    env = {**os.environ, "HOME": str(home), "WINLUX_NATIVE_SOURCE": str(ROOT / "integration/native")}
    subprocess.run([sys.executable, "-B", str(SCRIPTS / "winlux-native-config.py")], env=env, check=True,
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    text = (home / ".config/mimeapps.list").read_text()
    ok("text/plain=winlux-notepad.desktop;" in text and "mousepad" not in text, "nouveau compte : textes dans le Bloc-notes")

with tempfile.TemporaryDirectory() as directory:
    stage = Path(directory)
    (stage / "etc/xdg").mkdir(parents=True)
    for name in ("mimeapps.list", "xfce-mimeapps.list"):
        (stage / "etc/xdg" / name).write_text("[Default Applications]\ntext/plain=org.xfce.mousepad.desktop;\n"
                                              "application/zip=winlux-explorer.desktop;\n")
    source = (SCRIPTS / "stage-desktop-components.sh").read_text()
    block = source[source.index("# Textes et images"):]
    block = block[:block.index("\ndone\n", block.index("for list in")) + 6]
    subprocess.run(["sh", "-c", block], check=True, env={**os.environ, "project": str(ROOT), "stage": str(stage),
                                                       "mimeapps": str(stage / "etc/xdg/mimeapps.list")})
    for name in ("mimeapps.list", "xfce-mimeapps.list"):
        lines = (stage / "etc/xdg" / name).read_text().splitlines()
        ok("text/plain=winlux-notepad.desktop;" in lines and "image/jpeg=winlux-photos.desktop;" in lines
           and "application/zip=winlux-explorer.desktop;" in lines and lines.count("text/plain=winlux-notepad.desktop;") == 1,
           f"image : {name} envoie textes et images aux applications Winlux")

if failures:
    print(f"{len(failures)} échec(s)")
    sys.exit(1)
print("OK: Bloc-notes et Visionneuse d'images par défaut")
