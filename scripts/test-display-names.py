#!/usr/bin/python3
"""Forgejo #197 : Paramètres › Écran nomme les écrans en clair (« Écran 1 ·
écran intégré », « Écran 2 · DELL U2419H »), le connecteur (Virtual-2,
HDMI-1) n'étant plus qu'un détail. Le modèle vient de l'EDID que le noyau
publie dans /sys/class/drm/<carte>-<connecteur>/edid (lisible par tous).
Fonctions essayées sur un faux /sys, sans GTK à l'écran."""
import os
from pathlib import Path
import runpy
import sys
import tempfile

HERE = Path(__file__).resolve().parent
errors = []
os.environ["WINLUX_LANG"] = "fr"
pages = runpy.run_path(str(HERE / "winlux-settings-pages.py"), run_name="display_names_test")


def edid(maker, name=None):
    data = bytearray(128)
    data[:8] = b"\x00\xff\xff\xff\xff\xff\xff\x00"
    code = sum((ord(c) - 64) << shift for c, shift in zip(maker, (10, 5, 0)))
    data[8], data[9] = code >> 8, code & 0xFF
    if name:
        data[72:77] = b"\x00\x00\x00\xfc\x00"
        data[77:90] = (name.encode() + b"\n").ljust(13, b" ")
    return bytes(data)


check = lambda cond, label: cond or errors.append(label)  # noqa: E731
check(pages["edid_monitor_name"](edid("DEL", "DELL U2419H")) == "DELL U2419H", "nom du modèle (descripteur 0xFC)")
check(pages["edid_monitor_name"](edid("RHT")) == "RHT", "sans nom : code du fabricant")
check(pages["edid_monitor_name"](b"\x00" * 128) == "", "EDID illisible : rien")
check(pages["drm_connector_name"]("card0-HDMI-A-1") == "HDMI-1", "card0-HDMI-A-1 → HDMI-1")
check(pages["drm_connector_name"]("card1-eDP-1") == "eDP-1", "card1-eDP-1 → eDP-1")
check(pages["drm_connector_name"]("card0-Virtual-2") == "Virtual-2", "card0-Virtual-2 → Virtual-2")

with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    for entry, data in (("card0-eDP-1", edid("BOE", "NV156FHM")), ("card0-HDMI-A-1", edid("DEL", "DELL U2419H")),
                        ("card0-DP-1", b"")):
        (root / entry).mkdir()
        (root / entry / "edid").write_bytes(data)
    (root / "card0").mkdir()
    models = pages["display_models"](str(root))
    check(models == {"eDP-1": "NV156FHM", "HDMI-1": "DELL U2419H"}, f"modèles lus dans /sys : {models}")
    check(pages["display_models"](str(root / "absent")) == {}, "/sys absent : aucun modèle")

label = pages["screen_label"]
check(label(1, "eDP-1", True, "NV156FHM") == "Écran 1 · écran intégré · NV156FHM", label(1, "eDP-1", True, "NV156FHM"))
check(label(2, "Virtual-2", False) == "Écran 2", label(2, "Virtual-2", False))
check("Virtual" not in label(2, "Virtual-2", False), "le connecteur n'est pas dans le nom affiché")

source = (HERE / "winlux-settings-pages.py").read_text()
part = source[source.index("    def sections_screens(self):"):source.index("    DISPLAY_KEEP_SECONDS")]
check('format(name=labels[name])' in part, "« Afficher seulement sur » utilise le nom en clair")
check('[(name, labels[name]) for name in names if name]' in part, "« Écran principal » propose les noms en clair")
check('_t("Connecteur {name}")' in part, "le connecteur reste en détail sous chaque écran")

for e in errors:
    print("ÉCHEC :", e)
print("noms des écrans (#197) :", "OK" if not errors else f"{len(errors)} erreur(s)")
sys.exit(1 if errors else 0)
