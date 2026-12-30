#!/usr/bin/env python3
"""Forgejo #770 : barre de commandes de l'Explorateur. Le bouton
d'affichage porte le nom de la vue courante (« Détails » en vue Détails) ;
le bouton du volet de droite s'appelait lui aussi « Détails ». Il s'appelle
maintenant « Volet Détails » (Details pane, Panel de detalles,
Detailbereich), dans les quatre langues. Lecture de la source."""
import ast
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
source = (ROOT / "testexe/src/shell/explorer.rs").read_text(encoding="utf-8")
errors = []
match = re.search(r"fn details_label\(\) -> &'static \[u8\] \{\s*tr4\(&\[(.*?)\]\)", source, re.S)
if not match:
    errors.append("details_label introuvable")
else:
    labels = [ast.literal_eval(x.strip()).decode("cp1252") for x in match[1].split(",") if x.strip()]
    if labels != ["Volet Détails", "Details pane", "Panel de detalles", "Detailbereich"]:
        errors.append(f"libellés du volet : {labels}")
view = re.search(r"Item::View\(View::Details\) => tr4\(&\[(.*?)\]\)", source, re.S)
if view and match and view[1].split(",")[0].strip() == match[1].split(",")[0].strip():
    errors.append("le bouton du volet et la vue Détails portent le même nom")
if "text(g.hdc, g.f.caption, p.text, db.left + 34, db.top + 9, details_label());" not in source:
    errors.append("le bouton du volet n'affiche plus details_label()")

for e in errors:
    print("ÉCHEC :", e)
print("Explorateur, bouton « Volet Détails » (#770) :", "OK" if not errors else f"{len(errors)} erreur(s)")
sys.exit(1 if errors else 0)
