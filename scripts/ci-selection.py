#!/usr/bin/env python3
"""CI ciblée : choisit les tests utiles au changement d'une pull request (#662).

Écrit une ligne `CI_TESTS=…` pour $GITHUB_ENV :
  - vide : suite complète (push, base inconnue, ou changement du noyau) ;
  - `|test-a|test-b|` : seuls ces scripts de test tournent (les étapes de
    ci.yml portent `if: env.CI_TESTS == '' || contains(env.CI_TESTS, '|nom|')`) ;
  - `|aucun|` : aucun test n'est concerné (documentation seule…).

Paquet de test du 302 (titre « Test batch: … », #947) : CI_TESTS reste vide
(toutes les étapes, qui s'appuient sur les paquets installés par les
précédentes) et CI_LOT=1 saute les seuls gros blocs que la suite complète
du 302 (tests-302.yml, scripts/test-all.sh) rejoue déjà sur ce commit :
cargo test complet et tests runtime des PE.

Suite complète dès qu'un fichier touche le noyau : le runtime et ses
programmes de test, Cargo, la CI elle-même, l'ISO, le démarrage et la
session. Sinon, un script de test est retenu s'il a changé, ou s'il cite
un fichier changé (chemin ou nom de fichier).

Usage : CI_BASE=<sha de la base> python3 scripts/ci-selection.py
        python3 scripts/ci-selection.py --fichiers a b c   (essai local)
"""
import os
import re
import subprocess
import sys
from pathlib import Path

RACINE = Path(__file__).resolve().parent.parent

# Noyau : suite complète.
NOYAU = (
    "runtime/", "testc/", "testexe/", "Cargo.toml", "Cargo.lock",
    ".github/", "scripts/ci-selection.py", "scripts/tests-bornes.sh",
    "scripts/build-live-iso.sh", "scripts/stage-", "scripts/winlux-native-session.sh",
    "scripts/winlux-user-session.sh", "scripts/winlux-init", "integration/native/",
    "integration/install.sh", "installation/", "debian/", "iso/", "boot/",
)
# Sans effet sur les tests : rien à jouer pour eux.
NEUTRES = (".md", ".txt")
NEUTRES_DOSSIERS = ("docs/", "wiki/")


def changes():
    if len(sys.argv) > 2 and sys.argv[1] == "--fichiers":
        return sys.argv[2:]
    base = os.environ.get("CI_BASE", "").strip()
    if not base:
        return None
    subprocess.run(["git", "fetch", "-q", "--depth=1", "origin", base],
                   cwd=RACINE, capture_output=True)
    r = subprocess.run(["git", "diff", "--name-only", base, "HEAD"],
                       cwd=RACINE, capture_output=True, text=True)
    if r.returncode != 0:
        print(f"ci-selection : diff impossible ({r.stderr.strip()}), suite complète", file=sys.stderr)
        return None
    return [l for l in r.stdout.splitlines() if l]


def tests_de_la_ci():
    noms = set()
    for f in (RACINE / ".github/workflows").glob("*.yml"):
        noms |= set(re.findall(r"scripts/(test-[A-Za-z0-9_.-]+?)\.(?:py|sh)\b", f.read_text(encoding="utf-8")))
    return sorted(noms)


def choisir(fichiers):
    if fichiers is None:
        return "", "base inconnue ou push : suite complète"
    noyau = [f for f in fichiers if f.startswith(NOYAU)]
    if noyau:
        return "", f"noyau touché ({', '.join(noyau[:5])}) : suite complète"
    utiles = [f for f in fichiers
              if not f.endswith(NEUTRES) and not f.startswith(NEUTRES_DOSSIERS)]
    retenus, couverts = set(), set()
    for nom in tests_de_la_ci():
        chemins = [p for p in (RACINE / "scripts" / f"{nom}.py", RACINE / "scripts" / f"{nom}.sh") if p.exists()]
        for p in chemins:
            rel = str(p.relative_to(RACINE))
            if rel in fichiers:
                retenus.add(nom)
                couverts.add(rel)
            texte = p.read_text(encoding="utf-8", errors="replace")
            for f in utiles:
                base = Path(f).name
                souche = Path(f).stem
                if f in texte or base in texte or (len(souche) >= 6 and souche in texte):
                    retenus.add(nom)
                    couverts.add(f)
    # Garde-fou : un fichier qu'aucun test ne cite pourrait casser n'importe quoi.
    orphelins = [f for f in utiles if f not in couverts]
    if orphelins:
        return "", f"aucun test ne cite {', '.join(orphelins[:5])} : suite complète"
    if not retenus:
        return "|aucun|", f"aucun test concerné par {len(fichiers)} fichier(s)"
    return "|" + "|".join(sorted(retenus)) + "|", f"{len(retenus)} test(s) retenu(s) sur {len(fichiers)} fichier(s) changé(s)"


# Paquets de test du 302 (lots-302.py) : titre « [light] Test batch: … ».
LOT = re.compile(r"^(\[light\] )?Test batch:")


def main():
    if LOT.match(os.environ.get("CI_TITRE", "")):
        print("ci-selection : paquet du 302, cargo test et tests PE joués par tests-302.yml", file=sys.stderr)
        print("CI_TESTS=")
        print("CI_LOT=1")
        return
    valeur, raison = choisir(changes())
    print(f"ci-selection : {raison}", file=sys.stderr)
    if valeur and valeur != "|aucun|":
        print("ci-selection : " + valeur.strip("|").replace("|", " "), file=sys.stderr)
    print(f"CI_TESTS={valeur}")


if __name__ == "__main__":
    main()
