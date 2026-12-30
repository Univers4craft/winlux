#!/usr/bin/python3
"""#332 : winlux-native-session ne se greffe pas sur l'écran d'un autre bureau.

La fonction display_taken du script est extraite et lancée avec un faux
wmctrl : un gestionnaire de fenêtres étranger arrête la session (code 3,
message clair) ; le nôtre (pid noté et vivant), aucun gestionnaire, ou
WINLUX_SESSION_FORCE=1 la laissent continuer."""
import os
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
source = (ROOT / "scripts/winlux-native-session.sh").read_text(encoding="utf-8")
start = source.index("display_taken() {")
end = source.index("if display_taken; then exit 3; fi") + len("if display_taken; then exit 3; fi")
block = source[start:end]
first_x = min(source.index(word) for word in ('"$wm" --sm-disable', "xsettingsd -c", "/usr/bin/picom --config"))
assert end < first_x, "la vérification doit précéder le premier client X"
failures = []


def run(name, pid=None, force=False):
    with tempfile.TemporaryDirectory() as work:
        work = Path(work)
        fake = work / "wmctrl"
        fake.write_text("#!/bin/sh\n" + (f"echo 'Name: {name}'\necho 'Class: N/A'\n" if name else
                                          "echo 'Cannot get window manager information properties' >&2\nexit 1\n"))
        fake.chmod(0o755)
        (work / "run").mkdir()
        if pid is not None:
            (work / "run/window-manager.pid").write_text(f"{pid}\n")
        script = (block.replace("/usr/bin/wmctrl", str(fake)).replace("/run/winlux/", str(work / "run") + "/")
                  + "\necho continue\n")
        env = dict(os.environ, DISPLAY=":0", WINLUX_SESSION_FORCE="1" if force else "0")
        return subprocess.run(["sh", "-c", script], env=env, capture_output=True, text=True)


def check(condition, label):
    print(("OK   " if condition else "ÉCHEC ") + label)
    if not condition:
        failures.append(label)


foreign = run("Muffin")
check(foreign.returncode == 3 and "Muffin" in foreign.stderr and "continue" not in foreign.stdout,
      f"autre bureau sur l'écran : session non lancée ({foreign.returncode}, {foreign.stderr.strip()[:80]})")
stale = run("Openbox", pid=999999)
check(stale.returncode == 3, "pid noté mais mort : le gestionnaire présent n'est pas le nôtre")
ours = run("Openbox", pid=os.getpid())
check(ours.returncode == 0 and "continue" in ours.stdout, "notre openbox encore là (relance) : la session continue")
empty = run(None)
check(empty.returncode == 0 and "continue" in empty.stdout, "écran sans gestionnaire : la session continue")
forced = run("Muffin", force=True)
check(forced.returncode == 0 and "continue" in forced.stdout, "WINLUX_SESSION_FORCE=1 : passe outre")
if failures:
    raise SystemExit(1)
print("OK: session refusée sur l'écran d'un autre bureau (#332)")
