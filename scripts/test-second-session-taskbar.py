#!/usr/bin/python3
"""Barre des tâches d'un compte ouvert par « Changer d'utilisateur ».

Relevé VM du 5 novembre 2026 : le compte camille, créé après la mise à jour
et ouvert en 2e session, avait le bouton Démarrer à x≈838, ni à gauche
(TASKBAR_ALIGN=left) ni au milieu. Ordre de ses greffons :
3 1 2 8 10 12 4 7 9 13 (depuis #703). C'est la copie figée de xfce4-panel.xml, avec le
séparateur 3 étiré et le contrepoids 13 au bout. winlux-user-session
n'appliquait l'alignement que dans la 1re session.

1. winlux-user-session applique l'alignement dans toute session.
2. winlux-control garde ses fichiers par compte (relevé du 7 novembre).

Depuis #799, la barre est winlux-taskbar : plus de greffons à ordonner.
"""
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parent.parent
failures = []


def ok(condition, label):
    print(("OK   " if condition else "ÉCHEC ") + label)
    if not condition:
        failures.append(label)


# ── 1. Toute session applique l'alignement ──────────────────────────────────
session = (ROOT / "scripts/winlux-user-session.sh").read_text()
block = session[session.index('if test "$primary" != 1 && test -x /usr/bin/winlux-control; then ('):]
block = block[:block.index("\nfi\n")]
ok('winlux-control "align-$alignment"' in block and "TASKBAR_ALIGN" in block,
   "2e session : l'alignement de la barre est appliqué")
ok(session.index('if test "$primary" != 1 && test -x /usr/bin/winlux-control') >
   session.index("start panel.log /usr/bin/winlux-taskbar"),
   "alignement après le lancement de la barre (elle suit taskbar.conf en direct)")

# ── 3. Fichiers propres au compte (relevé VM du 7 novembre 2026) ───────────
# /run/winlux est collant : action.txt du 1er compte (0600) ne pouvait pas
# être remplacé par camille, winlux-control s'arrêtait sur « Opération en
# cours… » avant d'agir, et la barre restait avec 13 au bout.
control = (ROOT / "scripts/winlux-control.sh").read_text()
ok('mine="$run/control-$uid"' in control and 'log="$mine/action.log"' in control
   and 'mkdir "$mine/control.lock"' in control, "winlux-control : message, journal et verrou par compte")
ok('control_tmp=$(fresh "$status_file")' in control and 'publish "$control_tmp" "$status_file"' in control
   and 'status_file="$mine/control.txt"' in control,
   "relevé d'état propre au compte (#74), publié sans faire échouer l'action")
with tempfile.TemporaryDirectory() as directory:
    work = Path(directory)
    for sub in ("bin", "root/etc/winlux", "home"):
        (work / sub).mkdir(parents=True)
    for tool in ("pgrep",):
        (work / "bin" / tool).write_text("#!/bin/sh\nexit 1\n")
        (work / "bin" / tool).chmod(0o755)
    run = work / "root/run/winlux"
    run.mkdir(parents=True)
    # Le compte de test n'est pas root (en root sur ce poste : nobody).
    as_user = []
    if os.getuid() == 0:
        as_user = ["setpriv", "--reuid=65534", "--regid=65534", "--clear-groups"]
        subprocess.run(["chmod", "-R", "a+rwX", str(work)], check=True)
        os.chmod(work, 0o777)
    uid = 65534 if as_user else os.getuid()
    (run / f"control-{uid}").mkdir()
    if as_user:
        os.chown(run / f"control-{uid}", 65534, 65534)
    # Fichiers du 1er compte, que camille ne peut pas remplacer : dossier
    # partagé fermé en écriture, comme pour un autre propriétaire.
    (run / "action.txt").write_text("message du premier compte\n")
    os.chmod(run / "action.txt", 0o600)
    os.chmod(run, 0o555)
    try:
        result = subprocess.run(
            as_user + ["sh", str(ROOT / "scripts/winlux-control.sh"), "align-center"],
            env={**os.environ, "PATH": f"{work}/bin:/usr/bin:/bin", "WINLUX_CONTROL_ROOT": str(work / "root"),
                 "WINLUX_CONTROL_PER_ACCOUNT": "1", "HOME": str(work / "home"),
                 "XDG_CONFIG_HOME": str(work / "home/.config"), "WINLUX_CONTROL_NO_STATUS": "1",
                 "WINLUX_ROOT_SOCKET": str(work / "absent.sock")},
            capture_output=True, text=True, timeout=30)
    finally:
        os.chmod(run, 0o755)
    ok(result.returncode == 0, f"camille : align-center réussit malgré action.txt du 1er compte ({result.stderr.strip()[:300]})")
    mine = run / f"control-{uid}"
    ok((mine / "action.txt").read_text().strip() == "Opération terminée." if (mine / "action.txt").exists() else False,
       "camille : son message dans /run/winlux/control-<uid>/action.txt")
    ok((run / "action.txt").read_text() == "message du premier compte\n" and not list(run.glob("action.txt.tmp.*")),
       "le message du 1er compte reste, aucun action.txt.tmp.* laissé")
    ok(not (mine / "control.lock").exists(), "verrou du compte libéré")

# Icônes de la barre : un dossier par compte, repli dans ~/.cache.
tray = (ROOT / "scripts/winlux-tray.py").read_text()
ok('Path(f"/run/winlux/tray-{os.getuid()}")' in tray and 'os.access(candidate, os.W_OK)' in tray,
   "winlux-tray : dossier d'icônes par compte, repli si non inscriptible")
with tempfile.TemporaryDirectory() as directory:
    home = Path(directory)
    blocked = home / "blocked"
    blocked.mkdir()
    env = {k: v for k, v in os.environ.items() if k != "WINLUX_TRAY_DIR"}
    env.update(HOME=str(home), XDG_CACHE_HOME=str(home / "cache"), PATH="/usr/bin:/bin")
    probe = subprocess.run(["python3", "-B", "-c", f"""
import os, runpy, sys
from pathlib import Path
os.environ['WINLUX_TRAY_DIR'] = {str(blocked)!r}
os.chmod({str(blocked)!r}, 0o555)
sys.argv = ['winlux-tray', 'balance']
try:
    runpy.run_path({str(ROOT / 'scripts/winlux-tray.py')!r}, run_name='__main__')
except SystemExit:
    pass
"""], env=env, capture_output=True, text=True, timeout=30)
    os.chmod(blocked, 0o755)
    out = probe.stdout.strip()
    if os.getuid() == 0:
        ok(probe.returncode == 0 and "spacer-0.svg" in out, f"winlux-tray balance sans erreur ({out or probe.stderr[-200:]})")
    else:
        ok(probe.returncode == 0 and f"{home}/cache/winlux/tray/spacer-0.svg" in out,
           f"dossier d'icônes non inscriptible : repli dans ~/.cache, pas de PermissionError ({out or probe.stderr[-300:]})")

# Ordre des greffons, contrepoids et capsules de xfce4-panel (#885, #887, #889,
# #920) : la barre de Winlux (#799) n'en a plus ; positions, styles et bascule
# d'alignement en direct sont vérifiés par test-taskbar.

if failures:
    raise SystemExit(f"{len(failures)} échec(s)")
print("OK: barre d'une 2e session alignée comme la 1re")
