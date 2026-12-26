#!/usr/bin/env python3
"""Check that a built Winlux kernel provides the drivers Winlux relies on.

    check-modules.py IMAGE_ROOT RELEASE REPO

IMAGE_ROOT is the extracted linux-image .deb (it holds lib/modules/RELEASE).
A driver counts as present when it is built in (modules.builtin) or shipped
as a module (.ko, .ko.zst, …). Checked lists, all from the repository:

- the drivers the boot initramfs loads by name (scripts/build-live-root.sh),
- the "module" lines of scripts/hardware-essentials.list,
- scripts/hardware-modules.list.

A missing driver from the first two lists fails the build (exit 1): an image
built on this kernel would leave a family of PCs without storage, display or
network. Missing names from the third list are reported only (the list says
names absent from a kernel version are ignored).
"""
import os
import re
import sys
from pathlib import Path

SUFFIXES = (".ko.zst", ".ko.xz", ".ko.gz", ".ko")


def norm(name):
    return name.replace("-", "_")


def module_name(path):
    base = os.path.basename(path.strip())
    for suffix in SUFFIXES:
        if base.endswith(suffix):
            return norm(base[: -len(suffix)])
    return None


def available(root, release):
    base = root / "lib/modules" / release
    if not base.is_dir():
        base = root / "usr/lib/modules" / release
    if not base.is_dir():
        raise SystemExit(f"no lib/modules/{release} in {root}")
    names = set()
    builtin = base / "modules.builtin"
    if builtin.is_file():
        names |= {n for n in map(module_name, builtin.read_text().splitlines()) if n}
    for _, _, files in os.walk(base):
        names |= {n for n in map(module_name, files) if n}
    return names


def initramfs_drivers(repo):
    """Driver names of the `for driver in …` loops of build-live-root.sh."""
    text = (repo / "scripts/build-live-root.sh").read_text()
    names = set()
    for match in re.finditer(r"^for driver in ([^;\n]+);", text, re.M):
        names |= {norm(w) for w in match.group(1).split() if not w.startswith("$")}
    if not names:
        raise SystemExit("no driver list found in scripts/build-live-root.sh")
    return names


def essentials(repo):
    names = set()
    for line in (repo / "scripts/hardware-essentials.list").read_text().splitlines():
        line = line.split("#", 1)[0].split()
        if len(line) == 2 and line[0] == "module":
            names.add(norm(line[1]))
    return names


def hardware(repo):
    names = set()
    for line in (repo / "scripts/hardware-modules.list").read_text().splitlines():
        names |= {norm(w) for w in line.split("#", 1)[0].split()}
    return names


def main():
    root, release, repo = Path(sys.argv[1]), sys.argv[2], Path(sys.argv[3])
    have = available(root, release)
    print(f"kernel {release}: {len(have)} drivers (built in or modules)")
    failed = False
    for label, names, fatal in (("boot initramfs (build-live-root.sh)", initramfs_drivers(repo), True),
                                ("essential hardware (hardware-essentials.list)", essentials(repo), True),
                                ("real hardware (hardware-modules.list)", hardware(repo), False)):
        missing = sorted(names - have)
        print(f"{label}: {len(names) - len(missing)}/{len(names)} present")
        if missing:
            print(f"  missing: {' '.join(missing)}")
            failed |= fatal
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
