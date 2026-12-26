#!/usr/bin/python3
"""Écrans : le runtime seul décide de la disposition au branchement (#475).

Depuis l'étape 2 de la sortie d'XFCE (#799), les sessions servent les
réglages XSETTINGS par xsettingsd, qui ne touche pas aux écrans. xfsettingsd,
dont le greffon d'écrans se disputait la disposition avec le runtime, n'est
plus lancé par aucune des deux sessions.
"""
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCRIPTS = ("scripts/winlux-user-session.sh", "scripts/winlux-native-session.sh")
failures = []

for name in SCRIPTS:
    code = "\n".join(line for line in (ROOT / name).read_text().splitlines() if not line.lstrip().startswith("#"))
    if "xfsettingsd" in code:
        failures.append(f"{name} : xfsettingsd est encore lancé")
    if "/usr/bin/xsettingsd" not in code:
        failures.append(f"{name} : xsettingsd n'est pas lancé")

if failures:
    print("\n".join("ÉCHEC " + f for f in failures))
    raise SystemExit(1)
print("ok : aucune session ne lance xfsettingsd, seul le runtime gère les écrans (#475)")
