#!/usr/bin/python3
"""Host name set before the services start (#1372).

avahi-daemon reads the host name once; without this, NetworkManager set it
too late and the PC announced itself as none.local. The block of
winlux-system-services is run with /proc and /etc moved to a scratch folder.
"""
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parent.parent
source = (ROOT / "scripts/winlux-system-services.sh").read_text()
start = source.index("# Nom de la machine (#1372)")
end = source.index("# Fin du nom de la machine.")
block = source[start:end]
services = source[end:]
failures = []


def ok(condition, label):
    print(("OK   " if condition else "FAIL ") + label)
    if not condition:
        failures.append(label)


ok(source.index("# Fin du nom de la machine.") < source.index("avahi-daemon --no-rlimits"),
   "host name set before avahi-daemon starts")
ok(source.index("# Fin du nom de la machine.") < source.index("if test -x /usr/sbin/NetworkManager"),
   "host name set before NetworkManager starts")


def run(kernel, etc):
    with tempfile.TemporaryDirectory() as d:
        k = Path(d) / "hostname-kernel"
        e = Path(d) / "hostname-etc"
        k.write_text(kernel)
        if etc is not None:
            e.write_text(etc)
        script = block.replace("/proc/sys/kernel/hostname", str(k)).replace("/etc/hostname", str(e))
        r = subprocess.run(["sh", "-eu", "-c", script], capture_output=True, text=True, timeout=10)
        return r.returncode, k.read_text().strip()


ok(run("(none)\n", "limites-01\n") == (0, "limites-01"), "(none) replaced by /etc/hostname")
ok(run("\n", "pc-salon") == (0, "pc-salon"), "empty name replaced, /etc/hostname without newline")
ok(run("deja-pose\n", "autre\n") == (0, "deja-pose"), "a name already set is kept")
ok(run("(none)\n", None) == (0, "(none)"), "no /etc/hostname: nothing changed, no error")
ok(run("(none)\n", "a b;reboot\n") == (0, "(none)"), "invalid name ignored")
ok(run("(none)\n", "-x\n") == (0, "(none)"), "name starting with a dash ignored")

if failures:
    raise SystemExit(f"{len(failures)} failure(s)")
