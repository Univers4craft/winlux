#!/usr/bin/python3
"""Bande des sous-titres et barre de dictée : le texte du bouton d'accent
(« Télécharger (environ 57 Mo) ») se lit dans les deux thèmes (#888).

Test VM du 21 décembre 2026 : en thème sombre, texte blanc sur l'accent
violet clair #b69cff, environ 2:1. Ici, sous xvfb, la vraie feuille de style
de winlux-speech est chargée et la couleur réellement calculée par GTK pour
l'étiquette du bouton est comparée à son fond : 4,5:1 au moins.
"""
import json
import os
from pathlib import Path
import runpy
import sys
import tempfile

HERE = Path(__file__).resolve().parent
failures = []


def check(condition, label):
    print(("OK   " if condition else "ÉCHEC ") + label)
    if not condition:
        failures.append(label)


def luminance(rgb):
    def channel(c):
        return c / 12.92 if c <= 0.03928 else ((c + 0.055) / 1.055) ** 2.4
    r, g, b = (channel(x) for x in rgb)
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def ratio(a, b):
    la, lb = sorted((luminance(a), luminance(b)), reverse=True)
    return (la + 0.05) / (lb + 0.05)


def hex_rgb(value):
    value = value.lstrip("#")
    return tuple(int(value[i:i + 2], 16) / 255 for i in (0, 2, 4))


for theme in ("dark", "light"):
    home = Path(tempfile.mkdtemp(prefix=f"winlux-speech-{theme}-"))
    (home / ".config/winlux").mkdir(parents=True)
    (home / ".config/winlux/appearance.json").write_text(json.dumps({"theme": theme}))
    os.environ["HOME"] = str(home)
    m = runpy.run_path(str(HERE / "winlux-speech.py"), run_name=f"speech_contrast_{theme}")
    colors = m["_palette"]()
    if not os.environ.get("DISPLAY"):
        print("DISPLAY manquant : lancer avec xvfb-run", file=sys.stderr)
        sys.exit(1)
    Gdk, GLib, Gtk, colors = m["_gtk"]()
    window = Gtk.Window()
    box = Gtk.Box()
    box.get_style_context().add_class("winlux-speech")
    button = Gtk.Button(label="Télécharger (environ 57 Mo)")
    button.get_style_context().add_class("accent")
    box.add(button)
    window.add(box)
    window.show_all()
    while Gtk.events_pending():
        Gtk.main_iteration_do(False)
    label = button.get_child()
    fg = label.get_style_context().get_color(Gtk.StateFlags.NORMAL)
    got = ratio((fg.red, fg.green, fg.blue), hex_rgb(colors["accent"]))
    check(got >= 4.5, f"thème {theme} : texte du bouton sur {colors['accent']} à {got:.2f}:1 (4,5:1 au moins)")
    window.destroy()

if failures:
    for failure in failures:
        print("ÉCHEC :", failure)
    sys.exit(1)
print("OK : bouton d'accent de la bande des sous-titres lisible dans les deux thèmes")
