#!/usr/bin/env python3
"""Compare the pinned Winlux kernel with kernel.org (CORE-2.13).

    check-lts.py KERNEL_ENV [RELEASES_JSON]

RELEASES_JSON is kernel.org's https://www.kernel.org/releases.json, a path
or "-" for stdin; without it the file is downloaded. Prints one line per
finding and exits with:

  0  the pinned version is the latest release of its longterm line
  1  a newer release of the same line exists (bug and security fixes:
     rebuild with it)
  2  the pinned line is end of life or no longer listed (move to another
     longterm line)

A newer longterm line (a new LTS named by kernel.org) is reported but does
not change the exit code: moving to it is a decision, not a fix.
"""
import json
import sys
import urllib.request

URL = "https://www.kernel.org/releases.json"


def parse(version):
    return tuple(int(part) for part in version.split("."))


def read_env(path):
    values = {}
    for line in open(path, encoding="utf-8"):
        line = line.strip()
        if line and not line.startswith("#") and "=" in line:
            key, value = line.split("=", 1)
            values[key] = value.strip().strip('"')
    return values


def load(source):
    if source is None:
        with urllib.request.urlopen(URL, timeout=30) as response:
            return json.load(response)
    if source == "-":
        return json.load(sys.stdin)
    with open(source, encoding="utf-8") as handle:
        return json.load(handle)


def main():
    pinned = read_env(sys.argv[1])["KERNEL_VERSION"]
    data = load(sys.argv[2] if len(sys.argv) > 2 else None)
    series = parse(pinned)[:2]
    longterm = [r for r in data["releases"] if r.get("moniker") == "longterm"]
    same = [r for r in longterm if parse(r["version"])[:2] == series]
    status = 0
    if not same or same[0].get("iseol"):
        print(f"pinned {pinned}: line {series[0]}.{series[1]} is end of life or no longer longterm")
        status = 2
    elif parse(same[0]["version"]) > parse(pinned):
        print(f"pinned {pinned}: newer release {same[0]['version']} of the same line")
        status = 1
    else:
        print(f"pinned {pinned}: latest of its longterm line")
    newer = [r["version"] for r in longterm if parse(r["version"])[:2] > series and not r.get("iseol")]
    if newer:
        print(f"newer longterm line available: {', '.join(newer)}")
    return status


if __name__ == "__main__":
    sys.exit(main())
