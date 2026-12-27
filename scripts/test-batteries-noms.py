#!/usr/bin/env python3
"""Batteries trouvées quel que soit leur nom (#1304).

La barre des tâches, les réglages rapides, les widgets et la détection du
matériel ne cherchaient que /sys/class/power_supply/BAT* : une batterie
nommée CMB0 (certains portables) ou axp288_fuel_gauge (tablettes Intel Atom)
était ignorée, la barre annonçait « Alimentation secteur ». On vérifie sur
un faux sysfs :

1. CMB0 (type Battery) est vue par la barre, les réglages rapides et les
   widgets ;
2. la batterie d'une souris sans fil (hidpp, scope Device) n'est jamais
   prise pour celle de la machine, ni pour un secteur branché ;
3. les scripts shell (winlux-hw-detect.sh) la trouvent aussi.
"""
import os
import runpy
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent
failures = 0


def ok(condition, message):
    global failures
    print(("ok   " if condition else "ECHEC ") + message)
    if not condition:
        failures += 1


def supply(root, name, **values):
    folder = root / name
    folder.mkdir(parents=True)
    for key, value in values.items():
        (folder / key).write_text(f"{value}\n")


work = Path(tempfile.mkdtemp(prefix="wlx-batteries-"))
try:
    ps = work / "sys/class/power_supply"
    supply(ps, "AC", type="Mains", online=0)
    supply(ps, "CMB0", type="Battery", scope="System", capacity=42, status="Discharging")
    supply(ps, "hidpp_battery_0", type="Battery", scope="Device", online=1, capacity=80, status="Discharging")

    os.environ["WINLUX_POWER_SUPPLY"] = str(ps)
    tray = runpy.run_path(str(SCRIPTS / "winlux-tray.py"), run_name="winlux_tray")
    _body, tooltip, identity, shown = tray["battery_part"]()
    ok(shown and identity == "battery-42", f"barre : CMB0 vue sur batterie ({identity}, {tooltip})")
    ok("42" in tooltip and "branchée" not in tooltip,
       "barre : la souris sans fil (online=1) ne fait pas croire à un secteur branché")
    ok([p.parent.name for p in tray["system_batteries"](ps)] == ["CMB0"],
       "barre : la batterie de la souris (scope Device) est écartée")

    os.environ["WINLUX_SYS_ROOT"] = str(work)
    for name in ("winlux-popup.py", "winlux-widgets.py", "winlux-phone.py"):
        text = (SCRIPTS / name).read_text()
        ok("BAT*" not in text and 'startswith("BAT")' not in text, f"{name} : plus de recherche limitée à BAT*")
        ok("def system_batteries(" in text, f"{name} : même règle que la barre (type Battery, hors scope Device)")

    # Même règle dans les scripts shell : on exécute la boucle de
    # winlux-hw-detect.sh sur le faux sysfs.
    detect = (SCRIPTS / "winlux-hw-detect.sh").read_text()
    start = detect.index("bat_found=0")
    end = detect.index("BATTERY_PRESENT=yes")
    loop = detect[start:end].replace("/sys/class/power_supply", str(ps))
    shell = "read_sys() { cat \"$1\" 2>/dev/null; }\n" + loop + "BATTERY_PRESENT=yes'\nfi\n"
    out = subprocess.run(["sh", "-c", shell], capture_output=True, text=True).stdout
    ok("BATTERY_CMB0_CAPACITY_PCT=42" in out, "winlux-hw-detect.sh : CMB0 trouvée")
    ok("hidpp" not in out, "winlux-hw-detect.sh : la souris sans fil est écartée")

    for name in ("winlux-hardware.sh", "winlux-control.sh", "xsession-winlux", "build-live-iso.sh"):
        text = (SCRIPTS / name).read_text()
        ok("power_supply/BAT*" not in text, f"{name} : plus de recherche limitée à BAT*")
finally:
    shutil.rmtree(work, ignore_errors=True)

sys.exit(1 if failures else 0)
