#!/usr/bin/python3
"""Claviers : mêmes choix à l'installation, dans Paramètres et pour winlux-control (#480).

Un clavier proposé par l'installeur (suisse, canadien, brésilien…) doit se
retrouver dans Paramètres › Heure et langue et être accepté par
`winlux-control keyboard-<code>`, sinon le compte voit un autre clavier
sélectionné et ne peut plus revenir au sien.
"""
import ast
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
failures = []


def assigned(path, name):
    tree = ast.parse((ROOT / path).read_text())
    for node in tree.body:
        if isinstance(node, ast.Assign) and any(isinstance(t, ast.Name) and t.id == name for t in node.targets):
            return ast.literal_eval(node.value)
    raise SystemExit(f"ÉCHEC {name} absent de {path}")


installer = {code for code, _ in assigned("scripts/winlux-installer.py", "KEYBOARDS")}
settings = dict(assigned("scripts/winlux-settings-pages.py", "LAYOUTS"))
control_text = (ROOT / "scripts/winlux-control.sh").read_text()
line = re.search(r"^\s*(keyboard-[a-z]+(?:\|keyboard-[a-z]+)*)\)$", control_text, re.M)
control = {item[len("keyboard-"):] for item in line.group(1).split("|")} if line else set()

# Clavier réappliqué à l'ouverture de session, au démarrage de l'image et au
# branchement d'un clavier : les mêmes codes, sinon un clavier suisse revient
# en AZERTY au redémarrage.
for path in ("scripts/winlux-user-session.sh", "scripts/build-live-iso.sh", "scripts/winlux-input-watch.sh"):
    found = re.findall(r"(?:case \"\$keyboard_layout\" in |^\s+)((?:fr|us)(?:\|[a-z]{2})+)\)", (ROOT / path).read_text(), re.M)
    if not found:
        failures.append(f"{path} : liste des claviers réappliqués introuvable")
    for item in found:
        if set(item.split("|")) != control:
            failures.append(f"{path} : réapplique {sorted(set(item.split('|')))}, attendu {sorted(control)}")

missing = installer - set(settings)
if missing:
    failures.append(f"Paramètres ne propose pas {sorted(missing)}, offerts par l'installeur")
if set(settings) != control:
    failures.append(f"Paramètres {sorted(settings)} et winlux-control {sorted(control)} diffèrent")
for code in settings:
    if not re.fullmatch(r"[a-z]{2}", code):
        failures.append(f"code de clavier douteux : {code!r}")

# Chaque libellé de Paramètres est traduit (en, es, de).
pages = (ROOT / "scripts/winlux-settings-pages.py").read_text()
for label in settings.values():
    if not re.search(r'^\s*"' + re.escape(label) + r'": \(', pages, re.M):
        failures.append(f"libellé sans traduction : {label}")

if failures:
    print("\n".join("ÉCHEC " + f for f in failures))
    raise SystemExit(1)
print(f"ok : {len(settings)} claviers, mêmes codes dans l'installeur, Paramètres et winlux-control (#480)")
