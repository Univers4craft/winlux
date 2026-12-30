#!/usr/bin/env python3
"""Forgejo #1319 : sur un PC sans carte Wi-Fi, la page Réseau de
l'installateur ne montre ni liste de réseaux, ni mot de passe, ni « Se
connecter » ; une phrase dit qu'il n'y a pas de Wi-Fi. Sans GTK : la
détection est essayée sur de faux /sys, le reste est lu dans la source."""
import ast
import os
import pathlib
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
source = (ROOT / "scripts/winlux-installer.py").read_text(encoding="utf-8")
tree = ast.parse(source)
errors = []

body = [n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name == "wifi_hardware_present"]
assert body, "wifi_hardware_present introuvable"
ns = {"os": os}
exec(compile(ast.Module(body=body, type_ignores=[]), "installer", "exec"), ns)
present = ns["wifi_hardware_present"]

with tempfile.TemporaryDirectory() as d:
    root = pathlib.Path(d)
    (root / "class/net/lo").mkdir(parents=True)
    (root / "class/net/enp0s1").mkdir()
    if present(str(root)):
        errors.append("câble seul : Wi-Fi détecté à tort")
    (root / "class/ieee80211").mkdir()
    if present(str(root)):
        errors.append("/sys/class/ieee80211 vide : Wi-Fi détecté à tort")
    (root / "class/net/wlp2s0/wireless").mkdir(parents=True)
    if not present(str(root)):
        errors.append("interface avec « wireless » : Wi-Fi non détecté")
    (root / "class/net/wlp2s0/wireless").rmdir()
    (root / "class/ieee80211/phy0").mkdir()
    if not present(str(root)):
        errors.append("phy0 dans /sys/class/ieee80211 : Wi-Fi non détecté")
    if present(str(root / "absent")):
        errors.append("aucun /sys/class/net : Wi-Fi détecté à tort")

translations = next(n for n in tree.body if isinstance(n, ast.Assign) and getattr(n.targets[0], "id", "") == "TRANSLATIONS")
table = ast.literal_eval(translations.value)
for lang, strings in table.items():
    for key in ("network_no_wifi", "network_refresh"):
        if not strings.get(key):
            errors.append(f"{lang} : « {key} » manquant")

start = source.index("    def build_network_page(self):")
page = source[start:source.index("\n    def ", start + 10)]
if "wifi_hardware_present()" not in page or "if not self.has_wifi:" not in page:
    errors.append("build_network_page ne tient pas compte de l'absence de Wi-Fi")
for widget in ("scroll", "connect_row"):
    if widget not in page[page.index("if not self.has_wifi:"):]:
        errors.append(f"{widget} n'est pas masqué sans Wi-Fi")
if "scan_wifi() if has_wifi else []" not in source:
    errors.append("le balayage Wi-Fi tourne encore sans carte Wi-Fi")

for e in errors:
    print("ÉCHEC :", e)
print("installateur sans Wi-Fi (#1319) :", "OK" if not errors else f"{len(errors)} erreur(s)")
sys.exit(1 if errors else 0)
