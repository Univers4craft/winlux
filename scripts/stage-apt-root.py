#!/usr/bin/env python3
"""Merge Winlux-owned additions into a configured native Ubuntu root.

Distribution files keep their dpkg ownership and bytes. Winlux additions are
installed as a real protected Debian package, never as a synthetic status list.
"""
import argparse
import fnmatch
import json
import os
from pathlib import Path
import shutil
import runpy
import subprocess
import tarfile
import tempfile

def xfce_pin(packages):
    """Préférence APT qui interdit les programmes d'XFCE (#799, #1443)."""
    return ("# Winlux n'utilise plus XFCE (#799) : APT n'installe jamais ces programmes.\n"
            "Package: " + " ".join(packages) + "\nPin: version *\nPin-Priority: -1\n")


def canonical(path):
    parts = path.lstrip("./").split("/")
    if parts[0] in ("bin", "sbin", "lib", "lib64"): parts.insert(0, "usr")
    return "/".join(parts)

def owned_paths(root):
    return {canonical(line) for inventory in (root / "var/lib/dpkg/info").glob("*.list")
            for line in inventory.read_text().splitlines() if line not in ("/", "/.")}

# Fichiers de la distribution remplacés par Winlux (dpkg-divert dans preinst) :
# xscreensaver-gfx (écrans de veille) et xscreensaver-systemd, qui plante sans
# systemd ni logind (#634), et systemctl (#183) : sans détournement, le shim de
# Winlux (#2273) était écarté comme fichier du paquet systemd, si bien que
# reboot, poweroff, shutdown et halt lançaient le vrai systemctl, qui échoue
# sans systemd, sur l'image comme sur les systèmes installés.
DIVERTED = ("usr/libexec/xscreensaver/xscreensaver-gfx", "usr/libexec/xscreensaver/xscreensaver-systemd",
            "usr/bin/systemctl")

def winlux_path(relative):
    if relative == "usr/share/winlux/kernel-version": return False
    return (relative.startswith(("usr/bin/winlux", "usr/share/winlux/", "usr/lib/winlux/", "opt/winlux/",
                                "usr/share/themes/Winlux/", "usr/share/icons/Winlux/", "usr/share/icons/Winlux-Sombre/",
                                "usr/share/thumbnailers/winlux",
                                "usr/share/doc/winlux-desktop/"))
            or relative.startswith("usr/share/applications/winlux")
            # Xorg : seuls les fichiers Winlux (20-winlux-display.conf), jamais 40-libinput.conf.
            or relative.startswith("usr/share/X11/xorg.conf.d/") and "winlux" in Path(relative).name
            # udev : seules les règles Winlux (60-winlux-rfkill.rules).
            or relative.startswith("usr/lib/udev/rules.d/") and "winlux" in Path(relative).name
            or relative == "usr/share/mime/packages/winlux.xml"
            or relative == "usr/share/thumbnailers/winlux-windows.thumbnailer"
            or relative == "usr/share/dbus-1/services/org.freedesktop.Notifications.service"
            or relative == "usr/share/dbus-1/services/org.freedesktop.ScreenSaver.service"
            # Sans Thunar, l'Explorateur Winlux sert seul FileManager1 (#799).
            or relative == "usr/share/dbus-1/services/org.freedesktop.FileManager1.service"
            or relative == "usr/lib/NetworkManager/conf.d/90-winlux.conf"
            or relative == "usr/bin/systemctl"
            or relative in DIVERTED
            or relative == "usr/share/xsessions/winlux.desktop"
            or relative.startswith("usr/share/icons/") and Path(relative).name.lower().startswith("winlux"))

def dpkg_rules(root):
    """Filtres path-exclude/path-include de dpkg dans la base (#2743).

    dpkg lit /etc/dpkg/dpkg.cfg puis les fichiers de dpkg.cfg.d ; leur ordre
    alphabétique est une inférence de notre part (dpkg(1), FILES)."""
    files = [root / "etc/dpkg/dpkg.cfg"] + sorted((root / "etc/dpkg/dpkg.cfg.d").glob("*"))
    rules = []
    for config in files:
        if not config.is_file(): continue
        for line in config.read_text(errors="replace").splitlines():
            option, _, pattern = line.strip().partition("=")
            if option in ("path-exclude", "path-include") and pattern:
                rules.append((option == "path-exclude", pattern))
    return rules

def dpkg_filtered(relative, rules):
    """dpkg(1) : les filtres passent dans l'ordre, la dernière règle qui
    correspond décide ; « * » et « ? » correspondent aussi à « / », comme fnmatch."""
    path = "/" + relative; excluded = False
    for exclude, pattern in rules:
        if fnmatch.fnmatchcase(path, pattern): excluded = exclude
    return excluded

def build(stage, base, output):
    output.parent.mkdir(parents=True, exist_ok=True)
    version = (stage / "usr/share/winlux/version").read_text().strip().removeprefix("v")
    subprocess.run(["dpkg", "--validate-version", version], check=True)
    with tempfile.TemporaryDirectory(prefix="native-apt-", dir=stage.parent) as temporary:
        work = Path(temporary); native = work / "root"; native.mkdir()
        with tarfile.open(base) as archive:
            special = {canonical(item.name): [item.uid, item.gid, item.mode]
                       for item in archive.getmembers()
                       if (item.isfile() or item.isdir()) and (item.uid or item.gid or item.mode & 0o7022)}
            archive.extractall(native, filter="tar")
        status = native / "var/lib/dpkg/status"
        if not status.is_file() or not (native / "usr/share/winlux/apt-base").is_file():
            raise ValueError("A configured native APT base is required")
        owned = owned_paths(native)
        kernel = work / "kernel"; (kernel / "DEBIAN").mkdir(parents=True)
        for relative in ("boot/vmlinuz", "lib/modules", "usr/share/winlux/kernel-version"):
            source = stage / relative; target = kernel / canonical(relative)
            target.parent.mkdir(parents=True, exist_ok=True)
            if source.is_dir(): shutil.copytree(source, target, symlinks=True)
            else: shutil.copy2(source, target)
        release = (stage / "usr/share/winlux/kernel-version").read_text().strip()
        # Le noyau voyage aussi sous /usr/lib/modules/<release>/vmlinuz : c'est là
        # que winlux-ab le prend pour une mise à jour (#182), /boot n'étant jamais
        # écrit par dpkg dans l'emplacement B. La version suit celle de Winlux,
        # pour qu'un même noyau avec un autre initramfs monte aussi.
        shutil.copy2(stage / "boot/vmlinuz", kernel / f"usr/lib/modules/{release}/vmlinuz")
        package_version = f"{release}+{version}"
        subprocess.run(["dpkg", "--validate-version", package_version], check=True)
        (kernel / "DEBIAN/control").write_text(
            f"Package: winlux-kernel\nVersion: {package_version}\nArchitecture: amd64\n"
            "Maintainer: Winlux <winlux@localhost>\nEssential: yes\nProtected: yes\n"
            # Le pilote NVIDIA signé d'Ubuntu dépend de « linux-image-<version> » :
            # c'est ce noyau-ci. Sans cela, APT installerait le paquet Ubuntu, dont
            # le script relance update-grub et remplacerait le menu Winlux.
            f"Provides: linux-image-{release}, linux-image-unsigned-{release}\n"
            "Depends: kmod\nDescription: Winlux factory kernel and matching drivers\n")
        kernel_deb = output.with_name("winlux-kernel.deb")
        subprocess.run(["dpkg-deb", "--root-owner-group", "--build", str(kernel), str(kernel_deb)], check=True)
        package = work / "package"; package.mkdir()
        # /etc and profile seeds are initial-install defaults, never an update payload.
        for directory in ("root", "etc/winlux", "etc/binfmt.d", "boot", "lib/modules"):
            source = stage / directory
            if source.exists():
                destination = native / canonical(directory)
                destination.parent.mkdir(parents=True, exist_ok=True)
                shutil.copytree(source, destination, dirs_exist_ok=True, symlinks=True)
        # Native distribution tools and libraries always win over host copies.
        for directory in ("usr", "bin", "sbin", "lib", "lib64", "opt/winlux"):
            source = stage / directory
            if not source.is_dir() or source.is_symlink(): continue
            for current, folders, files in os.walk(source, followlinks=False):
                links = [name for name in folders if (Path(current) / name).is_symlink()]
                folders[:] = [name for name in folders if name not in links]
                for name in files + links:
                    path = Path(current) / name; relative = canonical(str(path.relative_to(stage)))
                    if not winlux_path(relative): continue
                    if relative == "usr/libexec/xscreensaver/xscreensaver-gfx.real": continue
                    if relative in owned and relative not in DIVERTED: continue
                    # Shared caches must be regenerated by native tools.
                    if relative.endswith((".cache", "gschemas.compiled")): continue
                    target = package / relative; target.parent.mkdir(parents=True, exist_ok=True)
                    if target.exists() or target.is_symlink(): continue
                    if path.is_symlink(): target.symlink_to(os.readlink(path))
                    else: shutil.copy2(path, target)
        shutil.copy2(stage / "init", package / "init")
        # APT installation/removal regenerates the existing XDG application catalogue.
        hooks = package / "etc/apt/apt.conf.d"; hooks.mkdir(parents=True)
        (hooks / "90winlux-desktop").write_text(
            'DPkg::Post-Invoke { "if test -x /usr/bin/winlux-applications; then /usr/bin/winlux-applications refresh; fi"; };\n'
            'DPkg::Post-Invoke { "if test -x /usr/share/winlux/apt-service-hook; then /usr/share/winlux/apt-service-hook; fi"; };\n'
            # Mise à jour préparée : refaite si un logiciel est installé avant le redémarrage (#1347).
            'DPkg::Post-Invoke { "if test -x /usr/bin/winlux-ab; then /usr/bin/winlux-ab refresh-later || true; fi"; };\n')
        # XFCE ne revient jamais par APT (#799), sans Conflicts qui bloquerait
        # la mise à jour des systèmes installés avec XFCE (#1443).
        preferences = package / "etc/apt/preferences.d"; preferences.mkdir(parents=True)
        blocked = runpy.run_path(str(Path(__file__).with_name("prepare-apt-base.py")))["XFCE_BLOCKED"]
        (preferences / "90winlux-no-xfce").write_text(xfce_pin(blocked))
        # Fiches AppStream (DEP-11) des dépôts, lues par la Boutique : icônes et
        # liste complète (#2185). Dans le paquet, pour arriver aussi par mise à jour.
        shutil.copy2(Path(__file__).resolve().parent.parent / "integration/apt/50winlux-appstream",
                     hooks / "50winlux-appstream")
        # Un fichier que dpkg n'écrirait pas sur une installation existante
        # serait « missing » pour dpkg --verify, et la mise à jour reviendrait
        # à la version précédente (#2743) : le paquet n'en contient aucun.
        rules = dpkg_rules(native)
        filtered = sorted(str(path.relative_to(package)) for path in package.rglob("*")
                          if not path.is_dir() and dpkg_filtered(str(path.relative_to(package)), rules))
        if filtered:
            raise ValueError("winlux-desktop contient des fichiers exclus par dpkg (dpkg.cfg.d) : "
                             + ", ".join(filtered[:20]))
        metadata = package / "DEBIAN"; metadata.mkdir()
        base = runpy.run_path(str(Path(__file__).with_name("prepare-apt-base.py")))
        installed_kib = (sum(path.lstat().st_size for path in package.rglob("*") if path.is_file() and not path.is_symlink()) + 1023) // 1024
        (metadata / "control").write_text(
            f"Package: winlux-desktop\nVersion: {version}\nArchitecture: amd64\n"
            f"Installed-Size: {installed_kib}\n"
            "Maintainer: Winlux <winlux@localhost>\nSection: metapackages\nPriority: required\n"
            "Essential: yes\nProtected: yes\n"
            "Depends: " + ", ".join(base["DESKTOP_REQUIRED"]) + "\n"
            "Description: Winlux desktop and runtime integration on native APT\n")
        (metadata / "preinst").write_text('#!/bin/sh\nset -e\n' + ''.join(
            'dpkg-divert --root="${DPKG_ROOT:-/}" --package winlux-desktop --add --rename '
            f'--divert /{path}.distribution /{path}\n' for path in DIVERTED))
        (metadata / "preinst").chmod(0o755)
        (metadata / "postinst").write_text('#!/bin/sh\nset -e\n'
            'test -z "${DPKG_ROOT:-}" || exit 0\n'
            'update-desktop-database /usr/share/applications\n'
            'update-mime-database /usr/share/mime\n'
            '# Icônes Prisme : cache GTK des thèmes clair et sombre.\n'
            'if command -v gtk-update-icon-cache >/dev/null; then\n'
            '    for theme in Winlux Winlux-Sombre; do\n'
            '        test -f /usr/share/icons/$theme/index.theme && gtk-update-icon-cache -f -q /usr/share/icons/$theme || true\n'
            '    done\n'
            'fi\n'
            '# Menu GRUB court et noyau silencieux sur les installations existantes.\n'
            'if test -x /usr/share/winlux/boot-menu; then /usr/share/winlux/boot-menu || true; fi\n')
        (metadata / "postinst").chmod(0o755)
        (metadata / "conffiles").write_text("/etc/apt/apt.conf.d/90winlux-desktop\n/etc/apt/apt.conf.d/50winlux-appstream\n"
                                            "/etc/apt/preferences.d/90winlux-no-xfce\n")
        output.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(["dpkg-deb", "--root-owner-group", "--build", str(package), str(output)], check=True)
        # Our scripts explicitly honour DPKG_ROOT and do not execute programs from
        # the target on the build host. Base maintainer scripts ran only in the VM.
        subprocess.run(["fakeroot", "dpkg", "--root=" + str(native), "--no-triggers",
                        "--log=" + str(native / "var/log/dpkg.log"),
                        "--force-not-root", "--force-script-chrootless", "--install", str(kernel_deb), str(output)], check=True)
        cache = native / "var/cache/winlux"; cache.mkdir(parents=True, exist_ok=True)
        shutil.copy2(output, cache / "installed.deb")
        for directory in ("dev", "proc", "sys", "run", "tmp"):
            (native / directory).mkdir(exist_ok=True)
        (native / "tmp").chmod(0o1777)
        # A native base must never be updated by the legacy file-tree installer.
        (native / "usr/share/winlux/update-backend").write_text("apt\n")
        # Image creation is unprivileged and normalizes ownership. Restore the
        # base's service accounts and special modes once, before starting APT
        # or any daemon. Never repeat this over later user-installed packages.
        (native / "usr/share/winlux/apt-base-permissions.json").write_text(json.dumps(special))
        previous = stage.with_name(stage.name + ".before-apt")
        if previous.exists(): raise ValueError(f"Preserved stage already exists: {previous}")
        stage.rename(previous)
        shutil.move(native, stage)
    print(f"Native APT stage: {stage}; package: {output}")

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage", type=Path); parser.add_argument("base", type=Path)
    parser.add_argument("--package", type=Path, default=Path("build/winlux-desktop.deb"))
    args = parser.parse_args()
    build(args.stage.resolve(), args.base.resolve(), args.package.resolve())
