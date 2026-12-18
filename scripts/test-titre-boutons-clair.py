#!/usr/bin/python3
"""Boutons Réduire, Agrandir et Fermer lisibles en mode clair comme en sombre (#103).

Le thème openbox du compte (winlux-personalize, openbox_themerc) peint la barre
de titre aux couleurs du mode ; les pictogrammes des boutons doivent garder
3:1 contre elle (WCAG, éléments graphiques), fenêtre active ou non.
"""
from pathlib import Path
import runpy

HERE = Path(__file__).resolve().parent
personalize = runpy.run_path(str(HERE / "winlux-personalize.py"), run_name="titre_boutons_test")
source = (HERE.parent / "integration/native/themes/Winlux/openbox-3/themerc").read_text()
failures = []


def luminance(color):
    channels = [int(color[i:i + 2], 16) / 255 for i in (1, 3, 5)]
    r, g, b = [c / 12.92 if c <= 0.03928 else ((c + 0.055) / 1.055) ** 2.4 for c in channels]
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def contrast(a, b):
    high, low = sorted((luminance(a), luminance(b)), reverse=True)
    return (high + 0.05) / (low + 0.05)


for dark in (True, False):
    theme = dict(line.split(": ", 1) for line in personalize["openbox_themerc"](source, dark, "#6a3df0").splitlines()
                 if ": " in line and not line.startswith("#"))
    mode = "sombre" if dark else "clair"
    for state in ("active", "inactive"):
        title = theme[f"window.{state}.title.bg.color"]
        image = theme[f"window.{state}.button.unpressed.image.color"]
        ratio = contrast(title, image)
        print(f"{mode:6} {state:8} {image} sur {title} : {ratio:.1f}:1")
        if ratio < 3:
            failures.append(f"mode {mode}, fenêtre {state} : boutons {image} sur {title} ({ratio:.1f}:1)")

if failures:
    raise SystemExit("Boutons de barre de titre peu lisibles :\n  " + "\n  ".join(failures))
print("OK: boutons de la barre de titre lisibles en clair et en sombre")
