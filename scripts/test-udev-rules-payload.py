#!/usr/bin/env python3
"""Règles udev des manettes et de l'éclairage livrées par les mises à jour (#396).

Une mise à jour ne livre jamais /etc : les règles 70 et 71 vont dans
/usr/lib/udev/rules.d, et l'init retire les anciennes copies que nous avions
posées dans /etc (elles masqueraient la version livrée), jamais une règle
écrite à la main.
"""
from pathlib import Path
import re
import subprocess
import tempfile

root = Path(__file__).resolve().parent.parent
iso = (root / "scripts/build-live-iso.sh").read_text()
for rule in ("70-winlux-manettes.rules", "71-winlux-eclairage.rules", "72-winlux-clavier-prive.rules",
             "73-winlux-hid-clavier-prive.rules"):
    assert f'"$stage/usr/lib/udev/rules.d/{rule}"' in iso, rule
    assert f'"$stage/etc/udev/rules.d/{rule}"' not in iso, rule
    assert (root / "integration" / rule).read_text().startswith("# Winlux (#"), rule

block = re.search(r"\nfor rule in 70-winlux-manettes\.rules.*?\ndone\n", iso, re.S).group(0)
tmp = Path(tempfile.mkdtemp())
etc, lib = tmp / "etc/udev/rules.d", tmp / "usr/lib/udev/rules.d"
etc.mkdir(parents=True)
lib.mkdir(parents=True)
for rule in ("70-winlux-manettes.rules", "71-winlux-eclairage.rules", "72-winlux-clavier-prive.rules"):
    (lib / rule).write_text((root / "integration" / rule).read_text())
(etc / "70-winlux-manettes.rules").write_text("# Winlux (#271) : ancienne version\n")
(etc / "71-winlux-eclairage.rules").write_text("# règle écrite à la main\nSUBSYSTEM==\"hidraw\"\n")
script = block.replace("/etc/udev", f"{tmp}/etc/udev").replace("/usr/lib/udev", f"{tmp}/usr/lib/udev").replace("/bin/busybox ", "")
subprocess.run(["sh", "-c", script], check=True)
assert not (etc / "70-winlux-manettes.rules").exists()
assert (etc / "71-winlux-eclairage.rules").exists()
print("test-udev-rules-payload : OK (règles 70/71 dans /usr/lib, anciennes copies retirées, règle locale gardée)")
