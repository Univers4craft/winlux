#!/usr/bin/env python3
"""Forgejo #173 : le nom proposé pour le point d'accès vient du nom court du
PC, et le « localhost.localdomain » du système live donne « WINLUX ». """
import importlib.util, os, sys, tempfile
from pathlib import Path

script = Path(__file__).resolve().parents[1] / "winlux-hotspot.py"
cases = {"localhost.localdomain": "WINLUX", "bureau-damien.home": "bureau-damien", "": "WINLUX",
         "Portable.lan": "Portable", "un-nom-vraiment-tres-long": "un-nom-vraiment-"}
for hostname, expected in cases.items():
    with tempfile.TemporaryDirectory() as root:
        (Path(root) / "etc").mkdir()
        if hostname: (Path(root) / "etc/hostname").write_text(hostname + "\n")
        os.environ["WINLUX_ROOT"] = root
        spec = importlib.util.spec_from_file_location("hotspot", script)
        module = importlib.util.module_from_spec(spec); spec.loader.exec_module(module)
        module.SYS_ROOT = Path(root)
        ssid = module.default_settings()["ssid"]
        name, number = ssid.rsplit(" ", 1)
        if name != expected or not number.isdigit():
            sys.exit(f"ERROR: hostname {hostname!r} gives {ssid!r}, expected {expected!r} + number")
print("OK: hotspot name from the PC's short name, WINLUX for localhost (#173)")
