#!/usr/bin/env python3
"""#1385: the keyboard interface of a hidraw node stays root-only.

Rules 70 and 71 open the hidraw nodes of some vendors to the input group;
rule 73 closes the ones whose HID report descriptor is a keyboard or keypad.
"""
import subprocess
import sys
import tempfile
from importlib.machinery import SourceFileLoader
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
helper = ROOT / "scripts/winlux-hid-clavier.py"
mod = SourceFileLoader("winlux_hid_clavier", str(helper)).load_module()

BOOT_KEYBOARD = bytes([0x05, 0x01, 0x09, 0x06, 0xA1, 0x01, 0x05, 0x07, 0x19, 0xE0, 0x29, 0xE7, 0x15, 0x00,
                       0x25, 0x01, 0x75, 0x01, 0x95, 0x08, 0x81, 0x02, 0xC0])
KEYPAD = bytes([0x05, 0x01, 0x09, 0x07, 0xA1, 0x01, 0xC0])
EXTENDED = bytes([0x0B, 0x06, 0x00, 0x01, 0x00, 0xA1, 0x01, 0xC0])          # Usage 0x00010006 in 4 bytes
GAMEPAD = bytes([0x05, 0x01, 0x09, 0x05, 0xA1, 0x01, 0x05, 0x09, 0x19, 0x01, 0x29, 0x10, 0xC0])
MOUSE = bytes([0x05, 0x01, 0x09, 0x02, 0xA1, 0x01, 0x09, 0x01, 0xA1, 0x00, 0xC0, 0xC0])
VENDOR = bytes([0x06, 0x00, 0xFF, 0x09, 0x01, 0xA1, 0x01, 0x15, 0x00, 0x26, 0xFF, 0x00, 0x75, 0x08,
                0x95, 0x40, 0x09, 0x02, 0x81, 0x02, 0xC0])
NESTED = bytes([0x06, 0x00, 0xFF, 0x09, 0x01, 0xA1, 0x01, 0x05, 0x01, 0x09, 0x06, 0xA1, 0x02, 0xC0, 0xC0])
COMBO = VENDOR + BOOT_KEYBOARD
RECEIVER = bytes([0x06, 0x00, 0xFF, 0x09, 0x01, 0xA1, 0x01, 0x05, 0x07, 0x75, 0x08, 0x95, 0x06, 0x81, 0x00, 0xC0])
PUSHPOP = bytes([0x05, 0x01, 0x09, 0x05, 0xA1, 0x01, 0xA4, 0x06, 0x00, 0xFF, 0x09, 0x20, 0x81, 0x02, 0xB4,
                 0x09, 0x30, 0x81, 0x02, 0xC0])                                              # a second top-level collection

for name, desc, want in (("boot keyboard", BOOT_KEYBOARD, True), ("keypad", KEYPAD, True),
                         ("4-byte usage", EXTENDED, True), ("gamepad", GAMEPAD, False), ("mouse", MOUSE, False),
                         ("vendor lighting interface", VENDOR, False),
                         ("keyboard collection inside a vendor collection", NESTED, True),
                         ("keyboard-page input inside a vendor collection", RECEIVER, True),
                         ("Push/Pop around a vendor page", PUSHPOP, False), ("Pop without Push", b"\xb4", True),
                         ("vendor collection then keyboard", COMBO, True), ("empty", b"", False),
                         ("truncated", BOOT_KEYBOARD[:5], True)):
    assert mod.is_keyboard(desc) is want, name
    print("  OK    ", name, "->", "root only" if want else "open")

work = Path(tempfile.mkdtemp(prefix="winlux-hid."))
(work / "rd").write_bytes(GAMEPAD)
out = subprocess.run([sys.executable, "-IS", str(helper), str(work / "rd")], capture_output=True, text=True).stdout
assert out.strip() == "WINLUX_HID_KEYBOARD=0", out
out = subprocess.run([sys.executable, "-IS", str(helper), str(work / "absent")], capture_output=True, text=True).stdout
assert out.strip() == "WINLUX_HID_KEYBOARD=1", "unreadable descriptor fails closed"
print("  OK     unreadable descriptor -> root only")

rule = (ROOT / "integration/73-winlux-hid-clavier-prive.rules").read_text(encoding="utf-8")
assert 'IMPORT{program}="/usr/lib/winlux/winlux-hid-clavier /sys%p/device/report_descriptor"' in rule
assert 'ENV{WINLUX_HID_KEYBOARD}!="0", GROUP="root", MODE="0600"' in rule, "deny unless the helper said 0"
assert rule.index('ENV{WINLUX_HID_KEYBOARD}=""') < rule.index("IMPORT{program}"), "stale value reset first"
assert 'DRIVERS=="logitech-djreceiver", GROUP="root", MODE="0600"' in rule, "keyboard-multiplexing receivers"
assert 'KERNELS=="*:31E3:*", GROUP="root", MODE="0600"' in rule, "analog keyboards report keys on a vendor page"
iso = (ROOT / "scripts/build-live-iso.sh").read_text(encoding="utf-8")
assert '"$root/scripts/winlux-hid-clavier.py" "$stage/usr/lib/winlux/winlux-hid-clavier"' in iso
assert helper.read_text().startswith("#!/usr/bin/python3 -IS\n")
print("test-hid-clavier: OK")
