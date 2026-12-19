#!/usr/bin/env python3
"""Plantages remontés d'eux-mêmes, avec leur pile (outils Python, runtime).

Une exception non rattrapée dans un outil Winlux en Python (fil principal ou
autre fil) écrit une entrée [CRASH] avec type, message et pile, lisible par
winlux-report ; rien pour un programme qui n'est pas à nous ; pas de chemin
personnel ; un même plantage une fois par minute.
"""
import importlib.util
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parent.parent
tmp = Path(tempfile.mkdtemp())
journal = tmp / "journal"
journal.mkdir(mode=0o700)
site = tmp / "site"
site.mkdir()
(site / "winlux_crashhook.py").write_text((root / "scripts/winlux_crashhook.py").read_text())
(site / "winlux-crashhook.pth").write_text((root / "integration/winlux-crashhook.pth").read_text())
ours = tmp / "usr/bin"
ours.mkdir(parents=True)


def run(script, name, body):
    path = script / name
    path.write_text(body)
    env = dict(os.environ, WINLUX_JOURNAL_DIR=str(journal), DISPLAY="")
    env.pop("WAYLAND_DISPLAY", None)
    # Le site de test est traité comme dist-packages (.pth compris).
    code = (f"import site, sys, runpy; site.addsitedir({str(site)!r}); "
            f"sys.argv=[{str(path)!r}]; import winlux_crashhook as h; h.OURS=({str(ours)!r},); h.install(); "
            f"runpy.run_path({str(path)!r}, run_name='__main__')")
    return subprocess.run([sys.executable, "-c", code], env=env, capture_output=True, text=True)


log = journal / "crash.log"
result = run(ours, "winlux-essai", "def ouvre(p):\n    open(p)\nouvre('/home/camille/secret.txt')\n")
assert result.returncode != 0 and "FileNotFoundError" in result.stderr, result.stderr
text = log.read_text()
assert "exception=PYTHON_EXCEPTION" in text and "exe=winlux-essai" in text, text
assert "detail=type=FileNotFoundError" in text and "detail=fonction=winlux-essai:ouvre" in text, text
assert "frame#0 " in text and ":2 ouvre" in text and "frame#1 " in text and "<module>" in text, text
assert "/home/camille" not in text and "/home/<utilisateur>/secret.txt" in text, text
# Le rapport masque ensuite le nom du fichier, et aussi un chemin en « ~/ ».
spec = importlib.util.spec_from_file_location("winlux_report", root / "scripts/winlux-report.py")
report = importlib.util.module_from_spec(spec)
spec.loader.exec_module(report)
for sample in (text, "open('~/Documents/secret.txt')"):
    masked = report.redact(sample, home="/home/camille", values={})
    assert "secret" not in masked, masked

report = runpy.run_path(str(root / "scripts/winlux-report.py"), run_name="report_test")
crash = report["parse_crash_log"](text)[-1]
assert crash["exception"] == "PYTHON_EXCEPTION" and crash["frames"][0].endswith(":2 ouvre") and crash["frames"][1].endswith(":3 <module>"), crash
assert report["signature"](crash).startswith("wlx-")

# Un même plantage dans la minute : une seule entrée.
run(ours, "winlux-essai", "def ouvre(p):\n    open(p)\nouvre('/home/camille/secret.txt')\n")
assert log.read_text().count("[CRASH]") == 1

# Autre fil.
run(ours, "winlux-fil", "import threading\ndef f():\n    raise ValueError('x')\nt=threading.Thread(target=f, name='lecteur'); t.start(); t.join()\n")
text = log.read_text()
assert "exe=winlux-fil" in text and "detail=fil=lecteur" in text and "detail=type=ValueError" in text, text

# Programme qui n'est pas à nous : rien.
other = tmp / "ailleurs"
other.mkdir()
before = log.read_text()
run(other, "autre", "raise RuntimeError('pas nous')\n")
assert log.read_text() == before

# Ctrl+C et sortie demandée : pas des plantages.
run(ours, "winlux-ctrlc", "raise KeyboardInterrupt\n")
run(ours, "winlux-exit", "import sys\nsys.exit(3)\n")
assert "winlux-ctrlc" not in log.read_text() and "winlux-exit" not in log.read_text()

assert "winlux_crashhook.py" in (root / "scripts/stage-desktop-components.sh").read_text()
assert "winlux-crashhook.pth" in (root / "scripts/stage-desktop-components.sh").read_text()
print("test-crash-stacks : OK (pile Python au journal, fil compris, rien hors de Winlux, pas de chemin personnel)")
