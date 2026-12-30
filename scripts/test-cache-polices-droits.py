#!/usr/bin/python3
"""#462 : le cache des polices du système redevient lisible à chaque démarrage.

Le bloc de l'init de l'ISO (scripts/build-live-iso.sh) est extrait et lancé
sur un faux /var/cache/fontconfig : des caches réécrits en 0600 (umask 077)
repassent en 0644, le dossier en 0755, et un fichier qui n'est pas un cache
garde ses droits."""
import os
import shutil
import stat
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
init = (ROOT / "scripts/build-live-iso.sh").read_text(encoding="utf-8")
start = init.index("# Cache des polices du système (#462)")
end = init.index("\nfi\n", start) + 4
block = init[start:end]
busybox = shutil.which("busybox")
with tempfile.TemporaryDirectory() as work:
    cache = Path(work) / "var/cache/fontconfig"
    cache.mkdir(parents=True)
    os.chmod(cache, 0o700)
    for name in ("a1b2-le64.cache-9", "c3d4-le64.cache-9"):
        (cache / name).write_bytes(b"cache")
        os.chmod(cache / name, 0o600)
    (cache / "CACHEDIR.TAG.secret").write_text("x")
    os.chmod(cache / "CACHEDIR.TAG.secret", 0o600)
    script = block.replace("/var/cache/fontconfig", str(cache))
    if busybox is None:
        script = script.replace("/bin/busybox ", "")
    else:
        script = script.replace("/bin/busybox", busybox)
    subprocess.run(["sh", "-c", "umask 077\n" + script], check=True)
    modes = {path.name: stat.S_IMODE(path.stat().st_mode) for path in cache.iterdir()}
    assert stat.S_IMODE(cache.stat().st_mode) == 0o755, oct(cache.stat().st_mode)
    assert modes["a1b2-le64.cache-9"] == 0o644 and modes["c3d4-le64.cache-9"] == 0o644, modes
    assert modes["CACHEDIR.TAG.secret"] == 0o600, modes
print("OK: cache des polices du système lisible à chaque démarrage (#462)")
