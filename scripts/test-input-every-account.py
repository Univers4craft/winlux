#!/usr/bin/python3
"""Clavier, pavé tactile et souris réappliqués à l'ouverture de CHAQUE
session, y compris un compte ouvert par « Changer d'utilisateur », qui a son
propre serveur X (#876)."""
from pathlib import Path
import re
import sys

HERE = Path(__file__).resolve().parent
failures = []


def check(condition, message):
    print(("OK    " if condition else "ÉCHEC ") + message)
    if not condition:
        failures.append(message)


def conditions(text, needle):
    """Conditions des « if » multi-lignes ouverts autour de la première ligne
    (non commentée) qui contient needle ; None si absente."""
    stack = []
    for line in text.splitlines():
        stripped = line.strip()
        if stripped.startswith("#"):
            continue
        if needle in line:
            return stack
        if re.match(r"^if .*; then$", stripped):
            stack.append(stripped)
        elif re.match(r"^fi\b", stripped) and stack:
            stack.pop()
    return None


text = (HERE / "winlux-user-session.sh").read_text(encoding="utf-8")
for needle, label in (("/usr/bin/winlux-mouse apply", "réglages de la souris"),
                      ("/usr/bin/winlux-touchpad apply", "réglages du pavé tactile"),
                      ('/usr/bin/setxkbmap "$keyboard_layout"', "disposition du clavier")):
    found = conditions(text, needle)
    check(found is not None, f"winlux-user-session applique : {label}")
    check(found is not None and not any("primary" in c for c in found),
          f"{label} : hors du bloc de la session principale ({found})")
scale = conditions(text, "/usr/bin/winlux-display session-scale")
check(scale is not None and any("primary" in c for c in scale),
      "l'échelle de l'interface reste propre à la session principale (inchangée)")

print("ÉCHECS : %d" % len(failures) if failures else "Clavier et souris dans chaque session : OK")
sys.exit(1 if failures else 0)
