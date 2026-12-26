#!/usr/bin/env python3
"""Une image ou une mise à jour dit toujours de quel commit elle vient (#398).

Sans commit, un rapport de plantage ne se relie plus aux sources. build.rs
lit le dépôt quel que soit son propriétaire (safe.directory), et la
construction d'une ISO ou d'une mise à jour s'arrête si le binaire dit
encore « commit inconnu ».
"""
from pathlib import Path
import re
import subprocess
import tempfile

root = Path(__file__).resolve().parent.parent
# Pas de safe.directory=* : il rouvrirait la faille d'un .git étranger dans
# un dossier parent (CVE-2022-24765) ; le commit vient de WINLUX_COMMIT.
assert "safe.directory" not in (root / "runtime/build.rs").read_text()
iso = (root / "scripts/build-live-iso.sh").read_text()
bundle = (root / "scripts/build-update-bundle.sh").read_text()
block = re.search(r'\ncase "\$\("\$root/target/release/winlux" --version.*?\nesac\n', iso, re.S).group(0)
assert iso.index(block) < iso.index('cp "$root/target/release/winlux" "$stage/usr/bin/winlux"')
assert '*"(commit inconnu)"*|"")' in bundle and "#398" in bundle

tmp = Path(tempfile.mkdtemp())
release = tmp / "target/release"
release.mkdir(parents=True)


def run(version):
    binary = release / "winlux"
    binary.write_text(f"#!/bin/sh\necho '{version}'\n")
    binary.chmod(0o755)
    return subprocess.run(["sh", "-c", f'root={tmp}\n{block}\necho suite'], capture_output=True, text=True)


ok = run("winlux v0.2.22 (commit 88581e35bf77)")
assert ok.returncode == 0 and "suite" in ok.stdout, ok
for bad in ("winlux v0.2.22 (commit inconnu)", ""):
    result = run(bad)
    assert result.returncode == 1 and "suite" not in result.stdout and "WINLUX_COMMIT" in result.stderr, result
print("test-build-commit : OK (image refusée sans commit)")
