#!/usr/bin/env python3
"""Restore points survive a power cut during their creation (#223).

A point is built in a hidden folder and renamed once synced; list and status
skip points whose meta/id is missing or empty; restore refuses an incomplete
point and any point holding an empty account file, before copying anything.
"""
import os, subprocess, sys, tempfile
from pathlib import Path

tool = Path(__file__).resolve().parent / "winlux-restore.sh"

def run(directory, *args):
    env = dict(os.environ, WINLUX_RESTORE_DIR=str(directory))
    return subprocess.run(["sh", str(tool), *args], capture_output=True, text=True, env=env)

with tempfile.TemporaryDirectory() as temporary:
    root = Path(temporary)
    # What a power cut left on the test VM: files created, contents not yet on disk.
    cut = root / "rp-20261218-235112"
    for name in ("config/etc/passwd", "config/etc/shadow", "config/etc/group", "meta/id", "meta/name", "meta/date"):
        (cut / name).parent.mkdir(parents=True, exist_ok=True); (cut / name).write_text("")
    leftover = root / ".partial-rp-20261218-235500"; (leftover / "meta").mkdir(parents=True)

    assert run(root, "list").stdout.strip() == "RESTORE_EMPTY"
    assert "count=0" in run(root, "status").stdout
    refused = run(root, "restore", cut.name)
    assert refused.returncode == 1 and "RESTORE_INCOMPLETE" in refused.stderr, refused

    # meta/id present but an empty account file: still refused.
    (cut / "meta/id").write_text(cut.name + "\n")
    refused = run(root, "restore", cut.name)
    assert refused.returncode == 1 and "RESTORE_INCOMPLETE /etc/passwd" in refused.stderr, refused

    created = run(root, "create", "Avant Winlux v9.9.9")
    assert created.returncode == 0 and "RESTORE_CREATED" in created.stdout, created
    point = created.stdout.split("id=")[1].split()[0]
    assert (root / point / "meta/id").read_text().strip() == point
    assert (root / point / "config/etc/passwd").stat().st_size > 0
    assert not leftover.exists() and not list(root.glob(".partial-*"))
    listing = run(root, "list").stdout.strip().splitlines()
    assert len(listing) == 2 and any(line.startswith(point + "|Avant Winlux v9.9.9|") for line in listing), listing

    assert run(root, "delete", cut.name).returncode == 0 and not cut.exists()

print("OK: restore points are atomic, incomplete ones are hidden and never restored")
