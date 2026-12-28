#!/usr/bin/env python3
"""Compression de la mémoire (zram) des petites machines (#242).

winlux-memory décide selon /etc/winlux/memory.conf : auto (défaut) l'active
sous 3 Gio de mémoire, on/off la forcent. Une machine de 4 Go ou plus n'est
jamais concernée sans réglage. Le démarrage l'applique, Paramètres > Matériel
la montre et la coupe (relais root, niveau administrateur).
"""
import os
from pathlib import Path
import re
import subprocess
import tempfile

root = Path(__file__).resolve().parent.parent
tool = root / "scripts/winlux-memory.sh"
tmp = Path(tempfile.mkdtemp())
(tmp / "block").mkdir()
(tmp / "swaps").write_text("Filename\tType\tSize\tUsed\tPriority\n")
env = dict(os.environ, WINLUX_MEMORY_CONF=str(tmp / "etc/memory.conf"), WINLUX_MEMORY_MEMINFO=str(tmp / "meminfo"),
           WINLUX_MEMORY_SWAPS=str(tmp / "swaps"), WINLUX_MEMORY_SYSBLOCK=str(tmp / "block"),
           WINLUX_MEMORY_LOG=str(tmp / "zram.log"), PATH="/usr/bin:/bin")


def status(kib):
    (tmp / "meminfo").write_text(f"MemTotal:       {kib} kB\nMemFree:        1000 kB\n")
    out = subprocess.run(["sh", str(tool), "status"], env=env, capture_output=True, text=True, check=True).stdout
    return dict(line.split("=", 1) for line in out.splitlines())


GIB = 1024 * 1024
# Sans réglage : automatique, seulement sous 3 Gio.
assert status(2 * GIB - 50000)["zram_wanted"] == "1"          # 2 Go
assert status(int(2.9 * GIB))["zram_wanted"] == "1"
for kib in (int(3.7 * GIB), 8 * GIB, 16 * GIB - 400000):     # 4, 8, 16 Go
    s = status(kib)
    assert s["zram_setting"] == "auto" and s["zram_wanted"] == "0", (kib, s)
assert status(2 * GIB)["zram_active"] == "0"
# Réglage forcé, gardé avec les autres lignes du fichier.
(tmp / "etc").mkdir()
(tmp / "etc/memory.conf").write_text("# réglage\nAUTRE=1\n")
for value, small, big in (("off", "0", "0"), ("on", "1", "1"), ("auto", "1", "0")):
    subprocess.run(["sh", str(tool), "set", value], env=env, capture_output=True, check=False)
    text = (tmp / "etc/memory.conf").read_text()
    assert text.count("ZRAM=") == 1 and f"ZRAM={value}" in text and "AUTRE=1" in text, text
    assert status(2 * GIB)["zram_wanted"] == small and status(16 * GIB)["zram_wanted"] == big, value
assert subprocess.run(["sh", str(tool), "set", "peut-etre"], env=env, capture_output=True).returncode == 2
# Démarrage, installation des fichiers, relais et page de réglages.
init = (root / "scripts/build-live-iso.sh").read_text()
assert "/usr/bin/winlux-memory apply" in init and "ZRAM=on' /etc/winlux/memory.conf" not in init
assert "'winlux-memory.sh:winlux-memory'" in (root / "scripts/stage-desktop-components.sh").read_text()
assert 'winlux-memory set "${action#memory-zram-}"' in (root / "scripts/winlux-control.sh").read_text()
assert '(r"memory-zram-(on|off|auto)", "admin")' in (root / "scripts/winlux-root.py").read_text()
page = (root / "scripts/winlux-hardware-page.py").read_text()
assert re.search(r'"memory-zram-on" if on else "memory-zram-off"', page) and "memory-zram-auto" in page
print("test-memory-zram : OK (auto sous 3 Gio, jamais à 4 Go et plus sans réglage, réglage visible et réversible)")
