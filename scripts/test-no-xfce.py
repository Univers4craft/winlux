#!/usr/bin/python3
"""Guard: XFCE must not come back into Winlux (#799).

Without arguments (CI, no root, no network):
  - the image's package lists (prepare-apt-base.py DESKTOP_REQUIRED and
    prepare-desktop-packages.py PACKAGES) name no XFCE package;
  - winlux-desktop pins every XFCE program to priority -1 (XFCE_BLOCKED), so
    APT can never install one again, without a Conflicts that would stop the
    update of a system installed with XFCE (#1443);
  - the updater (winlux-update-apt.py) accepts removing XFCE packages only,
    refuses any other removal, and refuses an in-place return to a version
    that needs packages no longer installed.

--stage DIR: also checks a staged root (dpkg status, files of the packages).
--guest: on an installed Winlux (VM, laptop): dpkg, running processes,
  `apt-get -s full-upgrade` and `apt-get -s install thunar` (must be refused).
"""
import importlib.util
import os
import runpy
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
spec = importlib.util.spec_from_file_location("winlux_update_apt", ROOT / "scripts/winlux-update-apt.py")
updater = importlib.util.module_from_spec(spec)
spec.loader.exec_module(updater)
XFCE = updater.XFCE_REMOVABLE
# Processes of XFCE programs (names as /proc/<pid>/comm shows them, cut at 15).
XFCE_PROCESSES = ("xfce4-", "xfdesktop", "xfsettingsd", "xfconfd", "thunar", "Thunar", "tumblerd",
                  "mousepad", "ristretto", "exo-open", "garcon", "wrapper-2.0")
# Programs that left with step 6 (#799): winlux-desktop blocks them in APT.
PURGED = {"xfdesktop4", "xfce4-panel", "xfce4-genmon-plugin", "xfconf", "xfce4-settings", "thunar",
          "xfce4-whiskermenu-plugin", "mousepad", "thunar-volman", "tumbler", "ristretto"}

failures = []


def check(condition, label, detail=""):
    print(("OK   " if condition else "FAIL ") + label + (f" ({detail})" if detail and not condition else ""))
    if not condition:
        failures.append(label)
    return condition


def image_lists():
    base = runpy.run_path(str(ROOT / "scripts/prepare-apt-base.py"))
    desktop = runpy.run_path(str(ROOT / "scripts/prepare-desktop-packages.py"))
    named = {name for name in [*base["DESKTOP_REQUIRED"], *base["PACKAGES"], *desktop["PACKAGES"]] if XFCE.match(name)}
    check(not named, "image: no XFCE package in the package lists", ", ".join(sorted(named)))
    blocked = set(base["XFCE_BLOCKED"])
    check(PURGED <= blocked, "image: winlux-desktop blocks every purged XFCE program",
          ", ".join(sorted(PURGED - blocked)))
    check(all(XFCE.match(name) or name in ("xfwm4", "xfce4-session") for name in blocked),
          "image: the pin names XFCE programs only", ", ".join(sorted(n for n in blocked if not XFCE.match(n))))
    stage_source = (ROOT / "scripts/stage-apt-root.py").read_text()
    stager = runpy.run_path(str(ROOT / "scripts/stage-apt-root.py"), run_name="no_xfce_test")
    pin = stager["xfce_pin"](base["XFCE_BLOCKED"])
    check(pin.splitlines()[1:] == ["Package: " + " ".join(base["XFCE_BLOCKED"]), "Pin: version *", "Pin-Priority: -1"],
          "image: the APT pin refuses every version of the XFCE programs", pin)
    check('preferences / "90winlux-no-xfce"' in stage_source and "/etc/apt/preferences.d/90winlux-no-xfce" in stage_source,
          "image: winlux-desktop ships the pin as a conffile")
    # dpkg refuses to install a package that Conflicts with (or Breaks) an
    # installed one: v0.2.22 systems, with XFCE, could not update (#1443).
    check('"Conflicts: "' not in stage_source and '"Breaks: "' not in stage_source,
          "image: no Conflicts or Breaks on XFCE in the winlux-desktop control file")


def updater_checks():
    plan = ("Inst winlux-desktop [0.2.21] (0.3.0 local-deb)\nRemv xfce4-panel [4.18.6-1]\n"
            "Purg thunar [4.18.11-1]\nRemv libxfce4ui-2-0 [4.18.6-1]\nConf winlux-desktop (0.3.0)\n")
    removals = updater.planned_removals(plan)
    check(removals == ["libxfce4ui-2-0", "thunar", "xfce4-panel"], "updater: removals read from apt-get -s", removals)
    check(all(XFCE.match(name) for name in removals), "updater: XFCE removals accepted")
    check(updater.planned_removals(None) == [] and updater.planned_removals("") == [],
          "updater: no apt-get -s output, nothing planned")
    others = ["libc6", "network-manager", "openbox", "xterm", "gvfs", "udisks2", "libxfixes3", "exo", "thunderbird"]
    check(not [name for name in others if XFCE.match(name)], "updater: other removals refused",
          [name for name in others if XFCE.match(name)])
    installed = ("exo-utils libexo-2-0 libexo-common libgarcon-1-0 libgarcon-common libgarcon-gtk3-1-0 libmousepad0 "
                 "libthunarx-3-0 libtumbler-1-0t64 libxfce4panel-2.0-4 libxfce4ui-2-0 libxfce4ui-common "
                 "libxfce4util-common libxfce4util7 libxfce4windowing-0-0 libxfce4windowing-common libxfconf-0-3 "
                 "mousepad ristretto thunar thunar-data thunar-volman tumbler tumbler-common xfce4-genmon-plugin "
                 "xfce4-helpers xfce4-panel xfce4-settings xfce4-whiskermenu-plugin xfconf xfdesktop4 xfdesktop4-data")
    check(all(XFCE.match(name) for name in installed.split()), "updater: every XFCE package of v0.2.21 removable")

    # Return to a version that still needs XFCE, once XFCE is gone: refused.
    real = subprocess.check_output
    def fake(command, *args, **kwargs):
        if command[:4] == ["dpkg-deb", "-f", "old.deb", "Package"]:
            return "winlux-desktop\n"
        if command[:4] == ["dpkg-deb", "-f", "old.deb", "Version"]:
            return "0.2.21\n"
        if command[:3] == ["dpkg-deb", "-f", "old.deb"]:
            return "apt, python3, xfce4-panel, thunar (>= 4), openbox | x-window-manager\n"
        if command[:2] == ["dpkg-query", "-W"]:
            return "apt installed\npython3 installed\nopenbox installed\nthunar config-files\n"
        return real(command, *args, **kwargs)
    updater.subprocess.check_output = fake
    try:
        missing = updater.missing_depends("old.deb")
        check(missing == ["xfce4-panel", "thunar (>= 4)"], "rollback: needs of an XFCE version detected", missing)
        try:
            updater.install("old.deb", rollback=True)
            refused = False
        except RuntimeError as error:
            refused = "point de restauration" in str(error)
        except ValueError:
            refused = False
        check(refused, "rollback: refused with a restore point offered")
        # Forward update: XFCE-only removals are purged, anything else keeps --no-remove.
        real_run = subprocess.run
        for plan, expected in ((plan, "--purge"), (plan + "Remv network-manager [1.46]\n", "--no-remove")):
            commands = []
            def fake_run(command, *args, **kwargs):
                commands.append(command)
                return subprocess.CompletedProcess(command, 0, plan if "-s" in command else "", "")
            updater.subprocess.run = fake_run
            try:
                updater.install("old.deb")
            finally:
                updater.subprocess.run = real_run
            final = commands[-1]
            check(expected in final and ("--no-remove" in final) == (expected == "--no-remove"),
                  f"update: {'XFCE-only removals purged' if expected == '--purge' else 'other removal still refused'}", final)
    finally:
        updater.subprocess.check_output = real


def purge_leftovers():
    """XFCE programs left by the update of a system installed with XFCE (#1443):
    purged by /usr/share/winlux/purge-xfce, only when APT removes XFCE alone."""
    script = ROOT / "scripts/winlux-purge-xfce.sh"
    stager = runpy.run_path(str(ROOT / "scripts/stage-apt-root.py"), run_name="no_xfce_test")
    base = runpy.run_path(str(ROOT / "scripts/prepare-apt-base.py"))
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        pin = tmp / "pin"
        pin.write_text(stager["xfce_pin"](base["XFCE_BLOCKED"]))
        (tmp / "bin").mkdir()
        (tmp / "bin/dpkg-query").write_text('#!/bin/sh\nshift 3\nif test $# = 0; then printf "%s" "$FAKE_DPKG"; exit 0; fi\n'
                                            'for p; do printf "%s" "$FAKE_DPKG" | grep "^$p " ; done\nexit 0\n')
        (tmp / "bin/apt-get").write_text('#!/bin/sh\necho "$*" >> "$FAKE_LOG"\n'
                                         'case "$*" in -s*)\n'
                                         '  if test -n "$FAKE_EXTRA_PLAN" && echo "$*" | grep -q libxfce4ui; then\n'
                                         '    printf "%s" "$FAKE_EXTRA_PLAN"; else printf "%s" "$FAKE_PLAN"; fi ;;\n'
                                         'esac\n')
        (tmp / "bin/apt-mark").write_text('#!/bin/sh\nshift\nfor p; do printf "%s\\n" "$FAKE_AUTO" | grep -qx "$p" && echo "$p"; done\n'
                                          'exit 0\n')
        for tool in ("dpkg-query", "apt-get", "apt-mark"):
            (tmp / "bin" / tool).chmod(0o755)
        both = "thunar installed\nxfce4-panel installed\nmousepad config-files\nlibxfce4ui-2-0 installed\nxfce4-helpers installed\n"
        everything = "Purg thunar [4.20]\nPurg xfce4-panel [4.20]\nPurg libxfce4ui-2-0 [4.20]\nPurg xfce4-helpers [4.20]\n"
        # (label, dpkg, auto, plan, plan when the libraries are in, purge expected)
        cases = (
            ("nothing installed", "", "", "", "", None),
            # apt-get purge never takes dependencies: the libraries pulled
            # only by XFCE go in the same call (#1470).
            ("XFCE and its libraries", both, "libxfce4ui-2-0\nxfce4-helpers\nthunar", everything, "",
             "purge -y xfce4-panel thunar libxfce4ui-2-0 xfce4-helpers"),
            ("libraries left by an earlier purge", "xfce4-helpers installed\n", "xfce4-helpers",
             "Purg xfce4-helpers [4.20]\n", "", "purge -y xfce4-helpers"),
            ("library installed by hand", "libxfce4ui-2-0 installed\n", "", "", "", None),
            ("library still used by another program", both, "libxfce4ui-2-0\nxfce4-helpers",
             "Purg thunar [4.20]\nPurg xfce4-panel [4.20]\n", everything + "Purg mon-appli [1.0]\n",
             "purge -y xfce4-panel thunar"),
            ("another package would go", "thunar installed\n", "", "Purg thunar [4.20]\nPurg gvfs [1.5]\n", "", None),
        )
        for label, dpkg, auto, plan, extra_plan, expected in cases:
            log = tmp / "log"
            log.write_text("")
            env = dict(os.environ, PATH=f"{tmp / 'bin'}:{os.environ['PATH']}", WINLUX_XFCE_PIN=str(pin),
                       FAKE_DPKG=dpkg, FAKE_AUTO=auto, FAKE_PLAN=plan, FAKE_EXTRA_PLAN=extra_plan, FAKE_LOG=str(log))
            subprocess.run(["sh", str(script)], env=env, capture_output=True, text=True)
            calls = log.read_text().splitlines()
            real = [call for call in calls if call.startswith("purge -y")]
            check(real == ([expected] if expected else []), f"leftover XFCE purge: {label}", calls)
    init = (ROOT / "scripts/build-live-iso.sh").read_text()
    components = (ROOT / "scripts/stage-desktop-components.sh").read_text()
    check("$low /usr/share/winlux/purge-xfce" in init and '"$stage/usr/share/winlux/purge-xfce"' in components,
          "leftover XFCE purge: shipped in winlux-desktop and started by the init")


def staged(root):
    status = Path(root, "var/lib/dpkg/status")
    package, installed = None, []
    # A wrong path must not pass as a clean image.
    if not check(status.is_file(), f"stage {root}: dpkg status found", str(status)):
        return
    if status.is_file():
        for line in status.read_text(errors="replace").splitlines():
            if line.startswith("Package: "):
                package = line.split()[1]
            elif line.startswith("Status: ") and line.endswith(" installed") and package and XFCE.match(package):
                installed.append(package)
    check(not installed, f"stage {root}: no XFCE package installed", " ".join(installed))
    leftovers = [path for path in ("usr/bin/xfce4-panel", "usr/bin/xfdesktop", "usr/bin/thunar", "usr/bin/xfconf-query",
                                   "usr/bin/mousepad", "usr/bin/ristretto", "usr/bin/exo-open", "etc/xdg/xfce4")
                 if os.path.lexists(Path(root, path))]
    check(not leftovers, f"stage {root}: no XFCE program left", " ".join(leftovers))


def guest():
    listing = subprocess.run(["dpkg-query", "-W", "-f", "${Package} ${db:Status-Status}\\n"],
                             capture_output=True, text=True).stdout
    installed = [line.split()[0] for line in listing.splitlines()
                 if len(line.split()) == 2 and line.split()[1] in ("installed", "config-files") and XFCE.match(line.split()[0])]
    check(not installed, "dpkg: no XFCE package (installed or config-files)", " ".join(installed))
    running = []
    for pid in filter(str.isdigit, os.listdir("/proc")):
        try:
            name = Path("/proc", pid, "comm").read_text().strip()
        except OSError:
            continue
        if name.startswith(XFCE_PROCESSES):
            running.append(f"{name}[{pid}]")
    check(not running, "processes: no XFCE program running", " ".join(running))
    upgrade = subprocess.run(["apt-get", "-s", "full-upgrade"], capture_output=True, text=True)
    pulled = sorted({line.split()[1] for line in upgrade.stdout.splitlines()
                     if line.startswith("Inst ") and XFCE.match(line.split()[1])})
    check(not pulled, "apt full-upgrade: no XFCE package in the plan", " ".join(pulled) or upgrade.stderr[-300:])
    attempt = subprocess.run(["apt-get", "-s", "install", "thunar"], capture_output=True, text=True)
    check(attempt.returncode != 0, "apt install thunar: refused (APT pin of winlux-desktop)",
          attempt.stdout[-300:])


def main(argv):
    if "--guest" in argv:
        guest()
    else:
        image_lists()
        updater_checks()
        purge_leftovers()
        if "--stage" in argv:
            staged(argv[argv.index("--stage") + 1])
    if failures:
        print(f"{len(failures)} failure(s): XFCE is back or the guard is out of date")
        return 1
    print("OK: no XFCE" if "--guest" in argv else "OK: guard against XFCE coming back")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
