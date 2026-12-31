#!/usr/bin/python3
"""Fond de couleur unie (#1293) : winlux-personalize wallpaper-color écrit
« color » dans wallpaper.json ; le bureau, l'écran de verrouillage et la page
Personnalisation le lisent ; une image ou le diaporama l'effacent. Aucune
fenêtre n'est ouverte."""
import ast
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent


def functions(script, names, **space):
    """Fonctions `names` du script, sans exécuter le reste (GTK, D-Bus…)."""
    tree = ast.parse((HERE / script).read_text(encoding="utf-8"))
    wanted = [node for node in tree.body
              if (isinstance(node, ast.FunctionDef) and node.name in names)
              or (isinstance(node, ast.Assign) and any(getattr(t, "id", "") in names for t in node.targets))]
    assert len(wanted) == len(names), (script, names)
    module = ast.Module(body=wanted, type_ignores=[])
    ast.fix_missing_locations(module)
    space.update(json=json, os=os, re=re, Path=Path)
    exec(compile(module, script, "exec"), space)
    return space


with tempfile.TemporaryDirectory() as folder:
    home = Path(folder) / "home"
    config = home / ".config/winlux"
    config.mkdir(parents=True)
    stored = config / "wallpaper.json"
    picture = "/usr/share/winlux/wallpapers/winlux-prisme-aurore.png"
    stored.write_text(json.dumps({"default": picture, "outputs": {}}))
    env = dict(os.environ, HOME=str(home), LANG="C.UTF-8", LC_ALL="C.UTF-8", PATH="/usr/bin:/bin")
    env.pop("XDG_CONFIG_HOME", None)

    def personalize(*args):
        return subprocess.run([sys.executable, "-I", str(HERE / "winlux-personalize.py"), *args], env=env,
                              capture_output=True, text=True, timeout=30)

    # Couleur posée : l'image reste sous « default » pour y revenir.
    result = personalize("wallpaper-color", "#1E1E2E")
    assert result.returncode == 0, result.stderr
    assert json.loads(stored.read_text()) == {"default": picture, "outputs": {}, "color": "#1e1e2e"}
    for bad in ("rouge", "#12345", "#1234567", "1e1e2e"):
        assert personalize("wallpaper-color", bad).returncode == 1, bad
    assert json.loads(stored.read_text())["color"] == "#1e1e2e"

    # Bureau de Winlux : (r, g, b) entre 0 et 1.
    shell = functions("winlux-desktop-shell.py", ["read_json", "wallpaper_color"], WALLPAPERS=stored)
    assert shell["wallpaper_color"]() == (0x1e / 255, 0x1e / 255, 0x2e / 255)
    # Écran de verrouillage : la même couleur.
    os.environ["HOME"] = str(home)
    lock = functions("winlux-lock.py", ["wallpaper_color"])
    assert lock["wallpaper_color"]() == "#1e1e2e"
    # Paramètres : la page montre « Couleur unie » et la couleur choisie.
    os.environ.pop("XDG_CONFIG_HOME", None)
    pages = functions("winlux-settings-pages.py", ["wallpaper_solid_color", "BACKGROUND_COLORS"], HOME=home)
    assert pages["wallpaper_solid_color"]() == "#1e1e2e"
    assert all(re.fullmatch(r"#[0-9a-f]{6}", c) for c in pages["BACKGROUND_COLORS"])

    # « none » revient à l'image.
    assert personalize("wallpaper-color", "none").returncode == 0
    assert json.loads(stored.read_text()) == {"default": picture, "outputs": {}}
    assert shell["wallpaper_color"]() is None and lock["wallpaper_color"]() is None
    assert pages["wallpaper_solid_color"]() is None
    # Couleur mal formée dans le fichier : ignorée partout.
    stored.write_text(json.dumps({"default": picture, "color": "red"}))
    assert shell["wallpaper_color"]() is None and lock["wallpaper_color"]() is None
    assert pages["wallpaper_solid_color"]() is None

# Une image choisie ou le diaporama effacent la couleur.
personalize_text = (HERE / "winlux-personalize.py").read_text(encoding="utf-8")
block = personalize_text.split('elif kind=="wallpaper":', 1)[1].split("elif kind in TASKBAR_KINDS", 1)[0]
assert '"color"' not in block, "une image choisie réécrit wallpaper.json sans couleur"
assert 'stored.pop("color", None)' in (HERE / "winlux-ambiance.py").read_text(encoding="utf-8")
# La page propose « Couleur unie » même sans winlux-ambiance.
settings = (HERE / "winlux-settings-pages.py").read_text(encoding="utf-8")
modes = settings.split("def wallpaper_modes(", 1)[1].split("def theme_files(", 1)[0]
assert '("color", _t("Couleur unie"))' in modes and "def solid_colors(" in modes
assert "        self.wallpaper_modes(box, tool, moods)\n" in settings
print("fond de couleur unie : wallpaper.json, bureau, verrouillage, Paramètres — ok")
