#!/usr/bin/python3
"""Une seule fenêtre « Signaler un problème » à la fois (#243).

Quatre programmes plantés en 21 s (manque de mémoire) ouvraient quatre
fenêtres empilées. Ici, winlux-report --crash est appelé pour plusieurs
plantages pendant qu'une fenêtre est ouverte (verrou tenu) : une seule
fenêtre, les autres plantages restent dans le journal. Une fois la fenêtre
fermée, le plantage suivant est de nouveau proposé ; « Dernier plantage »
(--force) ouvre toujours sa fenêtre. Aucune interface réelle : gui() est
remplacée.
"""
import os
from pathlib import Path
import importlib.machinery
import importlib.util
import subprocess
import sys
import tempfile

tmp = Path(tempfile.mkdtemp())
for name, value in (("WINLUX_REPORT_CONF", "report.conf"), ("WINLUX_REPORT_DEFAULTS", "defaults.conf"),
                    ("WINLUX_JOURNAL_DIR", "journal"), ("WINLUX_RUN_DIR", "run"),
                    ("WINLUX_NETWORK_LOG_DIR", "netlog"), ("XDG_STATE_HOME", "state"),
                    ("WINLUX_PSTORE", "pstore"), ("WINLUX_REPORT_ACCOUNT", "config/github-account.json")):
    os.environ[name] = str(tmp / value)
(tmp / "journal").mkdir()
(tmp / "run").mkdir()
SCRIPT = Path(__file__).with_name("winlux-report.py")
# Module chargé (pas runpy, qui rend une copie des globales) : gui() est
# remplacée là où main() la cherche, aucune fenêtre ne s'ouvre.
loader = importlib.machinery.SourceFileLoader("report_test", str(SCRIPT))
r = importlib.util.module_from_spec(importlib.util.spec_from_loader("report_test", loader))
loader.exec_module(r)
opened = []
r.gui = lambda report, conf: opened.append(report.crash.get("exe"))
failures = []


def crash(ts, pid, exe):
    with open(tmp / "journal/crash.log", "a") as log:
        log.write(f"[CRASH] ts={ts} sig=6 stop=APPLICATION_FAILURE exception=LINUX_SIGNAL code=0x6 "
                  f"exe={exe} module={exe} pid={pid}\n  path=/usr/bin/{exe}\n  detail=signal=SIGABRT\n")


def offer(since, *extra):
    return r.main(["winlux-report", "--crash", "--since", str(since), *extra])


# 1. Premier plantage : fenêtre ouverte, verrou tenu.
crash(100, 11, "winlux-settings")
rc = offer(100)
if rc != 0 or opened != ["winlux-settings"]:
    failures.append(f"premier plantage : rc={rc}, fenêtres={opened}")

# 2. Trois autres pendant qu'elle est ouverte : aucune fenêtre de plus.
for ts, pid, exe in ((105, 12, "wrapper-2.0"), (110, 13, "xfce4-panel"), (121, 14, "xfdesktop")):
    crash(ts, pid, exe)
    rc = offer(ts)
    if rc != 0:
        failures.append(f"{exe} : rc={rc}, attendu 0 (le lanceur n'affiche pas sa propre boîte)")
if opened != ["winlux-settings"]:
    failures.append(f"fenêtres empilées : {opened}")

# 3. Le verrou est vu par un autre processus (chaque plantage a le sien).
child = subprocess.run([sys.executable, "-I", "-c",
                        "import fcntl,os,sys; fd=os.open(sys.argv[1], os.O_RDWR)\n"
                        "try: fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB); print('libre')\n"
                        "except OSError: print('tenu')", str(tmp / "journal/report-window.lock")],
                       capture_output=True, text=True)
if child.stdout.strip() != "tenu":
    failures.append(f"verrou non vu par un autre processus : {child.stdout.strip() or child.stderr}")

# 4. « Dernier plantage » demandé dans Paramètres : toujours ouvert.
r.main(["winlux-report", "--crash", "--force"])
if opened[-1:] != ["xfdesktop"] or len(opened) != 2:
    failures.append(f"--force pendant une fenêtre ouverte : {opened}")

# 5. Fenêtre fermée (le processus se termine) : le plantage suivant est proposé.
os.close(r._window_lock)
crash(200, 15, "thunar")
rc = offer(200)
if rc != 0 or opened[-1:] != ["thunar"]:
    failures.append(f"après fermeture : rc={rc}, fenêtres={opened}")

if failures:
    print("\n".join("ÉCHEC " + f for f in failures))
    raise SystemExit(1)
print("ok : une seule fenêtre pour quatre plantages rapprochés, les suivants proposés après fermeture (#243)")
