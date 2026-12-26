#!/usr/bin/python3
"""Recovery menu: an administrator password before the terminal and the reset (#235).

The "Winlux secours" boot entry runs winlux-recovery.sh as root with no
session. Its terminal used to open a root shell for anyone at the keyboard,
and "Reset this PC" could erase every account. Both now ask for an
administrator account of this PC first (winlux-recovery-auth).

    python3 -B scripts/test-recovery-auth.py
"""
from pathlib import Path
import os
import runpy
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parent.parent
helper = ROOT / "scripts/winlux-recovery-auth.py"
auth = runpy.run_path(str(helper), run_name="recovery_auth")

with tempfile.TemporaryDirectory(prefix="recovery-auth.") as temporary:
    root = Path(temporary)
    (root / "etc").mkdir()
    sha = lambda password, salt: auth["crypt"](password, f"$6${salt}$")
    shadow = {
        "root": "!",
        "damien": sha("bon-mot", "aaaa"),
        "camille": sha("camille-mot", "bbbb"),
        "sansmot": "",
        "bloque": "!" + sha("x", "cccc"),
    }
    (root / "etc/group").write_text("root:x:0:\nsudo:x:27:damien,sansmot,bloque\nusers:x:100:camille\n")
    (root / "etc/shadow").write_text("".join(f"{user}:{value}:20000:0:99999:7:::\n" for user, value in shadow.items()))
    env = dict(os.environ, WINLUX_RECOVERY_ROOT=str(root), WINLUX_RECOVERY_DELAY="0")

    def check(user, password):
        return subprocess.run([sys.executable, "-I", str(helper), "check", user], input=password + "\n",
                              text=True, env=env).returncode

    assert subprocess.run([sys.executable, "-I", str(helper), "admins"], capture_output=True, text=True,
                          env=env).stdout.split() == ["damien", "sansmot", "bloque"]
    assert check("damien", "bon-mot") == 0, "administrator with the right password"
    assert check("damien", "mauvais") == 1, "wrong password"
    assert check("camille", "camille-mot") == 1, "standard account, even with its right password"
    assert check("root", "") == 1 and check("root", "!") == 1, "locked root is never accepted"
    assert check("bloque", "x") == 1, "locked administrator"
    assert check("sansmot", "") == 0 and check("sansmot", "x") == 1, "administrator without a password"
    assert check("inconnu", "") == 1
    print("winlux-recovery-auth: administrators only, locked accounts never, root only as a last resort")

    # No personal administrator: root, with a real password, is the one accepted.
    (root / "etc/group").write_text("root:x:0:\nsudo:x:27:\n")
    (root / "etc/shadow").write_text(f"root:{sha('racine', 'dddd')}:20000::::::\n")
    assert check("root", "racine") == 0 and check("root", "autre") == 1
    print("without a personal administrator, root with its password")

    # The menu: options 3 (terminal) and 7 (reset) go through admin_ok.
    menu = (ROOT / "scripts/winlux-recovery.sh").read_text(encoding="utf-8")
    terminal = menu[menu.index("rescue_terminal() {"):]
    assert terminal.splitlines()[1].strip() == "admin_ok || return 1", "terminal asks first"
    assert "7) admin_ok && reset_pc ;;" in menu
    assert "\n        3) rescue_terminal ;;" in menu
    function = menu[menu.index("admin_ok() {"):menu.index("\n}\n", menu.index("admin_ok() {")) + 3]
    fake = root / "auth"
    fake.write_text(f"#!/bin/sh\nexec {sys.executable} -I {helper} \"$@\"\n")
    fake.chmod(0o755)
    body = function.replace("/usr/bin/winlux-recovery-auth", str(fake))
    script = ("msg() { echo \"$*\"; }\nwarn() { echo \"! $*\"; }\nt() { echo \"$1\"; }\n" + body +
              "if admin_ok; then echo SHELL; else echo REFUSED; fi\n")

    def menu_run(typed):
        return subprocess.run(["sh", "-c", script], input=typed, capture_output=True, text=True, env=env,
                              timeout=20).stdout

    assert "SHELL" in menu_run("root\nracine\n")
    out = menu_run("root\nmauvais\n")
    assert "REFUSED" in out and "auth_bad" in out and "SHELL" not in out
    assert "REFUSED" in menu_run("")
    assert "[root]" in menu_run("\nracine\n") and "SHELL" in menu_run("\nracine\n"), "Enter picks the first administrator"
    print("recovery menu: terminal and reset only after an administrator password")

# The initramfs around the menu: no way out to a root shell without winlux.debug=1.
menu = (ROOT / "scripts/winlux-recovery.sh").read_text(encoding="utf-8")
assert "trap '' INT QUIT TSTP" in menu, "Ctrl+C does not leave the menu"
assert "5) power_now reboot ;;" in menu and "6) power_now poweroff ;;" in menu, "restart from the chroot"
assert 'busybox "$1" -f' in menu and "/proc/sysrq-trigger" in menu
live = (ROOT / "scripts/winlux-live-init.sh").read_text(encoding="utf-8")
fail = live[live.index("fail() {"):live.index("\n}\n", live.index("fail() {"))]
assert "winlux.debug=1" in fail and fail.index("winlux.debug=1") < fail.index('exec "$B" sh')
recovery = live[live.index('if test "$recovery" = 1; then'):]
recovery = recovery[:recovery.index("\nelse\n")]
after_menu = recovery[recovery.index("winlux-recovery.sh\n"):]
assert after_menu.splitlines()[1].strip() == '"$B" sync' and after_menu.splitlines()[2].strip() == '"$B" reboot -f', \
    "the machine restarts when the menu ends"
assert "trap '' INT QUIT TSTP" in recovery
assert '2) test "$debug" = 1 &&' in recovery and "read -r choice || choice=3" in recovery
import re
for line in live.splitlines():
    if re.search(r'(^|[;{] *)"\$B" sh\b', line.strip()) or line.strip().startswith('exec "$B" sh'):
        assert "debug" in line or 'exec "$B" sh; fi' in line, line
print("initramfs: no console after the menu, Ctrl+C ignored, failures keep a message (shell with winlux.debug=1)")

build = (ROOT / "scripts/build-live-iso.sh").read_text(encoding="utf-8")
assert 'install -m 755 "$root/scripts/winlux-recovery-auth.py" "$stage/usr/bin/winlux-recovery-auth"' in build
print("test-recovery-auth : OK")
