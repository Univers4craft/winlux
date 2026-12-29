#!/usr/bin/env python3
"""Boutique, programmes Windows installés par un .exe (#152) : un
installateur fermé sans rien installer rend 0 ; la Boutique ne dit plus
« installé » (ni clé Uninstall ni raccourci nouveaux)."""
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

    # #152 : fermé par la croix, code 0, rien d'inscrit.
    behaviour.write_text("ferme")
    code, calls = store_run("install", "windows:local/sumatrapdf")
    ok(code == 12 and "local/sumatrapdf" not in state(),
       f"installateur fermé sans rien installer : pas « installé » ({code}, {state()})")
    ok("closed without installing" in message(), f"message « rien installé » ({message()!r})")

    # Installation réelle : la clé Uninstall est notée.
    behaviour.write_text("installe")
    code, calls = store_run("install", "windows:local/sumatrapdf")
    ok(code == 0 and state().get("local/sumatrapdf", {}).get("registered") == "SumatraPDF",
       f"installation réelle : installé, clé Uninstall notée ({code}, {state()})")


if failures:
    sys.exit(f"{len(failures)} échec(s)")
print("Boutique : installateur fermé sans rien installer (#152)")
