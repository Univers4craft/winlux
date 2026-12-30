#!/usr/bin/python3
"""Plantage d'une application Linux du bureau (#57) : winlux-core, appelé
par le noyau (core_pattern), note le plantage dans le journal du compte et
ouvre winlux-report dans la session ; winlux-report en fait « … s'est
fermé de façon inattendue » avec le signal en clair. /proc, le journal et
winlux-report sont simulés : aucun vrai plantage, aucun droit root."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
work = Path(tempfile.mkdtemp())
proc, run, apps = work / "proc", work / "run", work / "apps"
for d in (proc, run, apps):
    d.mkdir()
launched = work / "launched"
fake_report = work / "winlux-report"
fake_report.write_text("#!/bin/sh\n{ echo \"$*\"; env | sort; } >> \"%s\"\n" % launched)
fake_report.chmod(0o755)
(apps / "org.xfce.mousepad-settings.desktop").write_text(
    "[Desktop Entry]\nName=Text Editor Settings\nName[fr]=Paramètres de l'éditeur\nExec=mousepad --preferences\nNoDisplay=true\n")
(apps / "org.xfce.mousepad.desktop").write_text(
    "[Desktop Entry]\nName=Mousepad\nName[fr]=Bloc-notes\nExec=mousepad %U\n[Desktop Action new]\nName=Autre\nExec=other\n")
alarms = work / "winlux-alarms"
alarms.write_text("#!/usr/bin/python3\n")
(apps / "winlux-alarms.desktop").write_text(f"[Desktop Entry]\nName=Horloge\nExec={alarms}\n")
uid = os.geteuid()
failures = []


def ok(condition, label):
    print(("OK    " if condition else "ÉCHEC ") + label)
    if not condition:
        failures.append(label)


def fake_process(pid, exe, argv, env):
    d = proc / str(pid)
    d.mkdir()
    os.symlink(exe, d / "exe")
    (d / "cmdline").write_bytes(b"\0".join(a.encode() for a in argv) + b"\0")
    (d / "environ").write_bytes(b"\0".join(f"{k}={v}".encode() for k, v in env.items()) + b"\0")


def core(pid, sig, ts, path="!usr!bin!x"):
    env = {**os.environ, "WINLUX_CORE_RUN": str(run), "WINLUX_CORE_PROC": str(proc),
           "WINLUX_CORE_APPS": str(apps), "WINLUX_CORE_REPORT": str(fake_report)}
    subprocess.run([sys.executable, str(HERE / "winlux-core.py"), str(pid), str(uid), str(sig), str(ts), path],
                   env=env, timeout=20, check=True)
    time.sleep(0.5)  # la boîte part d'un processus détaché


journal = run / ("journal" if uid == 0 else f"journal-{uid}")
session = {"DISPLAY": ":0", "LANG": "fr_FR.UTF-8", "LD_PRELOAD": "/tmp/piege.so", "XAUTHORITY": "/home/x/.Xauthority"}
now = int(time.time())

fake_process(101, "/usr/bin/mousepad", ["mousepad", "notes.txt"], session)
core(101, 11, now)
log = (journal / "crash.log").read_text()
ok("exception=LINUX_SIGNAL" in log and "exe=mousepad" in log and "detail=signal=SIGSEGV" in log
   and "detail=app=Bloc-notes" in log and "  path=/usr/bin/mousepad" in log,
   "Mousepad planté : entrée [CRASH] dans le journal du compte, nom du menu dans la langue de la session (pas l'entrée cachée des paramètres)")
ok(oct(journal.stat().st_mode & 0o777) == ("0o755" if uid == 0 else "0o700"), "journal créé avec les droits du compte")
calls = launched.read_text() if launched.exists() else ""
ok(f"--crash --since {now}" in calls and "DISPLAY=:0" in calls and "LD_PRELOAD" not in calls,
   "boîte ouverte dans la session (DISPLAY repris, LD_PRELOAD écarté)")

launched.write_text("")
core(101, 11, now + 5)
ok(launched.read_text() == "" and (journal / "crash.log").read_text().count("[CRASH]") == 2,
   "replantage en boucle : noté, mais pas de seconde boîte dans la minute")

fake_process(102, "/usr/bin/python3.14", ["/usr/bin/python3", "-I", str(alarms), "--tray"], session)
core(102, 6, now + 10)
log = (journal / "crash.log").read_text()
ok("exe=winlux-alarms" in log and "detail=app=Horloge" in log and "detail=signal=SIGABRT" in log,
   "script Python : le script est nommé, pas l'interpréteur")

fake_process(103, "/usr/sbin/NetworkManager", ["NetworkManager"], {"LANG": "C"})
fake_process(104, "/usr/bin/winlux", ["winlux", "jeu.exe"], session)
before = (journal / "crash.log").read_text()
core(103, 11, now + 20)
core(104, 11, now + 21)
ok((journal / "crash.log").read_text() == before, "démon sans DISPLAY et runtime .exe ignorés")

# Journal piégé (lien vers un autre dossier) : rien n'est écrit.
trap_run = work / "run2"
trap_run.mkdir()
target = work / "ailleurs"
target.mkdir()
os.symlink(target, trap_run / ("journal" if uid == 0 else f"journal-{uid}"))
env = {**os.environ, "WINLUX_CORE_RUN": str(trap_run), "WINLUX_CORE_PROC": str(proc),
       "WINLUX_CORE_APPS": str(apps), "WINLUX_CORE_REPORT": str(fake_report)}
subprocess.run([sys.executable, str(HERE / "winlux-core.py"), "101", str(uid), "11", str(now + 30), "x"], env=env, timeout=20)
ok(not (target / "crash.log").exists(), "journal remplacé par un lien : rien n'est écrit")

# winlux-report : titre et cause d'un plantage Linux.
env = {**os.environ, "WINLUX_JOURNAL_DIR": str(journal), "WINLUX_RUN_DIR": str(work / "rrun"),
       "XDG_STATE_HOME": str(work / "state"), "WINLUX_REPORT_CONF": str(work / "report.conf"),
       "WINLUX_REPORT_DEFAULTS": str(work / "defaults.conf"), "LANG": "fr_FR.UTF-8", "LANGUAGE": "fr"}
(work / "rrun").mkdir()
out = subprocess.run([sys.executable, str(HERE / "winlux-report.py"), "--crash", "--since", str(now), "--print"],
                     env=env, capture_output=True, text=True, timeout=120).stdout
auto = subprocess.run([sys.executable, "-c", "import importlib.util,sys;s=importlib.util.spec_from_file_location('r',sys.argv[1]);m=importlib.util.module_from_spec(s);s.loader.exec_module(m);print(m.auto_sendable({'exception':'LINUX_SIGNAL'}))", str(HERE / "winlux-report.py")],
                      env=env, capture_output=True, text=True, timeout=60).stdout.strip()
ok(auto == "False", "plantage Linux jamais envoyé de lui-même (seulement sur un clic)")
ok("[Plantage Linux] Horloge : SIGABRT" in out and "L'application Linux « Horloge » a été arrêtée par le signal SIGABRT" in out,
   "winlux-report : titre et cause en clair pour une application Linux")

fake_process(105, "/usr/bin/python3.14", ["/usr/bin/python3", "-c", "import secret; jeton='abc123'"], session)
core(105, 11, now + 15)
log = (journal / "crash.log").read_text()
ok("jeton" not in log and "exe=python3.14" in log,
   "python3 -c : le code passé en argument n'entre jamais dans le journal")

# #1520 : le compositeur, relancé par la session, est noté au journal mais
# n'ouvre pas la boîte « Signaler un problème ».
fake_process(106, "/usr/bin/picom", ["picom", "--config", "/root/.config/picom/picom.conf"], session)
calls_before = launched.read_text() if launched.exists() else ""
core(106, 6, now + 200)
log = (journal / "crash.log").read_text()
ok("exe=picom" in log and (launched.read_text() if launched.exists() else "") == calls_before,
   "picom planté : noté au journal, pas de boîte (relancé par la session)")

if failures:
    raise SystemExit(f"{len(failures)} échec(s)")
print("OK: plantages des applications Linux")
