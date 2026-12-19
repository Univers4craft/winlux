#!/usr/bin/env python3
"""Compression de la mémoire (zram) : possible, jamais active par défaut (#242).

Le démarrage n'active zram que si /etc/winlux/memory.conf contient ZRAM=on.
Aucun fichier du dépôt ni de l'image ne le crée : sans geste d'un
administrateur, rien ne change.
"""
import re
import subprocess
from pathlib import Path

root = Path(__file__).resolve().parent.parent
script = (root / "scripts/build-live-iso.sh").read_text()
start = script.index("# Compression de la mémoire (zram)")
block = script[start:script.index("\nfi\n", script.index("zram: module absent", start)) + 4]
gate = block.splitlines()[3]
assert gate.startswith("if ") and "grep -qx 'ZRAM=on' /etc/winlux/memory.conf" in gate, gate
assert block.count("swapon") == 1 and "-p 100 /dev/zram0" in block
assert "8388608" in block and "/ 2" in block
# Rien ne crée memory.conf : ni le dépôt, ni la construction de l'image.
tracked = subprocess.run(["git", "-C", str(root), "ls-files"], capture_output=True, text=True, check=True).stdout
assert "memory.conf" not in tracked
for path in ("scripts/build-live-iso.sh", "scripts/install.sh", "scripts/winlux-installer.py"):
    text = (root / path).read_text()
    assert not re.search(r"ZRAM=on.*>.*memory\.conf|memory\.conf.*write", text), path
print("test-zram-optional : OK (zram seulement avec ZRAM=on, rien ne l'active par défaut)")
