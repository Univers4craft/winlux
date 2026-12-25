#!/usr/bin/python3
"""Téléchargements ratés (#1337) : seul celui de la version proposée reste,
et ils sont retirés avant le calcul de la place libre."""
from pathlib import Path

source = (Path(__file__).resolve().parent.parent / "scripts/winlux-update-apt.py").read_text()
apply = source[source.index('phase("checking", 0'):]
cleanup = apply.index('for stale in cache.glob("download-*.part"):')
assert cleanup < apply.index("required = int(data[\"download_bytes\"])"), "nettoyage après le calcul de la place"
block = apply[apply.index("kept = {"):apply.index("required = int(data")]
assert "f\"download-{data['sha256']}.part\"" in block and "is_symlink()" in block and "unlink" in block
# Noyau et initramfs de la même version (#182) : gardés eux aussi.
assert "kernel['kernel_sha256']" in block and "kernel['initramfs_sha256']" in block
print("test-update-part-cleanup : OK")
