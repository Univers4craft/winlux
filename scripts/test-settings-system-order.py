#!/usr/bin/python3
"""Paramètres > Système : sous-pages communes avec Windows 11 dans son ordre (#892).

Test VM du 21 décembre 2026 : Presse-papiers venait juste après Graphismes,
et Bureau à distance avant Récupération. Windows 11 (23H2, 24H2) finit la
liste Système par Récupération, Bureau à distance, Presse-papiers, À propos.
Sans écran : lecture de CATEGORIES dans winlux-settings.py.
"""
import ast
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
tree = ast.parse((HERE / "winlux-settings.py").read_text(encoding="utf-8"))
values = {}
for node in tree.body:
    if isinstance(node, ast.Assign) and len(node.targets) == 1 and isinstance(node.targets[0], ast.Name):
        if node.targets[0].id in ("PAGES", "CATEGORIES"):
            values[node.targets[0].id] = node.value


def text(node):
    # _t("…") → « … »
    return node.args[0].value if isinstance(node, ast.Call) else node.value


pages = [text(item) for item in values["PAGES"].elts]
system = next(item for item in values["CATEGORIES"].elts if text(item.elts[0]) == "Système")
order = [pages[number.value] for number in system.elts[1].elts]
print("Système :", ", ".join(order))
failures = []
# Ordre de Windows 11 pour les pages que Winlux partage avec lui.
windows = ["Écran", "Son", "Alimentation et batterie", "Récupération", "Bureau à distance", "Presse-papiers", "À propos"]
shared = [name for name in order if name in windows]
if shared != windows:
    failures.append(f"ordre des pages communes : {shared}, attendu {windows}")
if order[0] != "Écran" or order[-1] != "À propos":
    failures.append("Écran en premier, À propos en dernier")
for failure in failures:
    print("ÉCHEC :", failure)
if failures:
    sys.exit(1)
print("OK : Paramètres > Système, pages communes dans l’ordre attendu (#892)")
