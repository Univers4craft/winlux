#!/usr/bin/env python3
"""Verrou d'installation du Store laissé par un Store arrêté (#1038).

Un `winlux-store install` arrêté par SIGTERM pendant qu'il attend la
confirmation ne passe pas par son `finally` : /run/winlux/store.lock restait
et toute installation suivante répondait « Une installation est déjà en
cours » jusqu'au redémarrage. Le verrou porte maintenant le PID de son
propriétaire ; un verrou dont le Store n'existe plus est repris.
"""
import os
from pathlib import Path
import runpy
import signal
import subprocess
import sys
import tempfile
import time

project = Path(__file__).resolve().parent.parent
store = project / "scripts/winlux-store.py"
failures = []


def check(cond, message):
    print(("OK   " if cond else "ÉCHEC ") + message)
    if not cond:
        failures.append(message)


def mock(bindir, name, body):
    path = bindir / name
    path.write_text("#!/bin/sh\n" + body)
    path.chmod(0o755)


with tempfile.TemporaryDirectory() as tmp:
    w = Path(tmp)
    root, home, bindir = w / "root", w / "home", w / "bin"
    for d in (root, home, bindir):
        d.mkdir()
    run = root / "run/winlux"
    env = {**os.environ, "WINLUX_CONTROL_ROOT": str(root), "HOME": str(home),
           "XDG_DATA_HOME": str(home / ".local/share"), "XDG_CACHE_HOME": str(home / ".cache"),
           "XDG_CONFIG_HOME": str(home / ".config"), "WINLUX_DRIVE_C": str(home),
           "WINLUX_STORE_CATALOG": str(project / "integration/store-catalog.txt"),
           "WINLUX_STORE_OFFLINE": "1", "LANG": "fr_FR.UTF-8", "WINLUX_LANG": "fr",
           "WINLUX_STORE_CONFIRM": str(bindir / "confirm"), "PATH": f"{bindir}:/usr/bin:/bin"}
    # L'installation attend (confirmation administrateur pour un compte
    # standard, apt-get pour root) : c'est là que le Store est arrêté.
    mock(bindir, "confirm", "sleep 60\n")
    mock(bindir, "apt-get", "sleep 60\n")
    mock(bindir, "apt-cache", "echo \"$2:\"; echo '  Candidate: 1.0-1'\n")
    for tool in ("apt", "dpkg-query", "winlux-root"):
        mock(bindir, tool, "exit 0\n")
    # Même chemin sous root et sous un compte : jamais le vrai sudo, pas de
    # relais root, et pkexec lance la commande simulée (apt-get ci-dessus).
    mock(bindir, "sudo", "exit 1\n")
    mock(bindir, "pkexec", 'exec "$@"\n')
    env["WINLUX_ROOT_SOCKET"] = str(w / "pas-de-relais.sock")

    def install():
        return subprocess.Popen([sys.executable, "-I", "-B", str(store), "install", "apt:geany"], env=env,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, start_new_session=True)

    first = install()
    deadline = time.monotonic() + 20
    while not (run / "store.lock").exists() and time.monotonic() < deadline and first.poll() is None:
        time.sleep(0.05)
    check((run / "store.lock").exists(), "la première installation prend le verrou")
    time.sleep(0.5)
    check(first.poll() is None, "la première installation attend encore (apt-get simulé)")
    try:
        os.killpg(first.pid, signal.SIGTERM)  # comme `timeout` ou une session fermée
    except ProcessLookupError:
        pass
    first.wait(10)
    check((run / "store.lock").exists(), "SIGTERM laisse le verrou derrière lui (cas de #1038)")

    # La seconde fois, tout répond tout de suite.
    mock(bindir, "confirm", "exit 0\n")
    mock(bindir, "apt-get", "exit 0\n")
    second = install()
    out, _ = second.communicate(timeout=60)
    progress = (run / "store-progress.txt").read_text(errors="replace") if (run / "store-progress.txt").exists() else ""
    check("déjà en cours" not in progress and second.returncode != 1,
          f"l'installation suivante démarre (code {second.returncode}) (#1038)")
    check(not (run / "store.lock").exists(), "le verrou est rendu à la fin de la seconde installation")

    # Un Store vivant garde son verrou ; un verrou tout juste créé, sans PID, aussi.
    os.environ["WINLUX_CONTROL_ROOT"] = str(root)
    m = runpy.run_path(str(store), run_name="verrou_test")
    lock = run / "store.lock"
    holder = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(30)", "winlux-store"])
    try:
        lock.mkdir(parents=True)
        (lock / "pid").write_text(f"{holder.pid}\n")
        check(not m["take_store_lock"](lock), "le verrou d'un Store vivant n'est pas repris (#1038)")
        check(m["store_lock_held"](lock), "un Store vivant tient le verrou")
    finally:
        holder.kill()
        holder.wait()
    check(m["take_store_lock"](lock), "le verrou d'un Store terminé est repris (#1038)")
    check((lock / "pid").read_text().strip() == str(os.getpid()), "le verrou repris porte le PID du nouveau propriétaire")
    import shutil
    shutil.rmtree(lock)
    lock.mkdir()
    check(m["store_lock_held"](lock), "un verrou sans PID tout juste créé est respecté")
    old = time.time() - 120
    os.utime(lock, (old, old))
    check(not m["store_lock_held"](lock), "un verrou sans PID vieux de deux minutes est périmé")

if failures:
    raise SystemExit(f"{len(failures)} échec(s)")
print("verrou du Store : OK")
