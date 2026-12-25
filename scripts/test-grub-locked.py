#!/usr/bin/env python3
"""Installed-disk GRUB menu: entries boot without a password, but nobody can
edit them ("e") or open the GRUB console ("c").

Without the lock, anyone at the keyboard could add init=/bin/sh to the kernel
line and get a root shell. `set superusers` names an account that has no
password, so the editor and the console refuse everyone; `--unrestricted`
keeps every entry bootable. winlux-boot-menu.sh adds the lock to existing
installs, unless /etc/winlux/grub-unlocked exists.
"""
import os
import re
import shutil
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LOCK = 'set superusers="winlux-verrou"'


def check_cfg(text, where):
    assert text.count(LOCK) == 1, where
    assert "password_pbkdf2" not in text and "\npassword " not in text, where
    first = re.search(r"^\s*(menuentry|if|search)\s", text, re.M)
    assert text.index(LOCK) < first.start(), where
    entries = re.findall(r'^\s*menuentry "[^"]*"[^\n]*', text, re.M)
    assert entries, where
    for line in entries:
        assert "--unrestricted" in line, (where, line)


# Writers of a new grub.cfg (sources: f-strings and heredocs).
for script in ("scripts/winlux-installer.py", "scripts/install.sh"):
    text = (ROOT / script).read_text(encoding="utf-8")
    assert text.count(LOCK) == 1, script
    for line in re.findall(r'^\s*(?:\w+ = f"""|\{\w+\})?menuentry "[^"]*"[^\n]*', text, re.M):
        assert "--unrestricted" in line, (script, line)
reset = (ROOT / "scripts/winlux-reset.py").read_text(encoding="utf-8")
installed = reset[reset.index("def installed_grub_cfg") if "def installed_grub_cfg" in reset else 0:]
assert reset.count(LOCK) == 1
for name in ("Windows", "Winlux Desktop", "Winlux diagnostic", "Winlux secours (restauration ou console)"):
    assert re.search(r'menuentry "%s" --unrestricted' % re.escape(name), reset), name

# Upgrade of an existing install.
OLD = """set default=0
set winlux_efi_args=
if [ "${grub_platform}-${grub_cpu}" = "efi-i386" ]; then
    set winlux_efi_args=no5lvl
fi
set timeout=1
set timeout_style=hidden
menuentry "Winlux Desktop" {
    search --no-floppy --fs-uuid 1234 --set=root
    linux /boot/vmlinuz root=UUID=1234 rw init=/init quiet loglevel=3 vt.global_cursor_default=0 winlux.interactive=1
}
menuentry "Winlux diagnostic" --hotkey=d {
    linux /boot/vmlinuz root=UUID=1234 rw init=/init console=ttyS0,115200n8
}
menuentry "Winlux secours (restauration ou console)" --hotkey=s {
    linux /boot/vmlinuz root=UUID=1234 rw winlux.recovery=1
}
"""
with tempfile.TemporaryDirectory() as tmp:
    cfg = Path(tmp) / "grub.cfg"
    env = dict(os.environ, WINLUX_GRUB_CFG=str(cfg), WINLUX_GRUB_UNLOCKED=str(Path(tmp) / "unlocked"))
    cfg.write_text(OLD)
    subprocess.run(["sh", str(ROOT / "scripts/winlux-boot-menu.sh")], env=env, check=True, capture_output=True)
    locked = cfg.read_text()
    check_cfg(locked, "upgraded")
    if shutil.which("grub-script-check"):
        subprocess.run(["grub-script-check", str(cfg)], check=True)
    subprocess.run(["sh", str(ROOT / "scripts/winlux-boot-menu.sh")], env=env, check=True, capture_output=True)
    assert cfg.read_text() == locked, "second run changes nothing"
    # An administrator can lift the lock.
    (Path(tmp) / "unlocked").touch()
    subprocess.run(["sh", str(ROOT / "scripts/winlux-boot-menu.sh")], env=env, check=True, capture_output=True)
    assert LOCK not in cfg.read_text()
print("test-grub-locked : OK")
