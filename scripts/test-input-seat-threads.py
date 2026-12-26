#!/usr/bin/env python3
"""Siège, sur le vrai /proc (#1453) : un descripteur tenu par un fil qui a sa
propre table (unshare CLONE_FILES), ou par un processus dont le fil principal
est sorti, est trouvé par holders() et son programme arrêté par kill_holder().
Un fichier ordinaire tient lieu d'appareil. Lancé par test-input-seat.py."""
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import time

assert "WINLUX_SEAT_ROOT" not in os.environ
seat = runpy.run_path(str(Path(__file__).resolve().parent / "winlux-seat.py"), run_name="seat_threads")
CHILD = """
import ctypes, os, sys, threading, time
path, mode = sys.argv[1], sys.argv[2]
ready = threading.Event()
def worker():
    if mode == "unshare":
        os.unshare(os.CLONE_FILES)
    fd = os.open(path, os.O_RDONLY)
    ready.set()
    time.sleep(60)
threading.Thread(target=worker, daemon=True).start()
ready.wait()
print("prêt", flush=True)
if mode == "zombie":
    ctypes.CDLL(None).pthread_exit(None)
time.sleep(60)
"""
with tempfile.NamedTemporaryFile() as handle:
    target = os.path.realpath(handle.name)
    for mode in ("shared", "unshare", "zombie"):
        child = subprocess.Popen([sys.executable, "-c", CHILD, target, mode], stdout=subprocess.PIPE, text=True)
        try:
            assert child.stdout.readline().strip() == "prêt"
            time.sleep(0.3)
            hits = [h for h in seat["holders"]([target]) if h[0] == child.pid]
            if mode == "shared":
                # Fil qui partage la table du processus : kcmp le dit, il n'est
                # vu qu'une fois, dans la table du processus (révocable).
                assert [type(h[2]) for h in hits] == [int], (mode, hits)
                continue
            assert len(hits) == 1 and isinstance(hits[0][2], tuple), (mode, hits)
            pid, _uids, fd, path = hits[0]
            assert os.readlink(seat["fd_link"](pid, fd)) == target
            # Arrêt par le pidfd du processus, fil principal sorti compris.
            assert seat["kill_holder"](pid, fd, path, lambda uids: uids) is True, mode
            child.wait(timeout=10)
        finally:
            if child.poll() is None:
                child.kill()
                child.wait(timeout=10)
print("test-input-seat-threads : ok")
