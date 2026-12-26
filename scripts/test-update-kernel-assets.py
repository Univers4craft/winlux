#!/usr/bin/python3
"""Noyau et initramfs livrés par la mise à jour (#182), côté client.

Sur un système isolé, sans root : champs du manifeste signé (tous ou aucun),
fichiers vérifiés par taille et SHA-256, options --kernel passées à
winlux-ab prepare, et repli sur le bureau seul avec un winlux-ab ancien.
"""
import hashlib
import os
from pathlib import Path
import runpy
import tempfile

project = Path(__file__).resolve().parent.parent
module = runpy.run_path(str(project / "scripts/winlux-update-apt.py"), run_name="kernel_test")
g = module["manifest"].__globals__
BASE = ("format=3\nbackend=apt\nbase=ubuntu-resolute\nversion=v0.2.30\nscope=system\naction=reboot\n"
        "asset=winlux-desktop-v0.2.30.deb\nsha256=" + "a" * 64 + "\ndownload_bytes=10\nunpacked_kib=10\n")
KERNEL = ("kernel_asset=winlux-kernel-7.0.0-48-generic+0.2.30.deb\nkernel_sha256=" + "b" * 64 + "\nkernel_bytes=20\n"
          "kernel_release=7.0.0-48-generic\ninitramfs_asset=winlux-initramfs-v0.2.30.cpio.gz\n"
          "initramfs_sha256=" + "c" * 64 + "\ninitramfs_bytes=30\n")
failures = 0
def check(condition, label):
    global failures
    print(("ok   " if condition else "FAIL ") + label); failures += not condition

def refused(text):
    try: g["manifest"](text)
    except ValueError: return True
    return False

check(g["kernel_fields"](g["manifest"](BASE)) is None, "manifeste sans noyau : accepté, rien à poser")
fields = g["kernel_fields"](g["manifest"](BASE + KERNEL))
check(fields and fields["kernel_release"] == "7.0.0-48-generic", "manifeste avec noyau : champs lus")
check(refused(BASE + "".join(KERNEL.splitlines(True)[:-1])), "noyau incomplet (sans initramfs_bytes) : refusé")
check(refused(BASE + KERNEL.replace("winlux-kernel-7", "../kernel-7")), "nom de paquet de noyau hors motif : refusé")
check(refused(BASE + KERNEL.replace(".cpio.gz", ".sh")), "initramfs hors motif : refusé")
check(refused(BASE + KERNEL.replace("kernel_release=7.0.0-48-generic", "kernel_release=../x")), "version de noyau invalide : refusée")
check(refused(BASE + KERNEL.replace("kernel_bytes=20", "kernel_bytes=0")), "taille nulle : refusée")
check(refused(BASE + KERNEL.replace("b" * 64, "B" * 64)), "empreinte mal formée : refusée")

with tempfile.TemporaryDirectory() as temporary:
    root = Path(temporary)
    good = b"noyau de test\n"
    (root / "winlux-kernel-x.deb").write_bytes(good)
    manifest_path = root / "manifest"; manifest_path.write_text("x")
    helper = root / "helper"
    helper.write_text("#!/bin/sh\nsha256sum \"$2\" | cut -d' ' -f1\n"); helper.chmod(0o755)
    cache = root / "cache"; cache.mkdir()
    digest = hashlib.sha256(good).hexdigest()
    path = g["fetch_asset"](manifest_path, "v1", "winlux-kernel-x.deb", digest, str(len(good)), cache, str(helper))
    check(path.read_bytes() == good and path.name == f"download-{digest}.part", "noyau local copié et vérifié")
    for size, sha, label in ((len(good) + 1, digest, "taille fausse"), (len(good), "d" * 64, "empreinte fausse")):
        try:
            g["fetch_asset"](manifest_path, "v1", "winlux-kernel-x.deb", sha, str(size), cache, str(helper)); ok = False
        except ValueError:
            ok = not (cache / f"download-{sha}.part").exists()
        check(ok, f"{label} : refusée et fichier supprimé")

    # winlux-ab simulé : note ses arguments ; « ancien » refuse les options (code 2).
    log = root / "calls"
    for old in (False, True):
        tool = root / ("ab-old" if old else "ab-new")
        tool.write_text("#!/bin/sh\necho \"$*\" >> " + str(log) + "\n"
                        + ('test "$#" -gt 3 && exit 2\n' if old else 'test "$#" -gt 3 && echo kernel=staged\n')
                        + "exit 0\n")
        tool.chmod(0o755)
        g["AB_TOOL"] = str(tool); g["ab_possible"] = lambda: True; g["phase"] = lambda *a: None
        log.write_text("")
        ready = g["ab_prepare"](root / "d.deb", "v0.2.30", (root / "k.deb", root / "i.gz", "7.0.0-48-generic"))
        calls = log.read_text().splitlines()
        check(g["KERNEL_RESULT"] == ("" if old else "staged"), ("ancien" if old else "récent") + " : réponse noyau lue (" + repr(g["KERNEL_RESULT"]) + ")")
        if old:
            check(ready and len(calls) == 2 and "--kernel" not in calls[1], "winlux-ab ancien : bureau préparé sans le noyau")
        else:
            check(ready and len(calls) == 1 and f"--kernel {root}/k.deb --initramfs {root}/i.gz --kernel-release 7.0.0-48-generic" in calls[0],
                  "winlux-ab récent : --kernel, --initramfs et --kernel-release passés")

# Publication : build-apt-update.py joint le noyau et l'initramfs au manifeste.
import subprocess
with tempfile.TemporaryDirectory() as temporary:
    root = Path(temporary)
    def deb(name, version, folder):
        (folder / "DEBIAN").mkdir(parents=True)
        (folder / "DEBIAN/control").write_text(f"Package: {name}\nVersion: {version}\nArchitecture: amd64\n"
                                               "Maintainer: t <t@t>\nDescription: t\n")
        return folder
    stage = root / "stage"; (stage / "var/cache/winlux").mkdir(parents=True); (stage / "usr/share/winlux").mkdir(parents=True)
    (stage / "usr/share/winlux/kernel-version").write_text("7.0.0-48-generic\n")
    subprocess.run(["dpkg-deb", "--build", str(deb("winlux-desktop", "0.2.30", root / "d")),
                    str(stage / "var/cache/winlux/installed.deb")], check=True, capture_output=True)
    subprocess.run(["dpkg-deb", "--build", str(deb("winlux-kernel", "7.0.0-48-generic+0.2.30", root / "k")),
                    str(root / "winlux-kernel.deb")], check=True, capture_output=True)
    (root / "initramfs.cpio.gz").write_bytes(b"\x1f\x8b initramfs")
    output = root / "out"; output.mkdir()
    environment = dict(os.environ, WINLUX_UPDATE_KERNEL_DEB=str(root / "winlux-kernel.deb"),
                       WINLUX_UPDATE_INITRAMFS=str(root / "initramfs.cpio.gz"), WINLUX_UPDATE_NOTES=str(root / "none"))
    subprocess.run(["python3", str(project / "scripts/build-apt-update.py"), str(stage), "v0.2.30", str(output)],
                   check=True, capture_output=True, env=environment)
    published = g["kernel_fields"](g["manifest"]((output / "winlux-update-manifest.txt").read_text()))
    check(published and published["kernel_asset"] == "winlux-kernel-7.0.0-48-generic+0.2.30.deb"
          and published["initramfs_asset"] == "winlux-initramfs-v0.2.30.cpio.gz"
          and hashlib.sha256((output / published["kernel_asset"]).read_bytes()).hexdigest() == published["kernel_sha256"]
          and (output / published["initramfs_asset"]).stat().st_size == int(published["initramfs_bytes"]),
          "publication : noyau et initramfs joints, lisibles par le client")
    for leftover in output.iterdir(): leftover.unlink()
    environment["WINLUX_UPDATE_KERNEL"] = "0"
    subprocess.run(["python3", str(project / "scripts/build-apt-update.py"), str(stage), "v0.2.30", str(output)],
                   check=True, capture_output=True, env=environment)
    check(g["kernel_fields"](g["manifest"]((output / "winlux-update-manifest.txt").read_text())) is None,
          "publication sans noyau (WINLUX_UPDATE_KERNEL=0) : manifeste du bureau seul")

source = (project / "scripts/winlux-update-apt.py").read_text()
apply = source[source.index('phase("checking", 0'):]
check("kernel_fields(data) if ab_possible() else None" in apply, "noyau seulement sur le chemin A/B, jamais avec APT sur place")
check('KERNEL_RESULT == "staged"' in apply and 'KERNEL_RESULT in ("staged", "unchanged")' in apply,
      "noyau gardé et noté seulement si winlux-ab l'a pris")
check("read(KERNEL_STAGED) == kernel_marker(kernel)" in apply, "même noyau qu'au dernier passage : pas retéléchargé")
start = source.index("if args == [\"--boot\"]:"); boot = source[start:source.index("boot_guard()", start)]
check("CACHED_KERNEL.unlink" in boot and '!= "prepared"' in boot, "noyau gardé effacé au démarrage, sauf mise à jour encore préparée")
wrapper = (project / "scripts/winlux-update.sh").read_text()
check("installed-kernel.deb" in wrapper[wrapper.index("if test \"$*\" = --boot"):wrapper.index("exit 0\n    fi")],
      "démarrage rapide : un noyau gardé fait passer par le moteur, qui l'efface")
raise SystemExit(1 if failures else 0)
