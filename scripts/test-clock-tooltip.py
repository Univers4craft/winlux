#!/usr/bin/env python3
"""Forgejo #1313 : l'infobulle de l'horloge de la barre tient sur l'écran.
Sur une ligne, « miércoles, 23 de diciembre de 2026 » sortait par la droite
(l'horloge est au bord de l'écran). Elle tient maintenant sur deux lignes
courtes, le jour puis la date, dans les quatre langues de l'interface.
La date est fixée par un faux « date » : le mercredi 30 septembre 2026,
noms parmi les plus longs."""
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
LIMIT = 26
errors = []
expected = {"fr": ["mercredi", "30 septembre 2026"], "en": ["Wednesday", "September 30, 2026"],
            "es": ["miércoles", "30 de septiembre de 2026"], "de": ["Mittwoch", "30. September 2026"]}
with tempfile.TemporaryDirectory() as directory:
    stub = Path(directory) / "date"
    stub.write_text("#!/bin/sh\necho 17 05 30 09 2026 3 30 9 5 PM\n")
    stub.chmod(0o755)
    for lang, lines in expected.items():
        env = {**os.environ, "PATH": f"{directory}:{os.environ.get('PATH', '/usr/bin:/bin')}",
               "WINLUX_LANG": lang, "WINLUX_PANEL_THEME": "dark"}
        out = subprocess.run(["/bin/sh", str(HERE / "winlux-clock.sh")], env=env, capture_output=True, text=True).stdout
        match = re.search(r"<tool>(.*?)</tool>", out, re.S)
        tooltip = match[1].split("\n") if match else []
        if tooltip != lines:
            errors.append(f"{lang} : infobulle {tooltip!r}, attendu {lines!r}")
        for line in tooltip:
            if len(line) > LIMIT:
                errors.append(f"{lang} : ligne trop longue ({len(line)} > {LIMIT}) : {line!r}")

for e in errors:
    print("ÉCHEC :", e)
print("infobulle de l'horloge (#1313) :", "OK" if not errors else f"{len(errors)} erreur(s)")
sys.exit(1 if errors else 0)
