#!/usr/bin/env python3
"""#1383: keyboards are never readable by the input group.

Every account is in the input group (gamepads, mice for games). A keyboard
open to that group would let any account, a child's included, read what
others type, passwords included. Checks:
- the udev rule 72 makes keyboards (not gamepads) root:root 0600 when plugged;
- the init's permission loop does the same at boot, and still gives mice and
  gamepads to the input group;
- the runtime takes raw keyboard input from the display server.
"""
import os
import re
import stat
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
rule = (ROOT / "integration/72-winlux-clavier-prive.rules").read_text(encoding="utf-8")
lines = [line for line in rule.splitlines() if line and not line.startswith("#")]
assert rule.startswith("# Winlux (#"), "rule header"
assert len(lines) == 1, lines
line = lines[0]
for part in ('SUBSYSTEM=="input"', 'KERNEL=="event*"', 'ENV{ID_INPUT_KEYBOARD}=="1"',
             'ENV{ID_INPUT_JOYSTICK}!="1"', 'GROUP="root"', 'MODE="0600"'):
    assert part in line, part
iso = (ROOT / "scripts/build-live-iso.sh").read_text(encoding="utf-8")
assert '"$stage/usr/lib/udev/rules.d/72-winlux-clavier-prive.rules"' in iso

# The boot loop, run on fake nodes (regular files) with a fake udevadm.
block = re.search(r"\n    for node in /dev/input/js\* /dev/input/event\*; do\n.*?\n    done 2>/dev/null\n", iso, re.S)
assert block, "init permission loop not found"
work = Path(tempfile.mkdtemp(prefix="winlux-clavier."))
dev = work / "input"
dev.mkdir()
props = {"event0": "ID_INPUT_KEY=1", "event1": "ID_INPUT=1\nID_INPUT_KEYBOARD=1",
         "event2": "ID_INPUT_MOUSE=1", "event3": "ID_INPUT_KEYBOARD=1\nID_INPUT_JOYSTICK=1",
         "event4": "", "event5": "ID_INPUT_KEYBOARD=1\nID_INPUT_MOUSE=1", "event6": "ID_INPUT_TOUCHPAD=1",
         "js0": ""}
for name in props:
    (dev / name).write_text("")
    os.chmod(dev / name, 0o666)
(work / "udevadm").write_text("#!/bin/sh\ncase \"$5\" in\n" + "".join(
    f"  */{name}) printf '%s\\n' '{value}' | sed 's/\\\\n/\\n/g' ;;\n".replace("{value}", value.replace("\n", "\\n"))
    for name, value in props.items()) + "esac\n")
os.chmod(work / "udevadm", 0o755)
script = (block.group(0)
          .replace("/dev/input/", f"{dev}/")
          .replace("/usr/bin/udevadm", str(work / "udevadm"))
          .replace("/bin/busybox chown root:root", "true")
          .replace("/bin/busybox chgrp input", "true")
          .replace("/bin/busybox ", "")
          .replace("test -c", "test -f"))
subprocess.run(["sh", "-c", script], check=True)
mode = {name: stat.S_IMODE(os.stat(dev / name).st_mode) for name in props}
# Keyboards, unknown devices and udev failures: root only (fail closed).
for name in ("event0", "event1", "event4", "event5"):
    assert mode[name] == 0o600, (name, mode)
for name in ("event2", "event3", "event6", "js0"):
    assert mode[name] == 0o660, (name, mode)

rawinput = (ROOT / "runtime/src/dlls/rawinput.rs").read_text(encoding="utf-8")
gui = (ROOT / "runtime/src/dlls/gui.rs").read_text(encoding="utf-8")
assert "pub fn x_key(" in rawinput and "rawinput::x_key(x11_keycode, down)" in gui
print("test-clavier-prive: OK (keyboards root-only at boot and when plugged, mice and gamepads kept, raw keys from X)")
