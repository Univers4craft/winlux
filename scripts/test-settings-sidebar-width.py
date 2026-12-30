#!/usr/bin/python3
"""Forgejo #1312 : la colonne de gauche des Paramètres s'élargit pour ses
libellés. En allemand, « Datenschutz und Sicherheit » était coupé
(« Sicherhei ») : la colonne avait la largeur fixe des libellés français.
Chaque entrée de la colonne doit tenir en entier dans la partie visible.

À lancer sous xvfb-run."""
import os
import runpy
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
failures = []

if not os.environ.get("DISPLAY"):
    print("SKIP : pas d'affichage (lancer sous xvfb-run)")
    sys.exit(0)

for lang in ("de", "es", "en", "fr"):
    os.environ["WINLUX_LANG"] = lang
    os.environ["WINLUX_AMBIANCE_FAKE_SUPPORTED"] = "0"
    settings = runpy.run_path(str(HERE / "winlux-settings.py"), run_name=f"sidebar_width_{lang}")
    Gtk = settings["Gtk"]
    window = settings["Settings"]()
    deadline = time.time() + 1
    while time.time() < deadline:
        Gtk.main_iteration_do(False)
        time.sleep(0.02)
    viewport = window.nav.get_parent()
    visible = viewport.get_allocated_width()
    for row in window.nav.get_children():
        label = row.get_child()
        if not isinstance(label, Gtk.Label):
            continue
        _minimum, natural = label.get_preferred_width()
        offset = label.translate_coordinates(viewport, 0, 0)
        right = (offset[0] if offset else 0) + natural
        if right > visible + 1:
            failures.append(f"{lang} : « {label.get_text()} » coupé ({right} px pour {visible} px visibles)")
    window.destroy()

for f in failures:
    print("ÉCHEC :", f)
print("colonne des Paramètres (#1312) :", "OK" if not failures else f"{len(failures)} libellé(s) coupé(s)")
sys.exit(1 if failures else 0)
