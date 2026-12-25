#!/usr/bin/python3
"""La langue choisie dans Paramètres vaut pour tout le bureau (#479).

Le bloc de winlux-user-session.sh qui lit /etc/winlux/locale.conf est
exécuté avec un faux `locale -a` et un faux locale.conf : LANG, LANGUAGE et
LC_ALL de la session doivent suivre le choix enregistré.
"""
import os
import re
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
text = (ROOT / "scripts/winlux-user-session.sh").read_text()
match = re.search(r"^# Langue choisie dans Paramètres \(#479\).*?^    unset LC_ALL\nfi\n", text, re.M | re.S)
failures = []
if not match:
    raise SystemExit("ÉCHEC bloc de langue absent de winlux-user-session.sh")
if text.find("# Langue choisie dans Paramètres") > text.find('"$wm" --sm-disable'):
    failures.append("la langue doit être fixée avant le lancement du bureau")

LOCALES = "C.utf8\nde_DE.utf8\nen_GB.utf8\nen_US.utf8\nfr_FR.utf8\n"


def run(saved, env):
    with tempfile.TemporaryDirectory() as work:
        bin_dir = Path(work) / "bin"
        bin_dir.mkdir()
        fake = bin_dir / "locale"
        fake.write_text("#!/bin/sh\ntest \"$1\" = -a && printf '%s' \"$LOCALES\"\n")
        fake.chmod(0o755)
        conf = Path(work) / "locale.conf"
        if saved is not None:
            conf.write_text(f"TIMEZONE=Europe/Paris\nLANG={saved}\n")
        block = match.group(0).replace("/etc/winlux/locale.conf", str(conf))
        script = block + 'printf "LANG=%s\\nLANGUAGE=%s\\nLC_ALL=%s\\n" "${LANG:-}" "${LANGUAGE:-}" "${LC_ALL:-}"\n'
        full_env = {"PATH": f"{bin_dir}:/usr/bin:/bin", "LOCALES": LOCALES, **env}
        out = subprocess.run(["sh", "-eu", "-c", script], env=full_env, capture_output=True, text=True)
        if out.returncode != 0:
            failures.append(f"{saved}/{env} : le bloc échoue ({out.stderr.strip()})")
            return {}
        return dict(line.split("=", 1) for line in out.stdout.splitlines())


def expect(saved, env, wanted, label):
    got = run(saved, env)
    for key, value in wanted.items():
        if got.get(key) != value:
            failures.append(f"{label} : {key}={got.get(key)!r}, attendu {value!r}")


system = {"LANG": "fr_FR.UTF-8", "LC_ALL": "fr_FR.UTF-8"}
expect("en", system, {"LANG": "en_US.UTF-8", "LANGUAGE": "en", "LC_ALL": ""}, "anglais choisi")
expect("de", system, {"LANG": "de_DE.UTF-8", "LANGUAGE": "de", "LC_ALL": ""}, "allemand choisi")
expect("fr", system, {"LANG": "fr_FR.UTF-8", "LANGUAGE": "fr", "LC_ALL": ""}, "français choisi")
expect("en", {"LANG": "en_GB.UTF-8"}, {"LANG": "en_GB.UTF-8", "LANGUAGE": "en"}, "en_GB gardé")
# es_ES absent de la liste : LANG reste celui du système, LANGUAGE choisit le texte.
expect("es", system, {"LANG": "fr_FR.UTF-8", "LANGUAGE": "es", "LC_ALL": ""}, "locale espagnole absente")
expect(None, system, {"LANG": "fr_FR.UTF-8", "LANGUAGE": "", "LC_ALL": "fr_FR.UTF-8"}, "aucun choix")
expect("xx; rm -rf /", system, {"LANG": "fr_FR.UTF-8", "LANGUAGE": "", "LC_ALL": "fr_FR.UTF-8"}, "valeur inconnue")

settings = (ROOT / "scripts/winlux-settings-pages.py").read_text()
if "S’applique aux fenêtres ouvertes ensuite." in settings:
    failures.append("Paramètres annonce encore « fenêtres ouvertes ensuite » pour la langue")

if failures:
    print("\n".join("ÉCHEC " + f for f in failures))
    raise SystemExit(1)
print("ok : la langue enregistrée fixe LANG, LANGUAGE et LC_ALL de la session (#479)")
