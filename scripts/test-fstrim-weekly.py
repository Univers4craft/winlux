#!/usr/bin/python3
"""Weekly TRIM of the installed system (#1219): the init block, run on fakes.

The block from build-live-iso.sh runs with a fake fstrim, a fixed date and
no sleeps: first run trims and stamps, a run a day later does nothing, a run
eight days later trims again, a stamp in the future (clock reset) trims, and
the live session (no install-config.json) never starts the loop.
"""
import os
import pathlib
import re
import subprocess
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
build = (ROOT / "scripts/build-live-iso.sh").read_text(encoding="utf-8")
init = build[build.index('cat >"$stage/init" <<'):]
match = re.search(r"^if test -e /etc/winlux/install-config.json && test -x /usr/sbin/fstrim; then\n.*?^fi\n",
                  init, re.S | re.M)
assert match, "init : pas de TRIM hebdomadaire"
block = match.group(0)
assert "gamemode_active" in block and "nice -n 19" in block and "604800" in block

with tempfile.TemporaryDirectory() as tmp:
    tmp = pathlib.Path(tmp)
    (tmp / "etc/winlux").mkdir(parents=True)
    (tmp / "usr/sbin").mkdir(parents=True)
    (tmp / "var/log").mkdir(parents=True)
    calls = tmp / "calls"
    fstrim = tmp / "usr/sbin/fstrim"
    fstrim.write_text(f"#!/bin/sh\necho \"$@\" >>{calls}\necho '/: 1 GiB trimmed'\n")
    fstrim.chmod(0o755)

    def run(now, installed=True):
        cfg = tmp / "etc/winlux/install-config.json"
        if installed:
            cfg.write_text("{}")
        elif cfg.exists():
            cfg.unlink()
        code = (block.replace("/etc/", f"{tmp}/etc/").replace("/usr/sbin/", f"{tmp}/usr/sbin/")
                .replace("/var/", f"{tmp}/var/").replace(") &\nfi", ")\nfi"))
        code = code.replace("/bin/busybox sleep 21600", "break").replace("/bin/busybox sleep 900", ":")
        code = code.replace("/bin/busybox date +%s", f"echo {now}").replace("/bin/busybox ", "")
        subprocess.run(["sh", "-c", "gamemode_active() { false; }\n" + code], check=True, timeout=20)
        return calls.read_text().count("-a -v") if calls.exists() else 0

    day = 86400
    start = 1_800_000_000
    assert run(start) == 1, "premier passage : TRIM"
    assert (tmp / "var/lib/winlux/fstrim.stamp").read_text().strip() == str(start)
    assert "trimmed" in (tmp / "var/log/winlux-fstrim.log").read_text()
    assert run(start + day) == 1, "un jour après : rien"
    assert run(start + 8 * day) == 2, "huit jours après : TRIM"
    (tmp / "var/lib/winlux/fstrim.stamp").write_text(str(start + 400 * day))
    assert run(start + 9 * day) == 3, "horloge revenue en arrière : TRIM, la semaine repart"
    (tmp / "var/lib/winlux/fstrim.stamp").write_text("abîmé")
    assert run(start + 10 * day) == 4, "date illisible : TRIM"
    (tmp / "var/lib/winlux/fstrim.stamp").unlink()
    assert run(start + 20 * day, installed=False) == 4, "session live : jamais de TRIM"
print("TRIM hebdomadaire : premier passage, une fois par semaine, horloge en arrière, jamais en live (#1219)")
