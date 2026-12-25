#!/usr/bin/python3
"""Barre des tâches relancée si elle s'arrête (#244).

La fonction taskbar() de winlux-user-session.sh est exécutée avec un faux
xfce4-panel et un faux pgrep : un panneau tué (SIGKILL, manque de mémoire)
est relancé, trois arrêts rapprochés font abandonner, un arrêt normal sans
autre panneau n'est pas relancé, un panneau remplacé par « xfce4-panel -r »
n'est pas doublé, et l'arrêt de la session arrête aussi le panneau.
"""
import os
import re
import signal
import subprocess
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
text = (ROOT / "scripts/winlux-user-session.sh").read_text()
match = re.search(r"^taskbar\(\) \{\n.*?^\}\n", text, re.M | re.S)
failures = []
if not match:
    raise SystemExit("ÉCHEC fonction taskbar() absente de winlux-user-session.sh")
if "start panel.log taskbar\n" not in text:
    failures.append("la session ne lance pas la barre par taskbar()")

# Faux panneau : chaque lancement est noté ; PLAN donne une lettre par
# lancement (k = SIGKILL, z = code 0, s = reste en vie). Le faux pgrep
# répond selon le fichier « other » (panneau étranger, celui de -r).
PANEL = """#!/bin/sh
n=$(($(cat "$WORK/count" 2>/dev/null || echo 0) + 1))
echo "$n" > "$WORK/count"
echo "$$" >> "$WORK/started"
step=$(printf '%s' "$PLAN" | cut -c"$n")
case "$step" in
    k) kill -KILL $$ ;;
    z) exit 0 ;;
    *) trap 'echo "$$" >> "$WORK/stopped"; exit 0' TERM; while :; do sleep 0.1; done ;;
esac
"""
PGREP = """#!/bin/sh
test -f "$WORK/other"
"""


def scenario(plan, settle, other=False):
    work = Path(tempfile.mkdtemp())
    bin_dir = work / "bin"
    bin_dir.mkdir()
    for name, body in (("xfce4-panel", PANEL), ("pgrep", PGREP)):
        (bin_dir / name).write_text(body)
        (bin_dir / name).chmod(0o755)
    if other:
        (work / "other").write_text("1")
    fn = match.group(0).replace("/usr/bin/xfce4-panel", str(bin_dir / "xfce4-panel"))
    # « sleep 5 » et « sleep 2 » raccourcis pour le test.
    fn = fn.replace("sleep 5", "sleep 0.3").replace("sleep 2", "sleep 0.2")
    env = {**os.environ, "WORK": str(work), "PLAN": plan, "PATH": f"{bin_dir}:{os.environ['PATH']}"}
    proc = subprocess.Popen(["sh", "-c", f"set -eu\n{fn}taskbar\n"], env=env,
                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(settle)
    return proc, work


def started(work):
    path = work / "started"
    return path.read_text().split() if path.exists() else []


def finish(proc, label, expect_exit):
    try:
        proc.wait(timeout=4)
        if not expect_exit:
            failures.append(f"{label} : la surveillance s'est arrêtée")
    except subprocess.TimeoutExpired:
        if expect_exit:
            failures.append(f"{label} : la surveillance continue")
        proc.send_signal(signal.SIGTERM)
        try:
            proc.wait(timeout=4)
        except subprocess.TimeoutExpired:
            proc.kill()
            failures.append(f"{label} : SIGTERM n'arrête pas la surveillance")


# 1. Tué par le noyau puis relancé ; SIGTERM de la session arrête le panneau.
proc, work = scenario("ks", 1.5)
if len(started(work)) != 2:
    failures.append(f"SIGKILL : {len(started(work))} lancement(s), attendu 2")
finish(proc, "SIGKILL puis vie", expect_exit=False)
time.sleep(0.3)
stopped = (work / "stopped").read_text().split() if (work / "stopped").exists() else []
if started(work) and started(work)[-1] not in stopped:
    failures.append("le panneau reste lancé après l'arrêt de la session")

# 2. Trois arrêts rapprochés : abandon.
proc, work = scenario("kkks", 2.5)
finish(proc, "trois arrêts rapprochés", expect_exit=True)
if len(started(work)) != 3:
    failures.append(f"trois arrêts rapprochés : {len(started(work))} lancements, attendu 3")

# 3. Arrêt normal sans autre panneau (quitter) : pas de relance.
proc, work = scenario("zs", 1)
finish(proc, "arrêt normal", expect_exit=True)
if len(started(work)) != 1:
    failures.append(f"arrêt normal : {len(started(work))} lancements, attendu 1")

# 4. Un panneau étranger tourne (xfce4-panel -r) : aucun second panneau ;
#    il disparaît, la barre est relancée.
proc, work = scenario("s", 1, other=True)
if started(work):
    failures.append("un second panneau est lancé alors qu'un autre tourne")
(work / "other").unlink()
time.sleep(1)
if len(started(work)) != 1:
    failures.append(f"panneau étranger parti : {len(started(work))} lancement(s), attendu 1")
finish(proc, "après le panneau étranger", expect_exit=False)

if failures:
    print("\n".join("ÉCHEC " + f for f in failures))
    raise SystemExit(1)
print("ok : barre des tâches relancée, jamais doublée, abandon après trois arrêts rapprochés (#244)")
