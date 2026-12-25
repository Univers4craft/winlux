#!/usr/bin/python3
"""Installeur : le libellé du clavier « ca » dit ce qui est appliqué (#501).

`XKBLAYOUT="ca"` sans variante est le clavier « French (Canada) » des règles
xkb (evdev.lst), pas le clavier canadien multilingue (variante `multix`).
Toutes les langues de l'installeur doivent le nommer ainsi.
"""
import ast
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
text = (ROOT / "scripts/winlux-installer.py").read_text()
failures = []

tree = ast.parse(text)
keyboards = next(ast.literal_eval(n.value) for n in tree.body
                 if isinstance(n, ast.Assign) and any(getattr(t, "id", "") == "KEYBOARDS" for t in n.targets))
labels = [dict(keyboards)["ca"]] + re.findall(r'"keyboard_name_ca": "([^"]+)"', text)
if len(labels) < 5:
    failures.append(f"libellés du clavier ca introuvables ({labels})")
for label in labels:
    if re.search(r"multiling|mehrsprach", label, re.I):
        failures.append(f"« {label} » annonce le clavier multilingue, ce n'est pas celui appliqué")
    if not re.search(r"Canad|Kanad", label):
        failures.append(f"« {label} » ne nomme pas le Canada")

# Le fichier xkb de la machine, s'il est là, confirme ce que « ca » désigne.
evdev = Path("/usr/share/X11/xkb/rules/evdev.lst")
if evdev.exists():
    line = re.search(r"^  ca\s+(.+)$", evdev.read_text(), re.M)
    if line and "French" not in line.group(1):
        failures.append(f"evdev.lst décrit « ca » comme {line.group(1)!r}")

if failures:
    print("\n".join("ÉCHEC " + f for f in failures))
    raise SystemExit(1)
print(f"ok : {len(labels)} libellés du clavier ca, tous « Français (Canada) » (#501)")
