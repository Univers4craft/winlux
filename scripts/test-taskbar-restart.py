#!/usr/bin/python3
"""Barre des tâches relancée si elle s'arrête (#244).

Depuis la sortie d'XFCE (#799), les deux sessions lancent la barre de Winlux
avec « winlux-taskbar --keep » : c'est elle qui se relance après un arrêt
(manque de mémoire, plantage), ce que scripts/test-taskbar.py vérifie en
la tuant. Ici : les sessions passent bien par --keep et ne lancent plus
xfce4-panel, ni sa boucle de surveillance d'avant.
"""
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
failures = []
for name in ("scripts/winlux-user-session.sh", "scripts/winlux-native-session.sh"):
    code = "\n".join(line for line in (ROOT / name).read_text().splitlines() if not line.lstrip().startswith("#"))
    if "/usr/bin/winlux-taskbar --keep" not in code:
        failures.append(f"{name} : la barre n'est pas lancée avec --keep")
    if "xfce4-panel" in code:
        failures.append(f"{name} : xfce4-panel est encore lancé ou surveillé")
keeper = (ROOT / "scripts/test-taskbar.py").read_text()
if '"--keep"' not in keeper:
    failures.append("scripts/test-taskbar.py ne vérifie plus la relance de la barre (--keep)")

if failures:
    print("\n".join("ÉCHEC " + f for f in failures))
    raise SystemExit(1)
print("OK: barre de Winlux relancée par --keep dans les deux sessions, plus de xfce4-panel (#244)")
