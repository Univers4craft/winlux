#!/bin/sh
# Tests of the Winlux kernel helper scripts, without building a kernel.
#   sh core/kernel/test-kernel-tools.sh
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo=$(CDPATH= cd -- "$here/../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }

# check-lts.py: same line up to date (0), newer release (1), end of life (2).
cat >"$work/releases.json" <<'JSON'
{"releases": [
 {"moniker": "mainline", "version": "7.4"},
 {"moniker": "longterm", "version": "7.6.1", "iseol": false},
 {"moniker": "longterm", "version": "6.18.71", "iseol": false},
 {"moniker": "longterm", "version": "6.12.123", "iseol": false},
 {"moniker": "longterm", "version": "5.15.227", "iseol": true}]}
JSON
lts() { printf 'KERNEL_VERSION=%s\n' "$1" >"$work/k.env"; set +e; python3 -I "$here/check-lts.py" "$work/k.env" "$work/releases.json" >"$work/lts.out"; code=$?; set -e; }
lts 6.18.71; test "$code" -eq 0 || fail "up to date gave $code"
grep -q 'newer longterm line available: 7.6.1' "$work/lts.out" || fail "new line not reported"
lts 6.18.70; test "$code" -eq 1 || fail "newer release gave $code"
lts 5.15.200; test "$code" -eq 2 || fail "end of life gave $code"
lts 6.6.1; test "$code" -eq 2 || fail "unlisted line gave $code"

# config-report.py: fragment kept (0), fragment dropped (1), losses listed.
printf 'CONFIG_A=y\nCONFIG_B=m\nCONFIG_C=y\n' >"$work/ref"
printf 'CONFIG_C=y\n# CONFIG_D is not set\n' >"$work/frag"
printf 'CONFIG_A=y\nCONFIG_C=y\nCONFIG_E=m\n' >"$work/final"
python3 -I "$here/config-report.py" "$work/ref" "$work/frag" "$work/final" >"$work/cfg.out" || fail "config-report refused a kept fragment"
grep -q '^  CONFIG_B=m$' "$work/cfg.out" || fail "lost option not listed"
grep -q '^  CONFIG_E=m$' "$work/cfg.out" || fail "gained option not listed"
printf 'CONFIG_A=y\n' >"$work/final2"
if python3 -I "$here/config-report.py" "$work/ref" "$work/frag" "$work/final2" >/dev/null; then fail "dropped fragment line accepted"; fi

# check-modules.py: every required driver present (0), one missing (1).
mods="$work/img/lib/modules/1.0-winlux"
mkdir -p "$mods/kernel"
for name in $(python3 -I - "$repo" <<'PY'
import re, sys
from pathlib import Path
repo = Path(sys.argv[1])
text = (repo / "scripts/build-live-root.sh").read_text()
names = set()
for m in re.finditer(r"^for driver in ([^;\n]+);", text, re.M):
    names |= {w for w in m.group(1).split() if not w.startswith("$")}
for line in (repo / "scripts/hardware-essentials.list").read_text().splitlines():
    parts = line.split("#", 1)[0].split()
    if len(parts) == 2 and parts[0] == "module":
        names.add(parts[1])
print(" ".join(sorted(names)))
PY
); do : >"$mods/kernel/$name.ko.zst"; done
python3 -I "$here/check-modules.py" "$work/img" 1.0-winlux "$repo" >"$work/mod.out" || { cat "$work/mod.out"; fail "complete tree refused"; }
rm "$mods/kernel/ahci.ko.zst"
echo "kernel/drivers/ata/ahci.ko" >"$mods/modules.builtin"
python3 -I "$here/check-modules.py" "$work/img" 1.0-winlux "$repo" >/dev/null || fail "built-in driver not counted"
: >"$mods/modules.builtin"
if python3 -I "$here/check-modules.py" "$work/img" 1.0-winlux "$repo" >/dev/null; then fail "missing driver accepted"; fi

echo "kernel tools: all checks passed"
