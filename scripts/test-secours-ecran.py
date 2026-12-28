#!/usr/bin/env python3
"""Le menu de secours s'affiche à l'écran, pas seulement sur le port série (#1391).

Les entrées de secours passent `console=tty1 console=ttyS0` : /dev/console est
alors le port série. On exécute le bloc de secours de winlux-live-init.sh avec
un faux /dev/tty1 et un faux /dev/console, et on regarde où le menu écrit et
d'où il lit sa réponse.
"""
import os
import pty
import select
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
INIT = (HERE / "winlux-live-init.sh").read_text()
failures = []


def check(condition, message):
    if not condition:
        failures.append(message)
        print("ÉCHEC :", message)


start = INIT.index("trap '' INT QUIT TSTP")
end = INIT.index("if test -f /newroot/usr/share/winlux/winlux-recovery.sh", start)
block = INIT[start:end]
check("exec <\"$tty\" >\"$tty\" 2>&1" in block, "le menu n'est pas redirigé vers l'écran avant le chroot")
PROBE = '\necho "MENU"\nread -r choix\necho "choix=$choix"\n'


def run_block(tty1, console):
    """Le bloc réel, avec les chemins des périphériques remplacés."""
    snippet = block.replace("/dev/tty1", tty1).replace("/dev/console", console)
    return subprocess.Popen(["sh", "-c", snippet + PROBE], stdin=subprocess.DEVNULL,
                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def read_all(fd, until, timeout=5):
    out, deadline = b"", time.monotonic() + timeout
    while until not in out and time.monotonic() < deadline:
        ready, _, _ = select.select([fd], [], [], 0.2)
        if ready:
            try:
                out += os.read(fd, 4096)
            except OSError:
                break
    return out.decode(errors="replace")


with tempfile.TemporaryDirectory() as tmp:
    # Un vrai terminal (pty) tient lieu d'écran : « test -c » le reconnaît.
    master, slave = pty.openpty()
    screen = os.ttyname(slave)
    console = Path(tmp) / "console"
    console.write_text("")
    proc = run_block(screen, str(console))
    shown = read_all(master, b"MENU")
    os.write(master, b"1\n")
    shown += read_all(master, b"choix=1")
    proc.wait(timeout=10)
    check("MENU" in shown and "choix=1" in shown, f"menu absent de l'écran ou réponse non lue : {shown!r}")
    check("MENU" not in console.read_text(), "le menu part encore sur le port série")
    check("tty1" in console.read_text(), "le port série ne dit pas où est le menu")
    os.close(master)
    os.close(slave)

    # Sans écran (pas de tty1), le menu reste sur /dev/console.
    master, slave = pty.openpty()
    proc = run_block(str(Path(tmp) / "absent"), os.ttyname(slave))
    shown = read_all(master, b"MENU")
    os.write(master, b"2\n")
    shown += read_all(master, b"choix=2")
    proc.wait(timeout=10)
    check("choix=2" in shown, f"sans écran, le menu n'est plus sur la console : {shown!r}")
    os.close(master)
    os.close(slave)

if failures:
    sys.exit(1)
print("menu de secours sur l'écran : OK")
