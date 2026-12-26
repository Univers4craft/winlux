#!/usr/bin/python3
"""Alignement de la barre propre à chaque compte (#32).

Le choix d'un compte (ALIGN de ~/.config/winlux/taskbar.conf) passe avant le
réglage système (TASKBAR_ALIGN de /etc/winlux/preferences.conf), qui ne sert
plus qu'aux comptes qui n'ont encore rien choisi. Chaque lecteur de
l'alignement suit cette règle, et Personnalisation ne perd pas ALIGN en
réécrivant le style ou la recherche."""
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent

with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    config = root / ".config"
    (config / "winlux").mkdir(parents=True)
    os.environ["XDG_CONFIG_HOME"] = str(config)
    os.environ["XDG_CACHE_HOME"] = str(root / "cache")
    os.environ["HOME"] = str(root)
    taskbar = config / "winlux/taskbar.conf"

    tray = runpy.run_path(str(HERE / "winlux-tray.py"), run_name="tray_test")
    run = runpy.run_path(str(HERE / "winlux-run.py"), run_name="run_test")
    menu = runpy.run_path(str(HERE / "winlux-start-menu.py"), run_name="menu_test")
    system = root / "preferences.conf"
    system.write_text("TASKBAR_ALIGN=left\n")
    os.environ["WINLUX_PREFERENCES"] = str(system)

    # Compte qui a choisi « Centré » alors que le système dit « À gauche ».
    taskbar.write_text("STYLE=classic\nSEARCH=box\nALIGN=center\n")
    assert tray["taskbar_alignment"]() == "center"
    assert run["_alignment"]() == "center"
    assert menu["taskbar_on_left"]() is False
    taskbar.write_text("STYLE=classic\nSEARCH=box\nALIGN=left\n")
    assert tray["taskbar_alignment"]() == "left" and run["_alignment"]() == "left"
    assert menu["taskbar_on_left"]() is True
    # Compte sans choix : le réglage système.
    taskbar.write_text("STYLE=classic\nSEARCH=box\n")
    assert menu["taskbar_on_left"]() is True
    system.write_text("TASKBAR_ALIGN=center\n")
    assert menu["taskbar_on_left"]() is False

    # Personnalisation réécrit STYLE et SEARCH sans perdre ALIGN.
    taskbar.write_text("STYLE=classic\nALIGN=center\nSEARCH=box\n")
    personalize = runpy.run_path(str(HERE / "winlux-personalize.py"), run_name="personalize_test")
    values = personalize["taskbar_preferences"]()
    values["SEARCH"] = "icon"
    personalize["save_taskbar_preferences"](values)
    lines = taskbar.read_text().splitlines()
    assert "ALIGN=center" in lines and "SEARCH=icon" in lines and "STYLE=classic" in lines, lines
    keys = [line.split("=", 1)[0] for line in lines]
    assert len(keys) == len(set(keys)), lines

print("alignement de la barre propre au compte : OK")
