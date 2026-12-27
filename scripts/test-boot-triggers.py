#!/usr/bin/env python3
"""First boot after an update: dpkg triggers run in the background.

The A/B slot is installed with --no-triggers and its caches rebuilt by
winlux-ab, so the first boot only replayed shared-mime-info and
desktop-file-utils triggers, 40 to 60 s with only the logo on screen. A
half-installed package is still configured before the desktop.
"""
import os
import runpy
import stat
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
tool = runpy.run_path(str(ROOT / "scripts/winlux-update-apt.py"), run_name="winlux_update_apt")
only = tool["only_triggers_pending"]

with tempfile.TemporaryDirectory() as tmp:
    fake = Path(tmp) / "dpkg-query"
    def states(*values):
        fake.write_text("#!/bin/sh\nprintf '%s\\n' " + " ".join(values) + "\n")
        fake.chmod(fake.stat().st_mode | stat.S_IEXEC)
    os.environ["PATH"] = tmp + os.pathsep + os.environ["PATH"]
    states("'installed bash'", "'triggers-pending shared-mime-info'", "'triggers-awaited winlux-desktop'", "'config-files ancien'")
    assert only() is True
    states("'installed bash'", "'triggers-pending shared-mime-info'", "'half-configured winlux-desktop'")
    assert only() is False, "half-configured package: configure before the desktop"
    states("'installed bash'", "'config-files ancien'")
    assert only() is False, "nothing pending"
    states("'installed bash'", "'unpacked winlux-desktop'")
    assert only() is False
    states("'installed bash'", "'triggers-pending libc-bin'")
    assert only() is False, "ldconfig (libc-bin) runs before the desktop (#1268)"

source = (ROOT / "scripts/winlux-update-apt.py").read_text(encoding="utf-8")
assert "if audit and only_triggers_pending() and triggers_later():" in source
assert '["dpkg", "--triggers-only", "--pending"]' in source and "start_new_session=True" in source
print("test-boot-triggers : OK")
