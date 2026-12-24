#!/usr/bin/python3
"""Écrans : le runtime seul décide de la disposition au branchement (#475).

Les deux sessions (installée et native) coupent le greffon d'écrans
d'xfsettingsd avant de le lancer : pas de boîte au branchement, pas de profil
appliqué automatiquement, profil « Default » et profil actif oubliés. Le bloc
est exécuté avec un faux xfconf-query qui note ses appels.
"""
import os
import re
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCRIPTS = ("scripts/winlux-user-session.sh", "scripts/winlux-native-session.sh")
EXPECTED = [
    "-c displays -p /Notify -n -t int -s 0",
    "-c displays -p /AutoEnableProfiles -n -t bool -s false",
    "-c displays -p /Default -r -R",
    "-c displays -p /ActiveProfile -r",
]
failures = []

for name in SCRIPTS:
    text = (ROOT / name).read_text()
    match = re.search(r"^if test -x /usr/bin/xfconf-query; then\n(?:    /usr/bin/xfconf-query -c displays [^\n]*\n)+fi\n", text, re.M)
    if not match:
        failures.append(f"{name} : bloc displays absent")
        continue
    start = text.find("/usr/bin/xfsettingsd --daemon")
    if start < 0 or match.start() > start:
        failures.append(f"{name} : le greffon d'écrans doit être coupé avant le lancement d'xfsettingsd")
    with tempfile.TemporaryDirectory() as work:
        log = Path(work) / "calls"
        fake = Path(work) / "xfconf-query"
        fake.write_text('#!/bin/sh\nprintf "%s\\n" "$*" >> "$LOG"\n')
        fake.chmod(0o755)
        block = match.group(0).replace("/usr/bin/xfconf-query", str(fake))
        result = subprocess.run(["sh", "-eu", "-c", block], env={**os.environ, "LOG": str(log)},
                                capture_output=True, text=True)
        if result.returncode != 0:
            failures.append(f"{name} : le bloc échoue ({result.stderr.strip()})")
        calls = log.read_text().splitlines() if log.exists() else []
        if calls != EXPECTED:
            failures.append(f"{name} : appels {calls}, attendus {EXPECTED}")
        # Un xfconf-query en échec (xfconfd absent) ne doit pas arrêter la session.
        fake.write_text("#!/bin/sh\nexit 1\n")
        result = subprocess.run(["sh", "-eu", "-c", block], capture_output=True, text=True)
        if result.returncode != 0:
            failures.append(f"{name} : un xfconf-query en échec arrête la session")

if failures:
    print("\n".join("ÉCHEC " + f for f in failures))
    raise SystemExit(1)
print("ok : greffon d'écrans d'xfsettingsd coupé dans les deux sessions (#475)")
