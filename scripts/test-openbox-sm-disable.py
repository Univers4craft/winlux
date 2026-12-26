#!/usr/bin/python3
"""Les tests qui lancent openbox sous Xvfb le lancent avec --sm-disable (#1145).

Sans lui, openbox s'inscrit auprès du gestionnaire de session de l'ordinateur
qui lance les tests (SESSION_MANAGER, DESKTOP_AUTOSTART_ID hérités) ; à sa
sortie, ce gestionnaire croit mort le programme qui a lancé les tests, lui
envoie SIGTERM et ne le relance pas. Hors ligne, sans affichage."""
from pathlib import Path
import re
import sys

scripts = Path(__file__).resolve().parent
# Un lancement d'openbox : liste d'arguments ("openbox", …) ou commande shell.
# Aussi un appel d'aide comme start("openbox", …).
launch = re.compile(r'[\[(]\s*"openbox"\s*[,\]]|(?:^|[;&(]\s*|")openbox(?:\s+[^\s"]*)*\s*(?:&|>)', re.M)
bad = []
for path in sorted(scripts.glob("test-*")):
    if path.name == Path(__file__).name or path.suffix not in (".py", ".sh"):
        continue
    for number, line in enumerate(path.read_text(errors="replace").splitlines(), 1):
        # Une liste d'outils à chercher (shutil.which) ne lance rien.
        if line.lstrip().startswith("#") or "which(" in line or not launch.search(line):
            continue
        if "--sm-disable" not in line:
            bad.append(f"{path.name}:{number}: {line.strip()[:120]}")
if bad:
    print("ÉCHEC : openbox lancé sans --sm-disable (#1145) :\n  " + "\n  ".join(bad), file=sys.stderr)
    sys.exit(1)
print("openbox des tests : --sm-disable partout (#1145) : OK")
