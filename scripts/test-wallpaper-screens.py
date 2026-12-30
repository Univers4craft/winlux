#!/usr/bin/python3
"""Fond par écran (#1297) : winlux-personalize wallpaper-output écrit
outputs[sortie] dans wallpaper.json, le bureau le prend pour cet écran, et
la page propose « Définir pour l'écran N » quand plusieurs écrans sont
branchés. Aucune fenêtre n'est ouverte."""
import ast
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

import gi
gi.require_version("GdkPixbuf", "2.0")
from gi.repository import GdkPixbuf

HERE = Path(__file__).resolve().parent


def functions(script, names, **space):
    tree = ast.parse((HERE / script).read_text(encoding="utf-8"))
    wanted = [node for node in tree.body if isinstance(node, ast.FunctionDef) and node.name in names]
    assert len(wanted) == len(names), (script, names)
    module = ast.Module(body=wanted, type_ignores=[])
    ast.fix_missing_locations(module)
    space.update(json=json, os=os, re=re, Path=Path)
    exec(compile(module, script, "exec"), space)
    return space


with tempfile.TemporaryDirectory() as folder:
    root = Path(folder).resolve()
    home = root / "home"
    config = home / ".config/winlux"
    config.mkdir(parents=True)
    stored = config / "wallpaper.json"
    pictures = []
    for name, rgba in (("commun.png", 0x204060FF), ("gauche.png", 0xFF0000FF), ("droite.png", 0x0000FFFF)):
        image = GdkPixbuf.Pixbuf.new(GdkPixbuf.Colorspace.RGB, False, 8, 8, 8)
        image.fill(rgba)
        image.savev(str(root / name), "png", [], [])
        pictures.append(str(root / name))
    common, left, right = pictures
    (root / "notes.txt").write_text("pas une image")
    stored.write_text(json.dumps({"default": common, "outputs": {}, "color": "#1e1e2e", "fit": "fit"}))
    env = dict(os.environ, HOME=str(home), LANG="C.UTF-8", LC_ALL="C.UTF-8", PATH="/usr/bin:/bin")

    def personalize(*args):
        return subprocess.run([sys.executable, "-I", str(HERE / "winlux-personalize.py"), *args], env=env,
                              capture_output=True, text=True, timeout=30)

    result = personalize("wallpaper-output", "HDMI-1", left)
    assert result.returncode == 0, result.stderr
    result = personalize("wallpaper-output", "DP-2", right)
    assert result.returncode == 0, result.stderr
    saved = json.loads(stored.read_text())
    # Le fond commun et l'ajustement restent ; la couleur unie laisse la place.
    assert saved == {"default": common, "outputs": {"HDMI-1": left, "DP-2": right}, "fit": "fit"}, saved
    # Nom d'écran ou fichier refusés : rien ne change.
    for args in (("../x", left), ("HDMI 1", left), ("HDMI-1", str(root / "notes.txt")), ("HDMI-1", str(root / "absent.png"))):
        assert personalize("wallpaper-output", *args).returncode == 1, args
    assert json.loads(stored.read_text()) == saved

    # Bureau de Winlux : chaque écran son fond, les autres le fond commun.
    shell = functions("winlux-desktop-shell.py", ["read_json", "wallpaper_for"], WALLPAPERS=stored,
                      xfce_desktop_values=lambda: {}, default_wallpaper=lambda height: None)
    assert shell["wallpaper_for"]("HDMI-1", 1080) == left
    assert shell["wallpaper_for"]("DP-2", 1080) == right
    assert shell["wallpaper_for"]("eDP-1", 1080) == common
    # « Tous les écrans » : le fond commun seul, outputs vidé (#1285).
    text = (HERE / "winlux-personalize.py").read_text(encoding="utf-8")
    block = text.split('elif kind=="wallpaper":', 1)[1].split("elif kind in TASKBAR_KINDS", 1)[0]
    assert '"outputs":{}' in block

# Paramètres : écrans du statut, et menu des vignettes à plusieurs écrans.
pages = functions("winlux-settings-pages.py", ["connected_screens"])
status = {"display_count": "2", "display_1_name": "eDP-1", "display_2_name": "HDMI-1"}
assert pages["connected_screens"](status) == ["eDP-1", "HDMI-1"]
assert pages["connected_screens"]({"display_count": "1", "display_1_name": "Virtual-1"}) == ["Virtual-1"]
assert pages["connected_screens"]({}) == [] and pages["connected_screens"]({"display_count": "x"}) == []
assert pages["connected_screens"]({"display_count": "1", "display_1_name": "a b"}) == []
settings = (HERE / "winlux-settings-pages.py").read_text(encoding="utf-8")
menu = settings.split("def wallpaper_menu(", 1)[1].split("\n    def ", 1)[0]
assert '"wallpaper-output", name, str(path)' in menu and '_t("Définir pour tous les écrans")' in menu
assert "if len(screens) > 1:" in settings and '"popup-menu"' in settings
for label, english in (("Définir pour tous les écrans", "Set for all screens"), ("Définir pour l’écran {n}", "Set for screen {n}")):
    assert f'    "{label}": ("{english}",' in settings, label
print("fond par écran : wallpaper.json outputs, bureau et Paramètres — ok")
