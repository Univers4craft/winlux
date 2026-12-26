#!/usr/bin/python3
"""No password-less root shell when the desktop or the boot fails (#234).

/init used to run `/bin/sh` as root on /dev/console (the serial port when
console=ttyS0 comes last) whenever Xorg, the session or the boot recovery
failed, and left the last frame of the sign-in screen on the display.
Now `failure_stop` opens that shell only with winlux.debug=1 (or in the CI
test boots); otherwise it shows the rescue screen, or a message on the
console when there is no display. The rescue screen offers its root
terminal only with winlux.debug=1 too.

    python3 -B scripts/test-init-no-root-shell.py
"""
from pathlib import Path
import importlib.util
import os
import re
import signal
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parent.parent
build = (ROOT / "scripts/build-live-iso.sh").read_text(encoding="utf-8")
init = build[build.index("cat >\"$stage/init\" <<'INIT'"):]
init = init[:init.index("\nINIT\n")]

# ── Static: the only bare shell is the one gated inside failure_stop ────────
shells = [number for number, line in enumerate(init.splitlines()) if line.strip() == "/bin/sh"]
assert len(shells) == 1, f"bare /bin/sh outside failure_stop: {len(shells)}"
start = init.index("failure_stop() {")
function = init[start:init.index("\n}\n", start) + 3]
assert "/bin/sh" in function and "winlux\\.(debug|smoke|native-smoke)=1" in function
# Display and session failures go through the #3148 helpers (xorg_recover,
# session_failed, display_unavailable), which never open a shell either.
assert init.count("failure_stop") >= 4, "every other failure branch goes through failure_stop"
assert "session_failed" in init and "display_unavailable() {" in init, "three quick session exits: rescue screen"
assert init.index("failure_stop() {") < init.index("winlux-update --boot)"), "defined before its first use"
print("init: the only root shell is inside failure_stop, every failure branch calls it")

# ── Behaviour of failure_stop, with stand-ins for busybox and the screen ────
with tempfile.TemporaryDirectory(prefix="init-shell.") as temporary:
    work = Path(temporary)
    cmdline = work / "cmdline"
    calls = work / "rescue-calls"
    rescue = work / "rescue"
    rescue.write_text(f"#!/bin/sh\necho \"$DISPLAY $*\" >>{calls}\nexit 0\n")
    rescue.chmod(0o755)
    body = (function.replace("/proc/cmdline", str(cmdline))
            .replace("/bin/busybox ", "")
            .replace("/usr/bin/winlux-rescue-screen", str(rescue))
            .replace("/run/winlux/rescue-screen.log", str(work / "rescue.log"))
            .replace("        /bin/sh\n", "        echo ROOT-SHELL\n"))

    def run(line, xorg_pid="", argument=""):
        cmdline.write_text(line + "\n")
        calls.unlink(missing_ok=True)
        script = f"{body}\nxorg_pid={xorg_pid}\nfailure_stop {argument}\necho RETURNED\n"
        try:
            result = subprocess.run(["sh", "-c", script], capture_output=True, text=True, timeout=3)
            return result.stdout, True
        except subprocess.TimeoutExpired as expired:
            return (expired.stdout or b"").decode(), False

    for line in ("BOOT_IMAGE=/boot/vmlinuz winlux.debug=1 quiet", "console=ttyS0 winlux.smoke=1",
                 "winlux.native-smoke=1"):
        out, returned = run(line)
        assert returned and "ROOT-SHELL" in out and "RETURNED" in out, (line, out)
    out, returned = run("root=UUID=x console=tty1 console=ttyS0,115200n8 quiet winlux.interactive=1",
                        xorg_pid=str(os.getpid()), argument="/run/winlux/session-camille.log")
    assert not returned and "ROOT-SHELL" not in out, "no shell on a normal boot"
    shown = calls.read_text().splitlines()
    assert len(shown) >= 2 and shown[0] == ":0 /run/winlux/session-camille.log", shown
    print("normal boot, display up: rescue screen (again if it closes), never a shell")
    # Restart / Shut down signal PID 1; the trap must run while the screen is open.
    rescue.write_text("#!/bin/sh\nexec sleep 30\n")
    cmdline.write_text("quiet\n")
    script = f"{body}\ntrap 'echo TRAPPED; exit 0' TERM\nxorg_pid={os.getpid()}\nfailure_stop\n"
    shell = subprocess.Popen(["sh", "-c", script], stdout=subprocess.PIPE, text=True, start_new_session=True)
    time.sleep(1)
    shell.terminate()
    try:
        out, _ = shell.communicate(timeout=5)
    except subprocess.TimeoutExpired:
        shell.kill()
        raise AssertionError("the reboot signal waits for the rescue screen to close")
    assert "TRAPPED" in out, out
    try:
        os.killpg(shell.pid, signal.SIGKILL)  # the stand-in screen left behind
    except ProcessLookupError:
        pass
    print("Restart on the rescue screen: the init trap runs at once")
    out, returned = run("root=UUID=x console=tty1 console=ttyS0 quiet winlux.debug=10")
    assert not returned and "ROOT-SHELL" not in out and "Winlux secours" in out and not calls.exists(), out
    print("normal boot, no display: a message on the console and nothing else (winlux.debug=10 is not winlux.debug=1)")

# ── Rescue screen: terminal only on a debug boot, extra logs shown ──────────
spec = importlib.util.spec_from_file_location("rescue", ROOT / "scripts/winlux-rescue-screen.py")
screen = importlib.util.module_from_spec(spec)
spec.loader.exec_module(screen)
with tempfile.TemporaryDirectory(prefix="rescue.") as temporary:
    work = Path(temporary)
    (work / "cmdline").write_text("quiet winlux.interactive=1\n")
    assert not screen.debug_boot(work / "cmdline")
    (work / "cmdline").write_text("quiet winlux.debug=1\n")
    assert screen.debug_boot(work / "cmdline")
    assert not screen.debug_boot(work / "missing")
    log = work / "session.log"
    log.write_text("one\nlast line\n")
    screen.LOGS = ()
    assert screen.log_tail(extra=[str(log)]).endswith("last line")
source = (ROOT / "scripts/winlux-rescue-screen.py").read_text(encoding="utf-8")
assert re.search(r"command = terminal_command\(\) if debug_boot\(\) else None", source)
print("rescue screen: root terminal only with winlux.debug=1, session log shown")
print("test-init-no-root-shell : OK")
