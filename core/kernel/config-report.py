#!/usr/bin/env python3
"""Compare the final Winlux kernel .config with its reference and fragment.

    config-report.py REFERENCE FRAGMENT FINAL

Prints, in plain text: the fragment lines that Kconfig did not keep (an
error, exit code 1), and the reference options enabled (y/m) that the final
configuration no longer has (dropped because the symbol does not exist in
this kernel version, or because a dependency changed). The second list is
the hardware and feature difference to review against the Ubuntu kernel.
"""
import re
import sys
from pathlib import Path

LINE = re.compile(r"^(CONFIG_[A-Za-z0-9_]+)=(.*)$")
UNSET = re.compile(r"^# (CONFIG_[A-Za-z0-9_]+) is not set$")


def read(path):
    values = {}
    for line in Path(path).read_text(encoding="utf-8", errors="replace").splitlines():
        match = LINE.match(line)
        if match:
            values[match.group(1)] = match.group(2)
            continue
        match = UNSET.match(line)
        if match:
            values[match.group(1)] = "n"
    return values


def main():
    reference, fragment, final = (read(p) for p in sys.argv[1:4])
    not_applied = [f"{name}: wanted {want}, got {final.get(name, 'absent')}"
                   for name, want in sorted(fragment.items())
                   if final.get(name, "n") != want and not (want == "n" and name not in final)]
    enabled = {n for n, v in reference.items() if v in ("y", "m")}
    lost = sorted(n for n in enabled if final.get(n, "n") not in ("y", "m") and n not in fragment)
    gained = sorted(n for n, v in final.items() if v in ("y", "m") and reference.get(n, "n") not in ("y", "m"))
    ubuntu_only = [n for n in lost if n.startswith("CONFIG_UBUNTU")]
    print(f"reference options enabled: {len(enabled)}")
    print(f"final options enabled: {sum(v in ('y', 'm') for v in final.values())}")
    print(f"fragment lines not applied: {len(not_applied)}")
    for line in not_applied:
        print(f"  {line}")
    print(f"enabled in the reference, not in the final config: {len(lost)} (of which Ubuntu-only: {len(ubuntu_only)})")
    for name in lost:
        print(f"  {name}={reference[name]}")
    print(f"enabled in the final config, not in the reference: {len(gained)}")
    for name in gained:
        print(f"  {name}={final[name]}")
    return 1 if not_applied else 0


if __name__ == "__main__":
    sys.exit(main())
