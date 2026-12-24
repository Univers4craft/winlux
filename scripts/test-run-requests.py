#!/usr/bin/env python3
"""Requests left in /run/winlux (world-writable) only count when root or the
desktop account wrote them.

Any other account could log the open session off, applications included,
by writing "logoff-session" to /run/winlux/session-action. The init now
reads session-action and update-action through run_request(), which drops a
file written by anyone else.
"""
import os
import re
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
text = (ROOT / "scripts/build-live-iso.sh").read_text(encoding="utf-8")
start = text.index("run_request() {")
function = text[start:text.index("\n}\n", start) + 3]

assert "busybox cat /run/winlux/session-action" not in text
assert "busybox cat /run/winlux/update-action" not in text
assert text.count('request=$(run_request session-action "$user_uid")') == 1
assert text.count("request=$(run_request session-action)") == 1
assert text.count("update=$(run_request update-action)") == 2

with tempfile.TemporaryDirectory() as tmp:
    body = function.replace("/run/winlux/", tmp + "/").replace("/bin/busybox ", "")
    me = str(os.getuid())

    def ask(name, uid=""):
        script = body + f'\nrun_request {name} {uid}\n'
        return subprocess.run(["sh", "-c", script], capture_output=True, text=True, check=True).stdout

    request = Path(tmp) / "session-action"
    request.write_text("logoff-session\n")
    assert ask("session-action", me) == "logoff-session\n"
    assert request.exists()
    if me != "0":
        # Written by another account than the desktop's: ignored and removed.
        assert ask("session-action", "4242") == ""
        assert not request.exists()
    link = Path(tmp) / "update-action"
    link.symlink_to(request)
    assert ask("update-action") == ""
    assert ask("missing") == ""
print("test-run-requests : OK")
