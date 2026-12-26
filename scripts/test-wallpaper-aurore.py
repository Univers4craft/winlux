#!/usr/bin/python3
"""Fond « Winlux Aurore » (#596) : six images livrées, bonnes définitions,
choix de la définition selon l'écran par le bureau de Winlux."""
import ast
from pathlib import Path
import struct
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parent.parent
WALL = ROOT / "assets" / "wallpapers"
failures = []


def check(ok, message):
    if not ok:
        failures.append(message)


for name in ("winlux-prisme-aurore", "winlux-prisme-aurore-clair"):
    for (w, h), suffix in (((1920, 1080), ""), ((2560, 1440), "-2560x1440"), ((3840, 2160), "-3840x2160")):
        path = WALL / f"{name}{suffix}.png"
        check(path.is_file(), f"{path.name} manquant")
        if path.is_file():
            head = path.read_bytes()[:24]
            size = struct.unpack(">II", head[16:24]) if head[:8] == b"\x89PNG\r\n\x1a\n" else None
            check(size == (w, h), f"{path.name} : {size} au lieu de {(w, h)}")

# Définition choisie selon l'écran par le bureau de Winlux (default_wallpaper,
# #799 : plus de valeurs xfconf posées par les sessions), essayée sur un faux
# dossier : 4K, 1440p, 1080p, définition absente, écran de hauteur inconnue.
source = (ROOT / "scripts/winlux-desktop-shell.py").read_text()
tree = ast.parse(source)
function = next((node for node in tree.body if isinstance(node, ast.FunctionDef) and node.name == "default_wallpaper"), None)
check(function is not None, "winlux-desktop-shell.py : default_wallpaper absente")
if function is not None:
    with tempfile.TemporaryDirectory() as folder:
        share = Path(folder)
        (share / "wallpapers").mkdir()
        scope = {"Path": Path, "SHARE": share}
        exec(compile(ast.Module([function], []), "winlux-desktop-shell", "exec"), scope)
        base = share / "wallpapers/winlux-prisme-aurore"
        for suffix in ("", "-3840x2160"):
            Path(f"{base}{suffix}.png").write_bytes(b"png")
        for height, expected in ((2160, "-3840x2160"), (1440, ""), (1080, ""), (0, "")):
            out = scope["default_wallpaper"](height)
            check(out == f"{base}{expected}.png", f"hauteur {height!r} → {out}")
        Path(f"{base}-2560x1440.png").write_bytes(b"png")
        out = scope["default_wallpaper"](1440)
        check(out == f"{base}-2560x1440.png", f"1440p non choisi ({out})")

if failures:
    print("ÉCHEC :\n  " + "\n  ".join(failures), file=sys.stderr)
    sys.exit(1)
print("fond Aurore : OK")
