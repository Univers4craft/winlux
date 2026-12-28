#!/usr/bin/python3
"""#1375: a supervised account ran a blocked .exe by copying the runtime
(~/w jeu.exe) or by starting it through the loader
(/lib64/ld-linux-x86-64.so.2 /usr/bin/winlux jeu.exe). The process was seen
as bin:w or bin:ld-linux-x86-64.so.2 and never closed.

Fake root (WINLUX_PARENTAL_ROOT), no root and no real process: the pids do
not exist, so only the program path and the arguments are looked at.
"""
import importlib.util
import json
import os
import shutil
import sys
import tempfile
import time
from importlib.machinery import SourceFileLoader
from pathlib import Path

HERE = Path(__file__).resolve().parent
work = Path(tempfile.mkdtemp(prefix="winlux-parental-copie."))
os.environ["WINLUX_PARENTAL_ROOT"] = str(work)
os.environ["WINLUX_LANG"] = "fr"


def check(condition, message):
    if not condition:
        print("FAIL:", message, file=sys.stderr)
        sys.exit(1)
    print("  OK    ", message)


try:
    (work / "etc/winlux/parental").mkdir(parents=True)
    loader = SourceFileLoader("winlux_parental_copie", str(HERE / "winlux-parental.py"))
    spec = importlib.util.spec_from_loader(loader.name, loader)
    lib = importlib.util.module_from_spec(spec)
    loader.exec_module(lib)

    runtime = work / "usr/bin/winlux"
    runtime.parent.mkdir(parents=True)
    runtime.write_bytes(b"\x7fELF" + os.urandom(5000))
    ld = work / "usr/lib/x86_64-linux-gnu/ld-linux-x86-64.so.2"
    ld.parent.mkdir(parents=True)
    ld.write_bytes(b"\x7fELF" + os.urandom(300))
    sha = work / "usr/bin/sha256sum"
    sha.write_bytes(b"\x7fELF" + os.urandom(300))
    home = work / "home/enfant/j"
    home.mkdir(parents=True)
    copy = home / "w"
    shutil.copy(runtime, copy)
    game = home / "jeu.exe"
    game.write_bytes(b"MZ" + os.urandom(7000))
    other = home / "autre.exe"
    other.write_bytes(b"MZ" + os.urandom(6000))

    (work / "etc/winlux/parental/enfant.json").write_text(json.dumps({
        "enabled": True, "apps": [{"id": "exe:jeu.exe", "name": "Jeu"}]}))
    cfg = lib.load_config("enfant")
    blocked = lib.blocked_ids(cfg)
    daemon = lib.Daemon()

    def run(pid, exe, cmdline):
        return daemon.identify("enfant", pid, str(exe), [str(a) for a in cmdline],
                               lib.app_of(str(exe), [str(a) for a in cmdline]), blocked)

    check(run(3990001, runtime, ["winlux", game]) == "exe:jeu.exe", "winlux jeu.exe: closed, as before")
    check(run(3990002, copy, [copy, game]) == "exe:jeu.exe", "copy of the runtime (~/w jeu.exe): closed")
    check(run(3990003, ld, [ld, runtime, game]) == "exe:jeu.exe",
          "runtime started by the loader (ld-linux … winlux jeu.exe): closed")
    check(run(3990004, ld, [ld, copy, game]) == "exe:jeu.exe", "loader starting a copy of the runtime: closed")
    zpath = "Z:" + str(game).replace("/", "\\")
    check(run(3990005, copy, [copy, zpath]) == "exe:jeu.exe", "game given as a Z:\\ path: closed")
    renamed = home / "devoirs.dat"
    shutil.copy(game, renamed)
    check(run(3990006, copy, [copy, renamed]) == "exe:jeu.exe",
          "game renamed devoirs.dat, run by a copy of the runtime: recognised by its fingerprint")
    check(run(3990007, copy, [copy, other]) is None, "another, allowed .exe through a copy of the runtime: left alone")
    check(run(3990008, sha, [sha, game]) is None, "a system tool reading the game file (sha256sum jeu.exe): left alone")
    check(run(3990009, copy, [copy, "--version"]) is None, "copy of the runtime without a program: left alone")
    check(run(3990010, runtime, ["winlux", renamed, other]) == "exe:jeu.exe",
          "decoy: winlux devoirs.dat autre.exe (the game first, an allowed .exe after it): closed")
    check(run(3990011, copy, [copy, "C:\\j\\JEU.EXE"]) == "exe:jeu.exe", "game given as a C:\\ path, other case: closed")
    check(run(3990012, copy, [copy, str(home / "parti.exe"), str(home / "jeu.exe.old")]) is None,
          "missing files and look-alike names: left alone")
    gone = home / "jeu.exe"
    check(run(3990013, copy, [copy, str(home / "sub" / "jeu.exe")]) == "exe:jeu.exe",
          "game file already gone or unreadable: still closed by its name")
    check(run(3990002, copy, [copy, game]) == "exe:jeu.exe", "same process seen again: still closed (no cached no)")
    check(daemon.identify("enfant", 3990014, "", [], lib.app_of("", []), blocked) is None,
          "process without program or arguments (zombie): no error, left alone")
    check(run(3990015, copy, ["", game]) == "exe:jeu.exe", "copy of the runtime started with an empty argv[0]: closed")
    check(run(3990016, ld, [ld, runtime, other]) is None and run(3990017, copy, [copy, other]) is None,
          "fingerprint of the runtime or the loader never learnt as the game's: other .exe left alone")
    shell = work / "opt/winlux/tests/gui_demo.exe"
    shell.parent.mkdir(parents=True)
    shell.write_bytes(b"MZ" + os.urandom(9000))
    odd = home / "a\\b.dat"
    shutil.copy(game, odd)
    check(run(3990020, copy, [copy, odd]) == "exe:jeu.exe", "game renamed to a Linux name holding a backslash: closed")
    started = time.monotonic()
    run(3990021, copy, [copy] + [str(other)] * 5000)
    check(time.monotonic() - started < 2, "5000 arguments: examined within the cap, no stall")
    check(run(3990022, copy, [copy] + ["x"] * 300 + [game]) == "exe:jeu.exe",
          "game hidden after 300 padding arguments: still closed by its name")
    check(run(3990018, runtime, ["winlux", shell]) is None, "the real desktop program: never closed")
    check(run(3990019, runtime, ["winlux", shell, game]) == "exe:jeu.exe",
          "desktop program given the blocked game as an argument (decoy): closed")
finally:
    shutil.rmtree(work, ignore_errors=True)
