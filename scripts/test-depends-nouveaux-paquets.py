#!/usr/bin/python3
"""Packages new to the ISO and launched by Winlux must be winlux-desktop Depends.

An installed system keeps the packages of the ISO it was installed from, then
only receives the winlux-desktop Depends through APT updates. A package added
to the ISO list (prepare-desktop-packages.py) after a published release, and
launched by a menu entry or a Winlux script, was therefore missing after an
update: the Calculatrice entry failed with "galculator: not found" (#44).

RELEASED is the ISO package list of the last published release (v0.2.22).
Refresh it at each release:
    git show vX.Y.Z:scripts/prepare-desktop-packages.py > /tmp/p.py
    python3 -c "import runpy; print(sorted(runpy.run_path('/tmp/p.py')['PACKAGES']))"
"""
from pathlib import Path
import re
import runpy

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
RELEASE = "v0.2.22"
RELEASED = {
    "adwaita-icon-theme", "alsa-ucm-conf", "alsa-utils", "at-spi2-core", "avahi-daemon", "blueman",
    "bluez", "brightnessctl", "ca-certificates", "cifs-utils", "cups", "cups-filters", "dbus-x11",
    "ddcutil", "desktop-file-utils", "dnsmasq-base", "espeak-ng", "firmware-sof-signed", "flatpak",
    "fonts-cascadia-code", "fonts-crosextra-caladea", "fonts-crosextra-carlito", "fonts-liberation",
    "fonts-wqy-microhei", "fuse3", "gir1.2-gtk-3.0", "gnome-disk-utility", "gnome-keyring", "gvfs",
    "gvfs-backends", "ipp-usb", "irqbalance", "iw", "libcrypt1", "libgdk-pixbuf2.0-bin", "libgl1",
    "libgl1-mesa-dri", "libglib2.0-bin", "libglx-mesa0", "libnss3-tools", "librsvg2-common",
    "libxss1", "linux-firmware", "locales", "mesa-utils", "mesa-vulkan-drivers", "mousepad",
    "network-manager", "network-manager-gnome", "network-manager-openvpn", "nfs-common", "nftables",
    "openbox", "openssl", "openvpn", "pciutils", "picom", "pipewire", "pipewire-alsa",
    "pipewire-pulse", "pkexec", "policykit-1-gnome", "pulseaudio-utils", "python3-gi",
    "python3-gi-cairo", "python3-minimal", "rclone", "rfkill", "ristretto", "samba",
    "shared-mime-info", "sshfs", "thunar", "thunar-volman", "tumbler", "udisks2", "upower",
    "usbutils", "wireless-regdb", "wireplumber", "wmctrl", "wpasupplicant", "wsdd", "x11-apps",
    "x11-utils", "x11-xserver-utils", "xdg-utils", "xdotool", "xfce4-genmon-plugin", "xfce4-panel",
    "xfce4-settings", "xfce4-whiskermenu-plugin", "xfconf", "xfdesktop4", "xscreensaver",
    "xscreensaver-gl"
}


def launched_texts():
    """Text of every place that starts a program: menu entries and Winlux scripts."""
    texts = []
    for entry in sorted((ROOT / "integration").rglob("*.desktop")):
        texts += [line for line in entry.read_text(errors="replace").splitlines() if line.startswith(("Exec=", "TryExec="))]
    for script in sorted(HERE.glob("winlux-*")):
        if script.suffix in (".sh", ".py", "") and script.is_file():
            texts += [line for line in script.read_text(errors="replace").splitlines()
                      if not line.lstrip().startswith("#")]
    return texts


def missing(packages, required, texts):
    """New ISO packages named in a launching text but absent from the Depends."""
    found = []
    for package in sorted(set(packages) - RELEASED - set(required)):
        word = re.compile(r"(?<![\w.])" + re.escape(package) + r"(?![\w-])")
        if any(word.search(text) for text in texts):
            found.append(package)
    return found


packages = runpy.run_path(str(HERE / "prepare-desktop-packages.py"))["PACKAGES"]
required = runpy.run_path(str(HERE / "prepare-apt-base.py"), run_name="depends_test")["DESKTOP_REQUIRED"]
failures = []

# The check itself: the #44 case is caught, and fixed by the Depends.
case = ["exec ${WINLUX_CALCULATOR:-galculator} \"$@\""]
if missing(["galculator"], [], case) != ["galculator"] or missing(["galculator"], ["galculator"], case):
    failures.append("the check misses a new package launched by a script")
if missing(["galculator-data"], [], case):
    failures.append("the check matches a package name inside another one")

absent = missing(packages, required, launched_texts())
if absent:
    failures.append(f"new since {RELEASE}, launched by Winlux, but not in DESKTOP_REQUIRED "
                    "(prepare-apt-base.py): " + ", ".join(absent))
if failures:
    raise SystemExit("ISO packages and Depends: " + "; ".join(failures))
print(f"OK: every package new to the ISO since {RELEASE} and launched by Winlux is a Depends")
