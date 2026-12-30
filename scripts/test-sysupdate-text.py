#!/usr/bin/python3
"""Forgejo #1324 : Paramètres › Mises à jour accorde le nombre (« 1 mise à
jour disponible », « 18 mises à jour disponibles ») au lieu de « mise(s) »,
et la liste d'apt passe sous un volet replié, une ligne lisible par paquet."""
import os
from pathlib import Path
import runpy
import sys

HERE = Path(__file__).resolve().parent
errors = []


def load(lang):
    os.environ["WINLUX_LANG"] = lang
    return runpy.run_path(str(HERE / "winlux-settings-pages.py"), run_name="sysupdate_text_test")


fr = load("fr")
for count, expected in ((1, "1 mise à jour disponible"), (18, "18 mises à jour disponibles")):
    got = fr["updates_available_text"](count)
    if got != expected:
        errors.append(f"fr {count} : {got!r}, attendu {expected!r}")
en = load("en")
for count, expected in ((1, "1 update available"), (18, "18 updates available")):
    got = en["updates_available_text"](count)
    if got != expected:
        errors.append(f"en {count} : {got!r}, attendu {expected!r}")
line = fr["package_update_line"]("libfoo1 1.0-1 -> 1.0-2")
if line != "libfoo1 (1.0-1 → 1.0-2)":
    errors.append(f"ligne de paquet : {line!r}")
if fr["package_update_line"]("ligne inattendue ") != "ligne inattendue":
    errors.append("une ligne d'un autre format doit rester telle quelle")
source = (HERE / "winlux-settings-pages.py").read_text()
if "mise(s)" in source or "disponible(s)" in source:
    errors.append("winlux-settings-pages.py écrit encore « mise(s) » ou « disponible(s) »")
page = source[source.index("    def page_sysupdate(self):"):source.index("    # ── Son avancé ──")]
if "Gtk.Expander" not in page:
    errors.append("la liste des paquets n'est pas sous un volet replié")

for e in errors:
    print("ÉCHEC :", e)
print("texte des mises à jour (#1324) :", "OK" if not errors else f"{len(errors)} erreur(s)")
sys.exit(1 if errors else 0)
