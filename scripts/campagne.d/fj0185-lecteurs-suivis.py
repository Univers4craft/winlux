#!/usr/bin/env python3
"""Forgejo #185 : la page Fichiers et périphériques suit les clés et disques
branchés, retirés ou éjectés, et dit quand une clé peut être retirée."""
import sys
from pathlib import Path

source = (Path(__file__).resolve().parents[1] / "winlux-system-tools.py").read_text()
needed = {
    "moniteur de volumes": "Gio.VolumeMonitor.get()",
    "montage ajouté": '"mount-added"',
    "montage retiré": '"mount-removed"',
    "lecteur débranché": '"drive-disconnected"',
    "relecture après éjection": 'if self.page == "files": self.refresh_drives()',
    "message de retrait": "Vous pouvez retirer « {name} » en toute sécurité.",
}
missing = [name for name, text in needed.items() if text not in source]
if missing: sys.exit("ERROR: missing " + ", ".join(missing))
print("OK: Files and devices follows plugged, removed and ejected drives (#185)")
