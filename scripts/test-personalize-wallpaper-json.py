#!/usr/bin/python3
"""Forgejo #1272 : le fond choisi va dans ~/.config/winlux/wallpaper.json,
lu par le bureau natif (winlux-desktop-shell) et l'écran de verrouillage,
même sans xfconf-query (XFCE retiré, #799)."""
import json
import os
from pathlib import Path
import runpy
import tempfile
from unittest.mock import patch

import gi
gi.require_version("GdkPixbuf", "2.0")
from gi.repository import GdkPixbuf  # noqa: E402

HERE = Path(__file__).resolve().parent

with tempfile.TemporaryDirectory() as directory:
    home = Path(directory) / "home"
    empty_path = Path(directory) / "bin"
    empty_path.mkdir()
    # winlux-xsettings fait partie de Winlux (le thème GTK suit le fond) : un
    # témoin qui ne fait rien. Pas de xfconf-query, d'openbox ni de winlux-control.
    stub = empty_path / "winlux-xsettings"
    stub.write_text("#!/bin/sh\nexit 0\n")
    stub.chmod(0o755)
    image = Path(directory) / "fond.png"
    pixbuf = GdkPixbuf.Pixbuf.new(GdkPixbuf.Colorspace.RGB, True, 8, 8, 8)
    pixbuf.fill(0x3355ccff)
    pixbuf.savev(str(image), "png", [], [])
    stored = home / ".config/winlux/wallpaper.json"
    stored.parent.mkdir(parents=True)
    # Fond par écran d'avant : le choix des Paramètres vaut pour tous les écrans.
    stored.write_text(json.dumps({"outputs": {"HDMI-1": "/ancien.png"}, "default": "/ancien.png"}))
    # PATH sans xfconf-query, winlux-control, openbox : système sans XFCE.
    # (/bin/sh reste joignable par son chemin pour le témoin.)
    with patch.dict(os.environ, {"HOME": str(home), "PATH": str(empty_path), "WINLUX_PERSONALIZE_NO_SYSTEM": "1"}):
        module = runpy.run_path(str(HERE / "winlux-personalize.py"), run_name="personalize_test")
        module["apply"]("wallpaper", str(image))
        saved = json.loads(stored.read_text())
        # Plus de fond par écran : le choix vaut pour tous les écrans.
        assert saved.get("default") == str(image) and not saved.get("outputs"), saved
        assert json.loads((home / ".config/winlux/appearance.json").read_text())["wallpaper"] == str(image)
        lock = runpy.run_path(str(HERE / "winlux-lock.py"), run_name="lock_test")
        assert lock["wallpaper_file"]() == str(image), lock["wallpaper_file"]()
        # Fichier disparu : l'écran de verrouillage ne garde pas un chemin mort.
        image.unlink()
        assert lock["wallpaper_file"]() != str(image)
print("OK: wallpaper.json written without xfconf and read by the lock screen (#1272)")
