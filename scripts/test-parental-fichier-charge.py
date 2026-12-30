#!/usr/bin/python3
"""#1387 : le contrôle parental reconnaît le programme au fichier que le
runtime a réellement ouvert, pas à ses arguments.

Un jeu bloqué, copié sous un autre nom et lancé par un chemin Windows que le
service ne traduit pas comme le runtime (UNC « \\\\localhost\\C$\\x.dat »,
préfixe « \\\\?\\ »), ou remplacé sur le disque après le lancement, était vu
par son nom seul et laissé tourner. Le runtime garde son programme ouvert
(main.rs, keep_open) et le service lit /proc/<pid>/fd.

Racine factice (WINLUX_PARENTAL_ROOT), sans root : un vrai processus enfant
tient le fichier ouvert, comme le runtime.
"""
import importlib.util
import json
import os
import shutil
import subprocess
import sys
import tempfile
from importlib.machinery import SourceFileLoader
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
work = Path(tempfile.mkdtemp(prefix="winlux-parental-charge."))
os.environ["WINLUX_PARENTAL_ROOT"] = str(work)
os.environ["WINLUX_LANG"] = "fr"
failures = []


def check(condition, message):
    print(("  OK    " if condition else "  ÉCHEC ") + message)
    if not condition:
        failures.append(message)


def holder(path):
    """Processus qui garde `path` ouvert (et rien d'autre de notable)."""
    # Chemin passé hors des arguments : le service ne lit que les arguments
    # donnés au test, pas ceux, réels, de ce processus.
    return subprocess.Popen([sys.executable, "-c", "import os,sys,time\nf=open(os.environ.pop('TIENT'),'rb')\nsys.stdout.write('ok\\n');sys.stdout.flush()\ntime.sleep(60)"],
                            stdout=subprocess.PIPE, text=True, env=dict(os.environ, TIENT=str(path)), cwd="/")


children = []
try:
    (work / "etc/winlux/parental").mkdir(parents=True)
    loader = SourceFileLoader("winlux_parental_charge", str(HERE / "winlux-parental.py"))
    spec = importlib.util.spec_from_loader(loader.name, loader)
    lib = importlib.util.module_from_spec(spec)
    loader.exec_module(lib)

    runtime = work / "usr/bin/winlux"
    runtime.parent.mkdir(parents=True)
    runtime.write_bytes(b"\x7fELF" + os.urandom(5000))
    home = work / "home/enfant"
    home.mkdir(parents=True)
    game = home / "jeu.exe"
    game.write_bytes(b"MZ" + os.urandom(7000))
    other = home / "calc.exe"
    other.write_bytes(b"MZ" + os.urandom(6000))
    # Ailleurs que là où le service chercherait le chemin Windows donné :
    # le runtime l'a ouvert par un nom que le service ne sait pas suivre.
    (home / "cachette").mkdir()
    renamed = home / "cachette" / "x.dat"
    shutil.copy(game, renamed)

    (work / "etc/winlux/parental/enfant.json").write_text(json.dumps({
        "enabled": True, "apps": [{"id": "exe:jeu.exe", "name": "Jeu"}]}))
    blocked = lib.blocked_ids(lib.load_config("enfant"))
    daemon = lib.Daemon()

    def run(pid, cmdline):
        cmdline = [str(a) for a in cmdline]
        return daemon.identify("enfant", pid, str(runtime), cmdline, lib.app_of(str(runtime), cmdline), blocked)

    # Empreinte du jeu apprise à son lancement normal.
    check(run(3990101, ["winlux", game]) == "exe:jeu.exe", "winlux jeu.exe : fermé, comme avant")

    child = holder(renamed); children.append(child); child.stdout.readline()
    check(run(child.pid, ["winlux", "\\\\localhost\\C$\\x.dat"]) == "exe:jeu.exe",
          "jeu renommé x.dat, lancé par un chemin UNC : reconnu au fichier ouvert")
    check(run(child.pid, ["winlux", "\\\\?\\C:\\Users\\enfant\\x.dat"]) == "exe:jeu.exe",
          "même jeu par un chemin « \\\\?\\ » : reconnu")

    # Fichier remplacé après le lancement : le processus garde l'ancien.
    swap = home / "devoirs.exe"
    shutil.copy(game, swap)
    child2 = holder(swap); children.append(child2); child2.stdout.readline()
    swap.unlink(); swap.write_bytes(other.read_bytes())
    check(run(child2.pid, ["winlux", swap]) == "exe:jeu.exe",
          "devoirs.exe remplacé par un programme permis après le lancement : le jeu chargé est reconnu")

    child3 = holder(other); children.append(child3); child3.stdout.readline()
    check(run(child3.pid, ["winlux", "\\\\localhost\\C$\\calc.exe"]) is None,
          "programme permis tenu ouvert : laissé tranquille")

    # #1578 : sortie redirigée vers un journal que son propriétaire ne peut
    # pas relire (0200), comme sur la CI complète : pas suspect.
    journal = work / "journal-ecriture-seule.log"
    with open(journal, "wb") as out:
        journal.chmod(0o200)
        out.write(b"x" * 4096); out.flush()
        child8 = subprocess.Popen([sys.executable, "-c", "import sys,time\nprint('ok',file=sys.stderr,flush=True)\ntime.sleep(60)"],
                                  stdout=out, stderr=subprocess.PIPE, text=True, cwd="/")
    children.append(child8); child8.stderr.readline()
    check(run(child8.pid, ["winlux", "\\\\localhost\\C$\\lecture.exe"]) is None,
          "journal en écriture seule, illisible : pas suspect, laissé tranquille (#1578)")
    journal.chmod(0o600)
    child4 = holder(runtime); children.append(child4); child4.stdout.readline()
    check(run(child4.pid, ["winlux", "\\\\localhost\\C$\\y.dat"]) is None,
          "le runtime lui-même parmi les fichiers ouverts : jamais pris pour le jeu")

    check(lib.loaded_files(3999999) == ([], False), "processus disparu : aucune erreur, rien de suspect")

    # Revue de sécurité de la PR 1535.
    # Nom bloqué d'un fichier ouvert, même sans empreinte lisible.
    hidden = home / "cachette" / "jeu.exe"
    hidden.write_bytes(b"MZ" + os.urandom(100))
    child5 = holder(hidden); children.append(child5); child5.stdout.readline()
    check(run(child5.pid, ["winlux", "\\\\localhost\\C$\\z.dat"]) == "exe:jeu.exe",
          "fichier ouvert nommé jeu.exe, contenu inconnu : fermé par son nom")
    # Descripteurs en masse : jamais un trou dans l'examen.
    lib.LOADED_FDS = 3
    child6 = holder(other); children.append(child6); child6.stdout.readline()
    check(run(child6.pid, ["winlux", "\\\\localhost\\C$\\w.dat"]) == "exe:jeu.exe",
          "plus de descripteurs que la borne : tenu pour suspect, fermé")
    lib.LOADED_FDS = 4096
    # Le bureau Winlux exempté seulement s'il ne tient pas le jeu ouvert.
    shell = work / "opt/winlux/tests/gui_demo.exe"
    shell.parent.mkdir(parents=True)
    shell.write_bytes(b"MZ" + os.urandom(9000))
    lib.SHELL_EXE_PATH = str(shell)
    child7 = holder(renamed); children.append(child7); child7.stdout.readline()
    check(run(child7.pid, ["winlux", shell]) == "exe:jeu.exe",
          "bureau Winlux en argument, jeu renommé ouvert : fermé")

    # Descripteur que root ne peut pas examiner (FUSE d'un compte) : suspect.
    real_stat = os.stat
    def denied(path, *args, **kwargs):
        if str(path).startswith(f"/proc/{child3.pid}/fd/"):
            raise PermissionError(13, "Permission denied")
        return real_stat(path, *args, **kwargs)
    lib.os.stat = denied
    try:
        verdict = run(child3.pid, ["winlux", "\\\\localhost\\C$\\v.dat"])
    finally:
        lib.os.stat = real_stat
    check(verdict == "exe:jeu.exe", "descripteur impossible à examiner : tenu pour suspect, fermé")
    real_listdir = os.listdir
    lib.os.listdir = lambda path: (_ for _ in ()).throw(PermissionError(13, "Permission denied"))
    try:
        check(lib.loaded_files(child3.pid) == ([], True), "liste des descripteurs illisible : suspect")
    finally:
        lib.os.listdir = real_listdir
    nothing = lib.Daemon()
    check(nothing.loaded_program("enfant", child3.pid, str(runtime), set()) is None,
          "aucun .exe bloqué pour le compte : rien n'est fermé, même suspect")

    main_rs = (ROOT / "runtime/src/main.rs").read_text()
    loader_rs = (ROOT / "runtime/src/loader.rs").read_text()
    check("loader::keep_next_open();" in main_rs and "if !source.keep_open()" in main_rs
          and "KEEP_NEXT_OPEN.swap" in loader_rs and "F_DUPFD_CLOEXEC" in loader_rs,
          "runtime : le fichier même que le chargeur projette reste ouvert (fermé à l'exec)")
finally:
    for child in children:
        child.kill()
        child.wait()
    shutil.rmtree(work, ignore_errors=True)

if failures:
    raise SystemExit(f"{len(failures)} échec(s)")
print("OK: contrôle parental : programme reconnu au fichier chargé (#1387)")
