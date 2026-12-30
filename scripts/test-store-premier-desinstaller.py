#!/usr/bin/env python3
"""Boutique (#153) : le premier « Désinstaller » d'un programme Windows
installé par la Boutique avec un installateur .exe lance son désinstalleur
inscrit au registre, au lieu d'oublier l'entrée sans rien faire."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

project = Path(__file__).resolve().parent.parent
store = project / "scripts/winlux-store.py"
failures = []


def ok(cond, label):
    print(("OK    " if cond else "ÉCHEC ") + label)
    if not cond:
        failures.append(label)


with tempfile.TemporaryDirectory() as tmp:
    w = Path(tmp)
    home, bindir, run = w / "home", w / "bin", w / "run"
    for d in (home, bindir, run):
        d.mkdir()
    log, programs, behaviour = w / "log", w / "programmes.txt", w / "comportement"
    programs.write_text("")
    installer = w / "setup.exe"
    installer.write_bytes(b"MZ installateur")
    digest = hashlib.sha256(installer.read_bytes()).hexdigest()
    catalog = w / "windows.json"
    catalog.write_text(json.dumps({"apps": [
        {"id": "sumatrapdf", "name": "SumatraPDF", "version": "3.6.1", "publisher": "Krzysztof Kowalczyk",
         "installer": {"url": installer.as_uri(), "sha256": digest}}]}))
    conf = home / ".config/winlux/store-sources.d"
    conf.mkdir(parents=True)
    (conf / "local.json").write_text(json.dumps({"id": "local", "name": "Catalogue local", "file": str(catalog)}))
    # Runtime simulé : l'installateur inscrit le programme seulement si
    # « comportement » vaut « installe » ; --setup --remove l'efface.
    (bindir / "winlux").write_text(f"""#!/bin/sh
printf 'winlux %s\\n' "$*" >> '{log}'
case "$1 $2" in
  "--setup --programs") cat '{programs}'; echo done=1; exit 0 ;;
  "--setup --remove") : > '{programs}'; exit 0 ;;
esac
case "$1" in
  *.exe) if [ "$(cat '{behaviour}')" = installe ]; then
           printf 'app=SumatraPDF\\tSumatraPDF\\t3.6.1\\tKrzysztof Kowalczyk\\t9000\\t20261218\\tnsis\\n' > '{programs}'
         fi ;;
esac
exit 0
""")
    (bindir / "winlux").chmod(0o755)
    env = {"PATH": f"{bindir}:/usr/bin:/bin", "HOME": str(home), "WINLUX_DRIVE_C": str(home),
           "XDG_DATA_HOME": str(home / ".local/share"), "XDG_CACHE_HOME": str(home / ".cache"),
           "XDG_CONFIG_HOME": str(home / ".config"), "WINLUX_STORE_RUN": str(run),
           "WINLUX_STORE_CONFIRM": "/bin/true", "WINLUX_CONTROL_ROOT": str(w / "root"), "WINLUX_LANG": "en"}
    statefile = home / ".local/share/winlux/store-state.json"

    def store_run(*args):
        log.write_text("")
        r = subprocess.run([sys.executable, "-I", "-B", str(store), *args], env=env,
                           capture_output=True, text=True, timeout=120)
        return r.returncode, log.read_text().splitlines()

    def state():
        return json.loads(statefile.read_text()).get("windows", {}) if statefile.is_file() else {}

    def message():
        path = run / "store-progress.txt"
        return path.read_text() if path.is_file() else ""

    # Installé par la Boutique (store-state.json sans désinstalleur), inscrit au registre.
    statefile.parent.mkdir(parents=True, exist_ok=True)
    statefile.write_text(json.dumps({"windows": {"local/sumatrapdf": {"version": "3.6.1", "name": "SumatraPDF"}}}))
    programs.write_text("app=SumatraPDF\tSumatraPDF\t3.6.1\tKrzysztof Kowalczyk\t9000\t20261218\tnsis\n")

    # #153 : le premier Désinstaller lance le désinstalleur inscrit.
    code, calls = store_run("remove", "windows:local/sumatrapdf")
    ok(code == 0 and "winlux --setup --remove SumatraPDF" in calls,
       f"premier Désinstaller : désinstalleur du programme lancé ({code}, {calls})")
    ok("local/sumatrapdf" not in state() and programs.read_text() == "",
       f"programme retiré et entrée oubliée ({state()})")

if failures:
    sys.exit(f"{len(failures)} échec(s)")
print("Boutique : premier Désinstaller effectif (#153)")
