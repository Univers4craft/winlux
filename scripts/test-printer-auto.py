#!/usr/bin/python3
"""#165 : une imprimante USB branchée reçoit sa file d'impression toute seule.

winlux-printer-auto est lancé avec de faux lpinfo, lpstat et lpadmin :
- une imprimante USB PostScript sans pilote dédié reçoit une file avec le
  pilote générique, et devient l'imprimante par défaut (seule imprimante) ;
- une imprimante dont CUPS connaît le pilote (--device-id) le reçoit ;
- une imprimante qui a déjà sa file, une imprimante réseau ou sans pilote
  ne sont pas touchées ; une seconde imprimante ne change pas le défaut ;
- la règle udev vise les interfaces USB de classe imprimante et l'image
  installe la règle et le script ; le démarrage en fait une passe."""
import os
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
failures = []


def check(condition, label):
    print(("OK   " if condition else "ÉCHEC ") + label)
    if not condition:
        failures.append(label)


LPINFO_V = """Device: uri = usb://Acme/Laser%20PS?serial=1
        class = direct
        info = Acme Laser PS
        make-and-model = Acme Laser PS
        device-id = MFG:Acme;MDL:Laser PS;CMD:POSTSCRIPT,PJL;
        location =
Device: uri = usb://Brand/Ink%20500?serial=2
        class = direct
        info = Brand Ink 500
        make-and-model = Brand Ink 500
        device-id = MFG:Brand;MDL:Ink 500;CMD:BRAND;
Device: uri = usb://Old/Thing?serial=3
        class = direct
        info = Old Thing
        make-and-model = Unknown
        device-id = MFG:Old;MDL:Thing;CMD:ESC;
Device: uri = usb://Kept/One?serial=4
        class = direct
        info = Kept One
        make-and-model = Kept One
        device-id = MFG:Kept;CMD:POSTSCRIPT;
Device: uri = socket://192.168.1.20
        class = network
        info = Network printer
        make-and-model = Net PS
        device-id = CMD:POSTSCRIPT;
"""


def scenario(existing_default):
    with tempfile.TemporaryDirectory() as work:
        work = Path(work)
        bin_dir = work / "bin"
        bin_dir.mkdir()
        calls = work / "calls"
        (work / "lpinfo-v").write_text(LPINFO_V)
        tools = {
            "lpinfo": f"""#!/bin/sh
echo "lpinfo $*" >>{calls}
case "$*" in
  *-v*) cat {work}/lpinfo-v ;;
  *--device-id*Brand*) echo 'brand/ink500.ppd Brand Ink 500' ;;
  *--device-id*) ;;
  *-m*) echo 'drv:///sample.drv/generic.ppd Generic PostScript Printer'; echo 'drv:///sample.drv/generpcl.ppd Generic PCL Laser Printer' ;;
esac
""",
            "lpstat": f"""#!/bin/sh
case "$1" in
  -r) echo 'scheduler is running' ;;
  -v) {'echo "device for Kept_One: usb://Kept/One?serial=4"' if existing_default else ':'} ;;
  -p) {'echo "printer Kept_One is idle.  enabled since now";' if existing_default else ''} cat {work}/added 2>/dev/null || true ;;
  -d) {'echo "system default destination: Kept_One"' if existing_default else 'echo "no system default destination"'} ;;
esac
""",
            "lpadmin": f"""#!/bin/sh
echo "lpadmin $*" >>{calls}
if test "$1" = -p; then echo "printer $2 is idle." >>{work}/added; fi
""",
        }
        for name, body in tools.items():
            (bin_dir / name).write_text(body)
            (bin_dir / name).chmod(0o755)
        env = dict(os.environ, PATH=f"{bin_dir}:{os.environ['PATH']}")
        run = subprocess.run([sys.executable, "-B", str(ROOT / "scripts/winlux-printer-auto.py"), "--now"],
                             env=env, capture_output=True, text=True, timeout=60)
        return run, [line for line in calls.read_text().splitlines() if line.startswith("lpadmin")]


run, admin = scenario(existing_default=True)
check(run.returncode == 0, f"passe terminée ({run.returncode}, {run.stderr.strip()[-200:]})")
check(any("-p Acme_Laser_PS -E -v usb://Acme/Laser%20PS?serial=1 -m drv:///sample.drv/generic.ppd" in line for line in admin),
      "PostScript sans pilote dédié : file avec le pilote générique")
check(any("-v usb://Brand/Ink%20500?serial=2 -m brand/ink500.ppd" in line for line in admin), "pilote connu de CUPS choisi")
check(not any("Old/Thing" in line or "Kept/One" in line or "socket://" in line for line in admin),
      "sans pilote, déjà en file ou réseau : rien n'est fait")
check(not any(line.startswith("lpadmin -d") for line in admin), "une imprimante existait déjà : défaut inchangé")
check("aucun pilote installé pour « Old Thing »" in run.stderr, "absence de pilote notée au journal")

# Seule imprimante de la machine : elle devient celle par défaut.
LPINFO_V = LPINFO_V.split("Device: uri = usb://Brand")[0]
run, admin = scenario(existing_default=False)
check(admin[-1:] == ["lpadmin -d Acme_Laser_PS"] and len(admin) == 2,
      f"seule imprimante de la machine : elle devient celle par défaut ({admin})")

rule = (ROOT / "integration/native/udev/70-winlux-usb-printer.rules").read_text()
check('ENV{INTERFACE}=="7/1/*"' in rule and "setsid -f /usr/lib/winlux/winlux-printer-auto" in rule,
      "règle udev : interface USB d'imprimante, script détaché")
stage = (ROOT / "scripts/stage-desktop-components.sh").read_text()
check("70-winlux-usb-printer.rules" in stage and "/usr/lib/winlux/winlux-printer-auto" in stage, "image : règle et script installés")
services = (ROOT / "scripts/winlux-system-services.sh").read_text()
check("winlux-printer-auto --boot" in services, "démarrage : une passe pour l'imprimante déjà branchée")
if failures:
    raise SystemExit(1)
print("OK: imprimante USB configurée toute seule (#165)")
