#!/usr/bin/python3
"""Compositeur relancé s'il s'arrête (#502).

La fonction compositor() de winlux-user-session.sh est exécutée avec un faux
picom : un arrêt sur SIGABRT est suivi d'une relance, compositor.pid suit le
processus courant, trois arrêts rapprochés font abandonner, un arrêt normal
(code 0) n'est pas relancé, et l'arrêt de la session arrête aussi picom.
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
match = re.search(r"^compositor\(\) \{\n.*?^\}\n", text, re.M | re.S)
failures = []
if not match:
    raise SystemExit("ÉCHEC fonction compositor() absente de winlux-user-session.sh")
if 'start compositor.log compositor\n' not in text:
    failures.append("la session ne lance pas picom par compositor()")
if 'kill -USR1 "$compositor_pid"' in text or 'cat "$logs/compositor.pid"' not in text:
    failures.append("la remise à zéro doit viser le picom courant (compositor.pid)")

# Faux picom : chaque lancement est noté ; le comportement vient de PLAN,
# une lettre par lancement (a = SIGABRT, z = code 0, s = reste en vie).
FAKE = """#!/bin/sh
n=$(($(cat "$WORK/count" 2>/dev/null || echo 0) + 1))
echo "$n" > "$WORK/count"
echo "$$" >> "$WORK/started"
step=$(printf '%s' "$PLAN" | cut -c"$n")
case "$step" in
    a) kill -ABRT $$ ;;
    z) exit 0 ;;
    *) trap 'echo "$$" >> "$WORK/stopped"; exit 0' TERM; while :; do sleep 0.1; done ;;
esac
"""


def scenario(plan, settle):
    work = Path(tempfile.mkdtemp())
    (work / "bin").mkdir()
    fake = work / "bin/picom"
    fake.write_text(FAKE)
    fake.chmod(0o755)
    fn = match.group(0).replace("/usr/bin/picom", str(fake))
    script = f"set -eu\nlogs={work}\nHOME={work}\n{fn}compositor\n"
    env = {**os.environ, "WORK": str(work), "PLAN": plan}
    proc = subprocess.Popen(["sh", "-c", script], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
    time.sleep(settle)
    return proc, work


def started(work):
    path = work / "started"
    return path.read_text().split() if path.exists() else []


# 1. Arrêt sur SIGABRT puis relance ; compositor.pid suit ; SIGTERM arrête tout.
proc, work = scenario("as", 3.5)
runs = started(work)
if len(runs) != 2:
    failures.append(f"SIGABRT puis vie : {len(runs)} lancement(s), attendu 2")
pid_file = (work / "compositor.pid").read_text().strip() if (work / "compositor.pid").exists() else ""
if runs and pid_file != runs[-1]:
    failures.append(f"compositor.pid = {pid_file!r}, picom courant {runs[-1] if runs else None}")
proc.send_signal(signal.SIGTERM)
try:
    proc.wait(timeout=5)
except subprocess.TimeoutExpired:
    proc.kill()
    failures.append("la fonction ne s'arrête pas sur SIGTERM")
time.sleep(0.5)
if runs and runs[-1] not in ((work / "stopped").read_text().split() if (work / "stopped").exists() else []):
    failures.append("picom reste lancé après l'arrêt de la session")

# 2. Trois arrêts rapprochés : abandon, pas de quatrième lancement.
proc, work = scenario("aaas", 6)
try:
    proc.wait(timeout=5)
except subprocess.TimeoutExpired:
    proc.kill()
    failures.append("trois arrêts rapprochés : la fonction relance sans fin")
if len(started(work)) != 3:
    failures.append(f"trois arrêts rapprochés : {len(started(work))} lancements, attendu 3")

# 3. Arrêt normal (code 0) : pas de relance.
proc, work = scenario("zs", 2)
try:
    proc.wait(timeout=5)
except subprocess.TimeoutExpired:
    proc.kill()
    failures.append("arrêt normal : la fonction attend encore")
if len(started(work)) != 1:
    failures.append(f"arrêt normal : {len(started(work))} lancements, attendu 1")

if failures:
    print("\n".join("ÉCHEC " + f for f in failures))
    raise SystemExit(1)
print("ok : picom relancé après un plantage, abandon après trois arrêts rapprochés (#502)")
