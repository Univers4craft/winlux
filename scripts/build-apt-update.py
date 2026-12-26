#!/usr/bin/env python3
"""Emit the native APT update asset and manifest; never publish them."""
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys

def kernel_assets(stage, version, output):
    """Noyau et initramfs de la version (#182), posés à côté par winlux-ab
    prepare sur les PC installés. WINLUX_UPDATE_KERNEL_DEB et
    WINLUX_UPDATE_INITRAMFS désignent les fichiers ; sans eux, ceux de la
    construction de l'ISO. Absents : mise à jour du bureau seul, signalée."""
    root = Path(__file__).resolve().parent.parent
    kernel = Path(os.environ.get("WINLUX_UPDATE_KERNEL_DEB") or root / "build/winlux-kernel.deb")
    initramfs = Path(os.environ.get("WINLUX_UPDATE_INITRAMFS")
                     or root / "build/winlux-live-test/iso-root/boot/winlux-initramfs.cpio.gz")
    if os.environ.get("WINLUX_UPDATE_KERNEL") == "0" or not kernel.is_file() or not initramfs.is_file():
        print("::warning::Mise à jour sans noyau ni initramfs (paquet winlux-kernel ou initramfs absent)")
        return ""
    package = subprocess.check_output(["dpkg-deb", "-f", str(kernel), "Package"], text=True).strip()
    release = (stage / "usr/share/winlux/kernel-version").read_text().strip()
    if package != "winlux-kernel" or not release:
        raise ValueError("Le paquet du noyau ne correspond pas à cette version")
    names = {"kernel": (kernel, f"winlux-kernel-{release}+{version.removeprefix('v')}.deb"),
             "initramfs": (initramfs, f"winlux-initramfs-{version}.cpio.gz")}
    text = ""
    for key, (source, name) in names.items():
        asset = output / name
        if source.resolve() != asset.resolve(): shutil.copy2(source, asset)
        digest = hashlib.sha256(asset.read_bytes()).hexdigest()
        text += f"{key}_asset={name}\n{key}_sha256={digest}\n{key}_bytes={asset.stat().st_size}\n"
        if key == "kernel": text += f"kernel_release={release}\n"
    print(f"Noyau {release} et initramfs joints à la mise à jour")
    return text

def build(stage, version, output):
    package = stage / "var/cache/winlux/installed.deb"
    fields = subprocess.check_output(["dpkg-deb", "-f", str(package), "Package", "Version", "Installed-Size"], text=True)
    data = dict(line.split(": ", 1) for line in fields.splitlines() if ": " in line)
    if data["Package"] != "winlux-desktop" or data["Version"] != version.removeprefix("v"):
        raise ValueError("Le paquet natif ne correspond pas à la version demandée")
    asset = output / f"winlux-desktop-{version}.deb"
    shutil.copy2(package, asset)
    digest = hashlib.sha256(asset.read_bytes()).hexdigest()
    size = int(data.get("Installed-Size", "0")) or sum(p.stat().st_size for p in (stage/"opt/winlux").rglob("*") if p.is_file()) // 1024
    text = (f"format=3\nbackend=apt\nbase=ubuntu-resolute\nversion={version}\nscope=system\naction=reboot\n"
            f"components=runtime,desktop,applications,updater,integration\nasset={asset.name}\nsha256={digest}\n"
            f"download_bytes={asset.stat().st_size}\nunpacked_kib={size}\n")
    text += kernel_assets(stage, version, output)
    # Notes de version lues par Paramètres > Mises à jour (#880), vérifiées
    # par leur SHA-256 comme le paquet. WINLUX_UPDATE_NOTES remplace le fichier.
    notes = Path(os.environ.get("WINLUX_UPDATE_NOTES") or Path(__file__).resolve().parent.parent / f"docs/releases/{version}.md")
    if notes.is_file():
        body = notes.read_bytes()
        if len(body) > 24576: raise ValueError("notes de version trop longues (24 Kio maximum)")
        (output / "winlux-release-notes.txt").write_bytes(body)
        text += f"notes_asset=winlux-release-notes.txt\nnotes_sha256={hashlib.sha256(body).hexdigest()}\n"
    (output / "winlux-update-manifest.txt").write_text(text)
    asset.with_name(asset.name+".sha256").write_text(f"{digest}  {asset.name}\n")
    print(f"Native Winlux update: {asset}")

if __name__ == "__main__": build(Path(sys.argv[1]), sys.argv[2], Path(sys.argv[3]))
