#!/usr/bin/python3
"""Relevé d'état propre à chaque compte (#74).

Avant : /run/winlux/control.txt était un seul fichier pour toute la machine.
Il appartenait au premier compte connecté ; le second (« Changer
d'utilisateur ») ne pouvait pas le remplacer (dossier collant) et ses
fenêtres affichaient l'état du premier. Le fichier était aussi lisible par
tous les comptes.

1. winlux-control publie le relevé d'un compte dans control-<uid>/control.txt,
   dossier à ce compte seul (700), jamais dans le fichier unique.
2. La session de chaque compte publie son relevé, pas seulement la première.
3. Les lecteurs (Paramètres, Mises à jour, assistant, bureau et applis PE,
   runtime) lisent le relevé du compte ; le relais root ne rend plus le
   fichier unique à un compte.
"""
import os
from pathlib import Path
import stat
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parent.parent
failures = []


def ok(condition, label):
    print(("OK   " if condition else "ÉCHEC ") + label)
    if not condition:
        failures.append(label)


def text(name):
    return (ROOT / name).read_text()


# 1. Écriture dans le dossier du compte.
with tempfile.TemporaryDirectory() as directory:
    root = Path(directory) / "racine"
    (root / "etc/winlux").mkdir(parents=True)
    (root / "run/winlux").mkdir(parents=True)
    env = dict(os.environ, WINLUX_CONTROL_ROOT=str(root), WINLUX_CONTROL_PER_ACCOUNT="1",
               PATH="/usr/bin:/bin")
    result = subprocess.run(["sh", str(ROOT / "scripts/winlux-control.sh"), "status"],
                            env=env, capture_output=True, text=True, timeout=120)
    uid = os.getuid()
    mine = root / f"run/winlux/control-{uid}"
    if uid == 0:
        ok((root / "run/winlux/control.txt").exists(), "root : relevé unique (session live)")
    else:
        ok((mine / "control.txt").is_file(), f"relevé du compte dans control-{uid}/control.txt ({result.stderr.strip()[:200]})")
        ok("version=" in (mine / "control.txt").read_text() if (mine / "control.txt").exists() else False,
           "relevé du compte complet")
        ok(not (root / "run/winlux/control.txt").exists(), "aucun relevé dans le fichier unique de la machine")
        ok(stat.S_IMODE(mine.stat().st_mode) == 0o700, "dossier du compte fermé aux autres comptes (700)")

# 2. Chaque session publie son relevé.
session = text("scripts/winlux-user-session.sh")
loop = session.index('served="$control_demand-servie"')
primary = session.index('if test "$primary" = 1; then', session.index("status_nice=") )
ok(loop < primary, "boucle de relevé lancée par toutes les sessions, pas seulement la première")
ok('WINLUX_CONTROL_STATUS_PE="Z:\\\\run\\\\winlux\\\\control-$uid\\\\control.txt"' in session,
   "session : chemin du relevé du compte pour les programmes PE")

# 3. Lecteurs.
settings = text("scripts/winlux-settings.py")
ok('read("/run/winlux/control.txt")' not in settings and settings.count("read(status_file())") >= 9,
   "Paramètres : relevé du compte")
ok('f"/run/winlux/control-{uid}/control.txt" if uid' in settings, "Paramètres : chemin par compte")
pages = text("scripts/winlux-settings-pages.py")
ok("read(CONTROL)" not in pages and 'RUN / f"control-{uid}" / "control.txt"' in pages, "pages de Paramètres : relevé du compte")
ok('RUN / f"control-{uid}" / "control.txt"' in text("scripts/winlux-update-page.py"), "page Mises à jour : relevé du compte")
ok('control-{os.getuid()}/control.txt' in text("scripts/winlux-assistant.py"), "assistant : relevé du compte")
ok("WINLUX_CONTROL_STATUS_PE" in text("scripts/winlux-shell-app.sh"), "winlux-shell-app : relevé du compte pour le bureau PE")
lib = text("testexe/src/lib.rs")
ok("pub fn control_status_path" in lib and "WINLUX_CONTROL_STATUS_PE" in lib, "bibliothèque PE : chemin du relevé du compte")
for name in ("settings", "imageviewer", "mediaplayer"):
    source = text(f"testexe/src/shell/{name}.rs")
    ok("control_status_path(" in source and 'c"Z:\\\\run\\\\winlux\\\\control.txt"' not in source,
       f"{name}.rs : relevé du compte")
ok('format!("/run/winlux/control-{uid}/control.txt")' in text("runtime/src/dlls/comdlg32.rs"),
   "runtime (boîtes de dialogue) : relevé du compte")
give_back = text("scripts/winlux-root.py")
start = give_back.index("GIVE_BACK = (")
ok('"control.txt"' not in give_back[start:give_back.index(")", start)],
   "relais root : le relevé unique n'est plus rendu à un compte")

if failures:
    raise SystemExit(f"{len(failures)} échec(s)")
print("Relevé d'état par compte : OK")
