#!/usr/bin/python3
"""Couleur d'accentuation (#1295) : sur Démarrer et la barre des tâches
(« accent-surfaces »), et tirée du fond (« accent-auto »). Contrastes vérifiés
pour toutes les couleurs, sans ouvrir de fenêtre."""
import ast
import colorsys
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
    wanted = [node for node in tree.body
              if (isinstance(node, ast.FunctionDef) and node.name in names)
              or (isinstance(node, ast.Assign) and any(getattr(t, "id", "") in names for t in node.targets))]
    assert len(wanted) == len(names), (script, names, [getattr(n, "name", "") for n in wanted])
    module = ast.Module(body=wanted, type_ignores=[])
    ast.fix_missing_locations(module)
    space.update(json=json, os=os, re=re, Path=Path)
    exec(compile(module, script, "exec"), space)
    return space


def contrast(a, b, lum):
    x, y = sorted((lum(a), lum(b)), reverse=True)
    return (x + 0.05) / (y + 0.05)


# Couleurs à essayer : les huit de la page, les primaires, le blanc, le noir.
pages_text = (HERE / "winlux-settings-pages.py").read_text(encoding="utf-8")
accents = re.findall(r'"(#[0-9a-f]{6})"', pages_text.split("\nACCENTS = ", 1)[1].split(")", 1)[0])
assert len(accents) >= 6, accents
accents += ["#ff0000", "#00ff00", "#0000ff", "#ffff00", "#00ffff", "#ff00ff", "#ffffff", "#000000", "#808080"]

# ── Barre des tâches ───────────────────────────────────────────────────────
bar = functions("winlux-taskbar.py", ["mix", "luminance", "accent_surface", "palette"])
lum = bar["luminance"]
assert bar["palette"](True, "#6a3df0")["bar"] == "#1c1a26" and bar["palette"](False, "#6a3df0")["bar"] == "#f3f0f9"
for accent in accents:
    colors = bar["palette"](False, accent, True)
    assert colors["fg"] == "#ffffff" and contrast(colors["fg"], colors["bar"], lum) >= 7, (accent, colors["bar"])
    assert bar["palette"](True, accent, True) == colors  # même teinte en thème clair ou sombre
taskbar = (HERE / "winlux-taskbar.py").read_text(encoding="utf-8")
assert 'values["ACCENT_SURFACES"] = appearance.get("accent-surfaces") == "on"' in taskbar
assert taskbar.count('prefs.get("ACCENT_SURFACES", False)') == 2

# ── Menu Démarrer ──────────────────────────────────────────────────────────
with tempfile.TemporaryDirectory() as folder:
    appearance = Path(folder) / "appearance.json"
    menu = functions("winlux-start-menu.py", ["PALETTES", "_mix", "_luminance", "accent_palette", "menu_palette"],
                     APPEARANCE=appearance)
    mlum = menu["_luminance"]
    assert menu["menu_palette"](True) == menu["PALETTES"]["dark"]  # sans réglage
    appearance.write_text(json.dumps({"accent": "#6a3df0", "accent-surfaces": "off"}))
    assert menu["menu_palette"](False) == menu["PALETTES"]["light"]
    appearance.write_text(json.dumps({"accent": "#6A3DF0", "accent-surfaces": "on"}))
    assert menu["menu_palette"](False) == menu["accent_palette"]("#6a3df0")
    for accent in accents:
        colors = menu["accent_palette"](accent)
        for surface in ("bg", "side", "footer", "field", "hover", "card", "card_hover", "chip"):
            assert contrast(colors["fg"], colors[surface], mlum) >= 4.5, (accent, surface)
        for surface in ("bg", "side", "card"):
            assert contrast(colors["dim"], colors[surface], mlum) >= 4.5, (accent, surface)
            assert contrast(colors["accent"], colors[surface], mlum) >= 4.5 or surface != "bg", (accent, surface)
        assert contrast(colors["accent"], colors["bg"], mlum) >= 4.5, accent
        assert contrast(colors["on_accent"], colors["accent"], mlum) >= 4.5, accent
        assert set(colors) == set(menu["PALETTES"]["dark"])
start = (HERE / "winlux-start-menu.py").read_text(encoding="utf-8")
assert "self.apply_theme()\n        self.window.show_all()" in start

# ── Accent tiré du fond ────────────────────────────────────────────────────
personalize = functions("winlux-personalize.py", ["dominant_color", "usable_accent"])
dominant = personalize["dominant_color"]
# Gris, noir et blanc ne comptent pas ; la teinte vive l'emporte.
assert dominant([(128, 128, 128)] * 50 + [(0, 0, 0)] * 50 + [(255, 255, 255)] * 50) is None
assert dominant([(30, 30, 30)] * 80 + [(200, 40, 40)] * 20) == "#c82828"
assert dominant([(40, 80, 200)] * 30 + [(200, 60, 40)] * 10) == "#2850c8"
for color in ("#101010", "#fefefe", "#c82828", "#2850c8", "#8090a0"):
    r, g, b = (int(personalize["usable_accent"](color)[i:i + 2], 16) / 255 for i in (1, 3, 5))
    _h, sat, value = colorsys.rgb_to_hsv(r, g, b)
    assert sat >= 0.44 and 0.54 <= value <= 0.91, (color, sat, value)

with tempfile.TemporaryDirectory() as folder:
    root = Path(folder).resolve()
    home = root / "home"
    (home / ".config/winlux").mkdir(parents=True)
    red = GdkPixbuf.Pixbuf.new(GdkPixbuf.Colorspace.RGB, False, 8, 64, 36)
    red.fill(0xC02020FF)
    red.savev(str(root / "rouge.png"), "png", [], [])
    (home / ".config/winlux/wallpaper.json").write_text(json.dumps({"default": str(root / "rouge.png")}))
    # Comme test-personalize-wallpaper-json.py : winlux-xsettings en témoin,
    # ni winlux-control, ni openbox, ni xfconf-query.
    tools = root / "bin"
    tools.mkdir()
    (tools / "winlux-xsettings").write_text("#!/bin/sh\nexit 0\n")
    (tools / "winlux-xsettings").chmod(0o755)
    env = dict(os.environ, HOME=str(home), LANG="C.UTF-8", LC_ALL="C.UTF-8", PATH=str(tools),
               WINLUX_PERSONALIZE_NO_SYSTEM="1")
    env.pop("XDG_CONFIG_HOME", None)
    env.pop("DISPLAY", None)

    def run(*args):
        result = subprocess.run([sys.executable, "-I", str(HERE / "winlux-personalize.py"), *args], env=env,
                                capture_output=True, text=True, timeout=60)
        assert result.returncode == 0, (args, result.stderr)
        return json.loads((home / ".config/winlux/appearance.json").read_text())

    state = run("accent-auto", "on")
    assert state["accent-auto"] == "on" and state["accent"] != "#6a3df0", state
    r, g, b = (int(state["accent"][i:i + 2], 16) for i in (1, 3, 5))
    assert r > g + 60 and r > b + 60, state["accent"]  # rouge, comme le fond
    # Un accent choisi à la main arrête l'accent automatique.
    state = run("accent", "#2050c0")
    assert state["accent"] == "#2050c0" and state["accent-auto"] == "off"
    # « refresh » sans accent automatique : rien ne change.
    assert run("accent-auto", "refresh")["accent"] == "#2050c0"
    state = run("accent-surfaces", "on")
    assert state["accent-surfaces"] == "on"
    assert subprocess.run([sys.executable, "-I", str(HERE / "winlux-personalize.py"), "accent-surfaces", "peut-être"],
                          env=env, capture_output=True, timeout=60).returncode == 1

personalize_text = (HERE / "winlux-personalize.py").read_text(encoding="utf-8")
block = personalize_text.split('elif kind=="wallpaper":', 1)[1].split("elif kind in TASKBAR_KINDS", 1)[0]
assert 'state.get("accent-auto")=="on"' in block and "accent_from_picture(value)" in block
assert 'personalize("accent-auto", "refresh")' in (HERE / "winlux-ambiance.py").read_text(encoding="utf-8")
for label in ("Choisir automatiquement une couleur d’accentuation d’après mon arrière-plan",
              "Afficher la couleur d’accentuation sur Démarrer et la barre des tâches"):
    assert f'    "{label}": (' in pages_text and f'_t("{label}")' in pages_text, label
print("accent sur Démarrer et la barre, accent tiré du fond — ok")
