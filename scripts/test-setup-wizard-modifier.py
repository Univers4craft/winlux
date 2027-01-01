#!/usr/bin/python3
"""Assistant d'installation, bundle Burn déjà installé (#1118) : la page
« Modifier » (Réparer, Désinstaller, Fermer) à la place du contrat.

Sous Xvfb, devant un faux runtime dont `--setup --info` annonce un bundle
installé (sixième colonne « installed ») :
1. assistant entier : Réparer lance `/repair /quiet`, Désinstaller
   `/uninstall /quiet`, Fermer ne lance rien et rend 1602 ; le contrat
   n'est jamais demandé ;
2. page seule (`--modification-seulement`, ouverte par le runtime) : 10
   pour Réparer, 11 pour Désinstaller, 1602 pour Fermer, rien lancé ;
3. bundle pas encore installé : l'accueil habituel, puis l'installation ;
4. `--contrat-seulement` sur un bundle installé (lancé avec /install)
   garde la page du contrat.
"""
import importlib.util
import os
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
WIZARD = HERE / "winlux-setup-wizard.py"
os.environ["WINLUX_LANG"] = "fr"
spec = importlib.util.spec_from_file_location("winlux_setup_wizard", WIZARD)
wizard = importlib.util.module_from_spec(spec)
spec.loader.exec_module(wizard)
failures = []


def check(condition, message):
    if not condition:
        failures.append(message)
        print("ÉCHEC :", message, file=sys.stderr)


with tempfile.TemporaryDirectory() as work:
    work = Path(work)
    calls = work / "appels.txt"
    fake = work / "winlux"
    fake.write_text(f"""#!/bin/sh
case "$1 $2" in
    "--setup --info") printf 'burn\\tRedistribuable 2013\\t12.0.40664\\tWinlux\\t\\t%s\\n' "$ETAT"; exit 0 ;;
    "--setup --license") echo "Contrat du redistribuable"; exit 0 ;;
esac
echo "$*" >>"{calls}"
exit 0
""")
    fake.chmod(0o755)
    exe = work / "vcredist_x64.exe"
    exe.write_bytes(b"MZ")
    home = work / "home"
    home.mkdir()

    def run(state, choice="", extra=(), licence=""):
        calls.unlink(missing_ok=True)
        env = dict(os.environ, HOME=str(home), WINLUX_DRIVE_C=str(home), WINLUX_LANG="fr",
                   WINLUX_SETUP_WIZARD_AUTO="1", WINLUX_SETUP_WIZARD_AUTO_MODIFICATION=choice,
                   WINLUX_SETUP_WIZARD_AUTO_LICENCE=licence, WINLUX_BIN=str(fake), ETAT=state,
                   NO_AT_BRIDGE="1")
        res = subprocess.run([sys.executable, str(WIZARD), str(exe), *extra], env=env, capture_output=True,
                             text=True, timeout=120)
        lines = calls.read_text().splitlines() if calls.exists() else []
        return res.returncode, lines

    def cancelled(code):
        return code in (wizard.CANCELLED, wizard.CANCELLED & 0xFF)

    # 1. Assistant entier.
    code, lines = run("installed", "reparer")
    check(code == 0, f"Réparer : code {code}")
    check(lines == [f"{exe} /repair /quiet /norestart"], f"Réparer : appels {lines}")
    code, lines = run("installed", "desinstaller")
    check(code == 0, f"Désinstaller : code {code}")
    check(lines == [f"{exe} /uninstall /quiet /norestart"], f"Désinstaller : appels {lines}")
    code, lines = run("installed", "")
    check(cancelled(code), f"Fermer : code {code} au lieu de 1602")
    check(lines == [], f"Fermer : appels {lines}")
    # 2. Page seule.
    code, lines = run("installed", "reparer", ["--modification-seulement"])
    check(code == wizard.CHOICE_REPAIR and lines == [], f"page seule, Réparer : code {code}, appels {lines}")
    code, lines = run("installed", "desinstaller", ["--modification-seulement"])
    check(code == wizard.CHOICE_UNINSTALL and lines == [], f"page seule, Désinstaller : code {code}, appels {lines}")
    code, lines = run("installed", "", ["--modification-seulement"])
    check(cancelled(code) and lines == [], f"page seule, Fermer : code {code}, appels {lines}")
    # 3. Pas encore installé : accueil, contrat accepté, installation.
    code, lines = run("", "reparer", licence="accepte")
    check(code == 0 and lines == [f"{exe} /quiet /norestart"], f"première installation : code {code}, appels {lines}")
    code, lines = run("", "", ["--modification-seulement"])
    check(cancelled(code) and lines == [], f"page seule sur un bundle non installé : code {code}, appels {lines}")
    # 4. /install explicite : le contrat reste demandé.
    code, lines = run("installed", "reparer", ["--contrat-seulement"], licence="accepte")
    check(code == 0 and lines == [], f"contrat seul sur un bundle installé : code {code}, appels {lines}")

check(wizard.command("/w", "/b.exe", {"kind": "burn"}, action="repair") == ["/w", "/b.exe", "/repair", "/quiet", "/norestart"],
      "commande de réparation")

if failures:
    sys.exit(1)
print("Assistant : un bundle Burn déjà installé propose Réparer, Désinstaller ou Fermer (#1118)")
