#!/usr/bin/python3
"""reboot, poweroff, halt et shutdown passent par winlux-power (#2273).

Sur Ubuntu, systemd-sysv fait de ces commandes des liens vers systemctl ; notre
shim systemctl ne regardait pas son nom d'appel et affichait son usage. On
appelle ici le shim sous chacun de ces noms, avec un faux winlux-power qui
note ses arguments : seul un arrêt immédiat doit l'appeler.
"""
import os
from pathlib import Path
import subprocess
import tempfile

shim = Path(__file__).resolve().with_name("winlux-systemctl.sh")

with tempfile.TemporaryDirectory() as temp:
    temp = Path(temp)
    tools = temp / "bin"
    tools.mkdir()
    calls = temp / "calls.txt"
    fake = tools / "winlux-power"
    fake.write_text(f'#!/bin/sh\nprintf "%s\\n" "$*" >>"{calls}"\n')
    fake.chmod(0o755)
    for name in ("reboot", "poweroff", "halt", "shutdown", "systemctl"):
        (tools / name).symlink_to(shim)
    env = dict(os.environ, PATH=f"{tools}:{os.environ['PATH']}")

    def run(*argv):
        calls.unlink(missing_ok=True)
        result = subprocess.run([str(tools / argv[0]), *argv[1:]], env=env, capture_output=True,
                                text=True, timeout=20)
        called = calls.read_text().splitlines() if calls.exists() else []
        return result, called

    expected = {
        ("reboot",): ["execute reboot"],
        ("reboot", "-f"): ["execute reboot"],
        ("poweroff",): ["execute poweroff"],
        ("poweroff", "--reboot"): ["execute reboot"],
        ("halt",): ["execute poweroff"],
        ("halt", "-p"): ["execute poweroff"],
        ("shutdown", "-r", "now"): ["execute reboot"],
        ("shutdown", "-h", "now"): ["execute poweroff"],
        ("shutdown", "now", "maintenance"): ["execute poweroff"],
        ("systemctl", "reboot"): ["execute reboot"],
        ("systemctl", "poweroff"): ["execute poweroff"],
        ("systemctl", "halt"): ["execute poweroff"],
    }
    for argv, want in expected.items():
        result, called = run(*argv)
        assert "Usage: systemctl" not in result.stdout + result.stderr, (argv, result)
        assert result.returncode == 0 and called == want, (argv, result, called)

    # Rien ne doit s'éteindre : journal wtmp seul, arrêt différé, annulation, option inconnue.
    for argv in (("reboot", "-w"), ("shutdown",), ("shutdown", "-r", "+5"), ("shutdown", "-h", "22:00"),
                 ("shutdown", "-c"), ("reboot", "--zz")):
        result, called = run(*argv)
        assert called == [], (argv, result, called)
        assert argv == ("reboot", "-w") or result.returncode != 0, (argv, result)

    # Refus de winlux-power (mise à jour en cours) : le code de retour remonte.
    fake.write_text('#!/bin/sh\necho "Une mise à jour est en cours." >&2\nexit 1\n')
    result, _ = run("reboot")
    assert result.returncode == 1 and "mise à jour" in result.stderr, result

print("test-systemctl-power : OK (reboot, poweroff, halt, shutdown, systemctl reboot)")

# #183 : le shim doit arriver dans le paquet winlux-desktop, détourné de
# systemd ; sinon stage-apt-root l'écarte (fichier du paquet systemd) et
# l'image comme les mises à jour gardent le vrai systemctl.
import runpy as _runpy
_apt = _runpy.run_path(str(shim.with_name("stage-apt-root.py")), run_name="test_183")
assert "usr/bin/systemctl" in _apt["DIVERTED"] and _apt["winlux_path"]("usr/bin/systemctl"), "systemctl non détourné (#183)"
print("OK: systemctl détourné dans winlux-desktop (#183)")


# #183 : un service démarré ne garde pas la sortie de l'appelant. Avant, dash
# sauvegardait la sortie d'origine en fd 10 et le démon la gardait : qui lisait
# la sortie de « systemctl start » (apt et son Post-Invoke, la Boutique)
# attendait jusqu'à l'arrêt du service.
import time as _time
with tempfile.TemporaryDirectory() as _temp:
    _temp = Path(_temp)
    (_temp / "units").mkdir(); (_temp / "run").mkdir()
    _copy = _temp / "systemctl"
    _copy.write_text(shim.read_text()
                     .replace('UNIT_DIRS="/etc/systemd/system /usr/lib/systemd/system /lib/systemd/system /run/systemd/system"',
                              f'UNIT_DIRS="{_temp}/units"')
                     .replace('ENABLED_DIR="/etc/winlux/services-enabled"', f'ENABLED_DIR="{_temp}/enabled"')
                     .replace('RUN_DIR="/run/winlux/services"', f'RUN_DIR="{_temp}/run"')
                     .replace('LOG_DIR="/run/winlux"', f'LOG_DIR="{_temp}"'))
    _copy.chmod(0o755)
    (_temp / "units/essai.service").write_text("[Service]\nType=simple\nExecStart=/bin/sleep 30\n")
    _start = _time.monotonic()
    _out = subprocess.run(["sh", "-c", f'"{_copy}" start essai.service | cat'], capture_output=True, text=True, timeout=20)
    _took = _time.monotonic() - _start
    _pid = int((_temp / "run/essai.pid").read_text())
    try:
        assert _took < 5, f"systemctl start a bloqué la lecture de sa sortie ({_took:.1f} s, #183)"
        # env puis sh -c « exec » : le même pid devient le service.
        for _ in range(40):
            if Path(f"/proc/{_pid}/cmdline").read_bytes().split(b"\0")[0] == b"/bin/sleep": break
            _time.sleep(0.05)
        assert Path(f"/proc/{_pid}/cmdline").read_bytes().split(b"\0")[0] == b"/bin/sleep", "pid noté : pas celui du service"
        _fds = set()
        for _fd in os.listdir(f"/proc/{_pid}/fd"):
            try: _fds.add(os.readlink(f"/proc/{_pid}/fd/{_fd}"))
            except FileNotFoundError: pass
        assert not any(fd.startswith("pipe:") for fd in _fds), _fds
    finally:
        os.kill(_pid, 9)
print("OK: service démarré sans garder la sortie de l'appelant (#183)")

# Même règle pour un service « forking » (démon qui se détache lui-même).
with tempfile.TemporaryDirectory() as _temp:
    _temp = Path(_temp)
    (_temp / "units").mkdir(); (_temp / "run").mkdir()
    _copy = _temp / "systemctl"
    _copy.write_text(shim.read_text()
                     .replace('UNIT_DIRS="/etc/systemd/system /usr/lib/systemd/system /lib/systemd/system /run/systemd/system"',
                              f'UNIT_DIRS="{_temp}/units"')
                     .replace('ENABLED_DIR="/etc/winlux/services-enabled"', f'ENABLED_DIR="{_temp}/enabled"')
                     .replace('RUN_DIR="/run/winlux/services"', f'RUN_DIR="{_temp}/run"')
                     .replace('LOG_DIR="/run/winlux"', f'LOG_DIR="{_temp}"'))
    _copy.chmod(0o755)
    (_temp / "fork.sh").write_text(f'#!/bin/sh\nsleep 30 &\necho $! > "{_temp}/forked.pid"\n')
    (_temp / "fork.sh").chmod(0o755)
    (_temp / "units/fourche.service").write_text(f"[Service]\nType=forking\nExecStart={_temp}/fork.sh\n")
    try:
        subprocess.run(["sh", "-c", f'"{_copy}" start fourche.service | cat'], capture_output=True, text=True, timeout=10)
    finally:
        if (_temp / "forked.pid").exists(): os.kill(int((_temp / "forked.pid").read_text()), 9)
print("OK: service « forking » sans la sortie de l'appelant (#183)")
