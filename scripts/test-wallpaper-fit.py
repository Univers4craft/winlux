#!/usr/bin/python3
"""Ajustement du fond d'écran (#1292) : Remplir, Ajuster, Étirer, Mosaïque,
Centrer. Le choix est gardé dans wallpaper.json (« fit ») et le bureau de
Winlux compose l'écran en conséquence. Aucune fenêtre n'est ouverte."""
import ast
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import tempfile

import gi
gi.require_version("GdkPixbuf", "2.0")
from gi.repository import GdkPixbuf, GLib

HERE = Path(__file__).resolve().parent
SHELL = HERE / "winlux-desktop-shell.py"
PERSONALIZE = HERE / "winlux-personalize.py"
SETTINGS = HERE / "winlux-settings-pages.py"

# ── Bureau : géométrie et composition, prises dans le script lui-même ──────
tree = ast.parse(SHELL.read_text(encoding="utf-8"))
wanted = []
for node in tree.body:
    if isinstance(node, ast.FunctionDef) and node.name == "fit_geometry":
        wanted.append(node)
    elif isinstance(node, ast.Assign) and any(getattr(t, "id", "") in ("BACKDROP", "WALLPAPER_FITS") for t in node.targets):
        wanted.append(node)
    elif isinstance(node, ast.ClassDef):
        for item in node.body:
            if isinstance(item, ast.FunctionDef) and item.name == "zoomed":
                zoomed = item
assert len(wanted) == 3, "fit_geometry, BACKDROP et WALLPAPER_FITS attendus"
module = ast.Module(body=wanted + [zoomed], type_ignores=[])
ast.fix_missing_locations(module)
space = {"math": math, "GdkPixbuf": GdkPixbuf, "GLib": GLib, "sys": sys, "release_memory": lambda: None}
exec(compile(module, str(SHELL), "exec"), space)
fit_geometry = space["fit_geometry"]
assert space["WALLPAPER_FITS"] == ("fill", "fit", "stretch", "tile", "center")

# Image 200 × 100 sur un écran 400 × 400.
assert fit_geometry("fill", 200, 100, 400, 400) == (800, 400, -200, 0)
assert fit_geometry("fit", 200, 100, 400, 400) == (400, 200, 0, 100)
assert fit_geometry("stretch", 200, 100, 400, 400) == (400, 400, 0, 0)
assert fit_geometry("center", 200, 100, 400, 400) == (200, 100, 100, 150)
assert fit_geometry("tile", 200, 100, 400, 400) == (200, 100, 0, 0)
# Portrait sur un écran large : « fit » garde toute la hauteur.
assert fit_geometry("fit", 1000, 2000, 1920, 1080) == (540, 1080, 690, 0)
# Image géante : jamais décodée à sa taille, montrée entière.
assert fit_geometry("center", 20000, 20000, 1920, 1080) == fit_geometry("fit", 20000, 20000, 1920, 1080)


def pixel(pixbuf, x, y):
    data = pixbuf.get_pixels()
    offset = y * pixbuf.get_rowstride() + x * pixbuf.get_n_channels()
    return tuple(data[offset:offset + 3])


with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    # Image 4 × 2 : moitié gauche rouge, moitié droite bleue.
    source = GdkPixbuf.Pixbuf.new(GdkPixbuf.Colorspace.RGB, False, 8, 4, 2)
    source.fill(0xFF0000FF)
    source.new_subpixbuf(2, 0, 2, 2).fill(0x0000FFFF)
    image = root / "image.png"
    source.savev(str(image), "png", [], [])

    class Window:
        scaled = None
        wallpaper = str(image)

    def screen(fit, width=8, height=8):
        window = Window()
        window.fit = fit
        result = space["zoomed"](window, width, height)
        assert result is not None and (result.get_width(), result.get_height()) == (width, height), fit
        return result

    red, blue, backdrop = (255, 0, 0), (0, 0, 255), (0x14, 0x12, 0x1F)
    # Remplir : l'écran carré est couvert, l'image coupée sur les côtés.
    filled = screen("fill")
    assert pixel(filled, 0, 0) == red and pixel(filled, 7, 7) == blue
    # Ajuster : toute l'image, bandes en haut et en bas.
    fitted = screen("fit")
    assert pixel(fitted, 0, 0) == backdrop and pixel(fitted, 0, 7) == backdrop
    assert pixel(fitted, 0, 4) == red and pixel(fitted, 7, 4) == blue
    # Étirer : tout l'écran, déformé.
    stretched = screen("stretch")
    assert pixel(stretched, 0, 0) == red and pixel(stretched, 7, 0) == blue and pixel(stretched, 0, 7) == red
    # Centrer : l'image à sa taille au milieu, le reste en fond uni.
    centred = screen("center")
    assert pixel(centred, 0, 0) == backdrop and pixel(centred, 2, 3) == red and pixel(centred, 5, 4) == blue
    assert pixel(centred, 2, 2) == backdrop
    # Mosaïque : l'image répétée à partir du coin, écran non multiple compris.
    tiled = screen("tile", 10, 5)
    assert [pixel(tiled, x, 0) for x in (0, 2, 4, 6, 8)] == [red, blue, red, blue, red]
    assert pixel(tiled, 6, 4) == blue and pixel(tiled, 9, 4) == red and pixel(tiled, 0, 4) == red

    # ── winlux-personalize wallpaper-fit : seule la clé « fit » change ─────
    config = root / "home/.config/winlux"
    config.mkdir(parents=True)
    stored = config / "wallpaper.json"
    stored.write_text(json.dumps({"default": str(image), "outputs": {"HDMI-1": str(image)}}))
    env = dict(os.environ, HOME=str(root / "home"), LANG="C.UTF-8", LC_ALL="C.UTF-8")

    def personalize(*args):
        return subprocess.run([sys.executable, "-I", str(PERSONALIZE), *args], env=env,
                              capture_output=True, text=True, timeout=30)

    result = personalize("wallpaper-fit", "tile")
    assert result.returncode == 0, result.stderr
    assert json.loads(stored.read_text()) == {"default": str(image), "outputs": {"HDMI-1": str(image)}, "fit": "tile"}
    result = personalize("wallpaper-fit", "zoom")
    assert result.returncode == 1 and json.loads(stored.read_text())["fit"] == "tile"
    # Changer d'image garde l'ajustement : vérifié dans le code d'écriture.
    text = PERSONALIZE.read_text(encoding="utf-8")
    assert 'fit=read_wallpapers(wallpapers).get("fit")' in text and 'stored["fit"]=fit' in text

# ── Paramètres : la liste existe, traduite, et lit wallpaper.json ──────────
settings = SETTINGS.read_text(encoding="utf-8")
assert '"wallpaper-fit"' in settings and "wallpaper_fit()" in settings
for label in ("Ajustement de l’image", "Remplir", "Ajuster", "Étirer", "Mosaïque", "Centrer"):
    assert f'    "{label}": (' in settings, label
assert '"Choose a fit for your desktop image"' in settings
print("ajustement du fond : 5 modes, wallpaper.json et Paramètres — ok")
