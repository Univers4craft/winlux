#!/usr/bin/env python3
"""Jeux de démarrage (#182) : menu GRUB mis à niveau, nouveau noyau posé à
côté du stable et tenté une fois, promu quand le bureau a tenu, écarté sinon,
et winlux-ab prepare --kernel qui garde dans B les modules des deux noyaux."""
import gzip
import importlib.machinery
import importlib.util
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

project = Path(__file__).resolve().parent.parent
failures = []


def ok(condition, message):
    print(("ok   " if condition else "ÉCHEC ") + message)
    if not condition:
        failures.append(message)


def load(root, cmdline):
    os.environ["WINLUX_AB_ROOT"] = str(root)
    os.environ["WINLUX_CMDLINE"] = str(cmdline)
    loader = importlib.machinery.SourceFileLoader("sets", str(project / "scripts/winlux-kernel-sets.py"))
    spec = importlib.util.spec_from_loader("sets", loader)
    module = importlib.util.module_from_spec(spec)
    loader.exec_module(module)
    return module


# Menu tel que l'écrit l'installateur (installation chiffrée, menu verrouillé).
GRUB = """set default=0
set winlux_efi_args=
set timeout=1
set timeout_style=hidden
set superusers="winlux-verrou"
menuentry "Winlux Desktop" --unrestricted {
    search --no-floppy --fs-uuid 1111-aaaa --set=root
    linux /boot/vmlinuz root=/dev/mapper/winlux rw rootwait rootfstype=ext4 init=/init console=tty1 quiet winlux.interactive=1 winlux.luks=UUID=22 $winlux_efi_args
    initrd /boot/winlux-initramfs.cpio.gz
}
menuentry "Windows" --unrestricted {
    insmod chain
    chainloader /EFI/Microsoft/Boot/bootmgfw.efi
}
menuentry "Winlux diagnostic" --unrestricted --hotkey=d {
    search --no-floppy --fs-uuid 1111-aaaa --set=root
    linux /boot/vmlinuz root=/dev/mapper/winlux rw rootwait rootfstype=ext4 init=/init console=ttyS0,115200n8 $winlux_efi_args
    initrd /boot/winlux-initramfs.cpio.gz
}
menuentry "Winlux secours (restauration ou console)" --unrestricted --hotkey=s {
    search --no-floppy --fs-uuid 1111-aaaa --set=root
    linux /boot/vmlinuz root=/dev/mapper/winlux rw rootwait rootfstype=ext4 console=tty1 winlux.recovery=1 $winlux_efi_args
    initrd /boot/winlux-initramfs.cpio.gz
}
"""


def initramfs_bytes(tag, keymap=None, sets=None):
    data = gzip.compress(sets.cpio_newc([("init", 0o100755, f"#!/bin/sh\n# {tag}\n".encode())]))
    return sets.with_keymap(data, keymap) if keymap else data


with tempfile.TemporaryDirectory() as temp:
    work = Path(temp)
    root = work / "racine"
    (root / "boot/grub").mkdir(parents=True)
    cmdline = work / "cmdline"
    cmdline.write_text("BOOT_IMAGE=/boot/vmlinuz root=/dev/mapper/winlux\n")
    sets = load(root, cmdline)

    # ── menu ──
    new = sets.migrate_grub_text(GRUB)
    ok(new is not None and sets.MARKER in new, "menu Winlux mis au format des jeux")
    ok(sets.migrate_grub_text(new) == new, "mise à niveau idempotente")
    ok("if linux /boot/vmlinuz${wlx_try_set}; then" in new
       and new.index("if linux /boot/vmlinuz${wlx_try_set}") < new.index('set wlx_set="$wlx_try_set"'),
       "noyau à l'essai chargé d'abord : refusé par GRUB, le bureau démarre le jeu stable (#1365)")
    probe = new[new.index("            # Chargé une fois ici"):new.index("        fi\n    fi\nfi\n")]
    first = ('            set wlx_set="$wlx_try_set"\n            set wlx_panic=panic=10\n')
    old = new.replace(sets.PRELUDE_VERSION + "\n", "").replace(probe, first)
    upgraded = sets.migrate_grub_text(old)
    ok(upgraded is not None and sets.PRELUDE_VERSION in upgraded and upgraded.count("load_env") == 1
       and 'menuentry "Winlux (noyau précédent)"' in upgraded, "prélude d'un menu déjà migré mis à jour")
    # Menu migré sans verrou, puis verrouillé par winlux-boot-menu.sh (#237) :
    # le verrou atterrit dans le prélude et doit survivre à sa mise à jour.
    unlocked = old.replace('set superusers="winlux-verrou"\n', "").replace(" --unrestricted", "")
    menu = work / "menu-verrou.cfg"
    menu.write_text(unlocked.replace("set timeout=1\n", "set timeout=8\n"))
    subprocess.run(["sh", str(project / "scripts/winlux-boot-menu.sh")], env=dict(os.environ, WINLUX_GRUB_CFG=str(menu),
                   WINLUX_GRUB_UNLOCKED=str(work / "absent")), capture_output=True)
    relocked = menu.read_text()
    upgraded = sets.migrate_grub_text(relocked)
    ok('set superusers="winlux-verrou"' in relocked and upgraded is not None
       and upgraded.count('set superusers="winlux-verrou"') == 1, f"verrou du menu gardé quand le prélude change ({relocked.count("set superusers")} {upgraded.count("set superusers") if upgraded else None})")
    ok("linux /boot/vmlinuz${wlx_set} root=/dev/mapper/winlux" in new and "$winlux_efi_args $wlx_panic" in new,
       "bureau et diagnostic : jeu choisi, panic=10 seulement à l'essai")
    ok('set wlx_panic="panic=10 winlux.kernel_try=1"' in new, "essai signalé à /init : un système introuvable redémarre sur le stable (#1374)")
    ok("initrd /boot/winlux-initramfs${wlx_set}.cpio.gz" in new, "initramfs du même jeu")
    ok('menuentry "Winlux (noyau précédent)" --unrestricted {' in new and "/boot/vmlinuz${wlx_prev} " in new
       and new.index('if [ -n "$wlx_prev" ]') < new.index("Winlux (noyau précédent)"),
       "entrée « noyau précédent » seulement si un jeu précédent existe, verrouillée comme les autres")
    secours = new[new.index('menuentry "Winlux secours'):]
    ok("/boot/vmlinuz${wlx_stable} " in secours and "wlx_set" not in secours,
       "le secours ne démarre jamais le jeu à l'essai")
    ok("chainloader /EFI/Microsoft/Boot/bootmgfw.efi" in new and new.count("search --no-floppy --fs-uuid 1111-aaaa") == 5,
       "entrée Windows intacte, prélude avec la recherche de /boot")
    ok(sets.migrate_grub_text(GRUB.replace("    initrd /boot/winlux-initramfs.cpio.gz\n", "", 1)) is None,
       "installation sans initramfs : menu laissé tel quel")
    ok(sets.migrate_grub_text("menuentry \"Ubuntu\" {\n linux /vmlinuz\n}\n") is None, "menu étranger laissé tel quel")
    candidate = work / "grub-new.cfg"
    candidate.write_text(new)
    if shutil.which("grub-script-check"):
        check = subprocess.run(["grub-script-check", str(candidate)], capture_output=True, text=True)
        ok(check.returncode == 0, f"grub-script-check accepte le menu ({check.stdout.strip()[-200:]})")
    else:
        print("saut  grub-script-check absent")

    # ── bloc d'environnement ──
    block = sets.env_block({"wlx_try": "1", "wlx_try_set": "-v0.2.23"})
    ok(len(block) == 1024 and block.startswith(b"# GRUB Environment Block\n"), "bloc GRUB de 1024 octets")
    (root / "boot/grub/winlux-kernel.env").write_bytes(block)
    ok(sets.read_env().get("wlx_try_set") == "-v0.2.23", "bloc relu")
    inode = (root / "boot/grub/winlux-kernel.env").stat().st_ino
    sets.write_env({"wlx_try": "0"})
    ok((root / "boot/grub/winlux-kernel.env").stat().st_ino == inode and sets.read_env().get("wlx_try") == "0",
       "bloc réécrit sur place, même fichier pour GRUB (#1379)")
    sets.write_env({"wlx_try": "1", "wlx_try_set": "-v0.2.23"})
    (root / "boot/grub/winlux-kernel.env").write_bytes(block.replace(b"-v0.2.23", b"-../etc/"))
    ok(sets.read_env().get("wlx_try_set") == "", "suffixe illisible ignoré (aucun chemin inattendu)")
    (root / "boot/grub/winlux-kernel.env").unlink()

    # ── jeu à l'essai ──
    (root / "boot/grub/grub.cfg").write_text(GRUB)
    kmap = b"clavier azerty\n"
    (root / "boot/vmlinuz").write_bytes(b"noyau 7.0.0-48\n")
    (root / "boot/winlux-initramfs.cpio.gz").write_bytes(initramfs_bytes("v0.2.22", kmap, sets))
    ok(sets.boot_keymap(root / "boot/winlux-initramfs.cpio.gz") == kmap, "disposition du clavier lue dans l'initramfs installé")
    new_kernel = work / "vmlinuz-new"
    new_kernel.write_bytes(b"noyau 7.0.0-56\n")
    new_initramfs = work / "initramfs-new.gz"
    new_initramfs.write_bytes(initramfs_bytes("v0.2.23", sets=sets))
    result, detail = sets.stage(new_kernel, new_initramfs, "v0.2.23", "7.0.0-56-generic")
    ok(result == "staged", f"nouveau jeu posé ({detail})")
    ok((root / "boot/vmlinuz").read_bytes() == b"noyau 7.0.0-48\n", "jeu stable intact")
    ok((root / "boot/vmlinuz-v0.2.23").read_bytes() == b"noyau 7.0.0-56\n", "nouveau noyau à côté")
    ok(sets.boot_keymap(root / "boot/winlux-initramfs-v0.2.23.cpio.gz") == kmap,
       "clavier de la phrase secrète repris dans le nouvel initramfs (LUKS)")
    env = sets.read_env()
    ok(env.get("wlx_try") == "1" and env.get("wlx_try_set") == "-v0.2.23", f"jeu à l'essai une fois ({env})")
    ok(sets.MARKER in (root / "boot/grub/grub.cfg").read_text()
       and (root / "boot/grub/grub.cfg.before-kernel-sets").read_text() == GRUB, "menu mis à niveau, ancien gardé")
    again, why = sets.stage(root / "boot/vmlinuz", root / "boot/winlux-initramfs.cpio.gz", "v0.2.23", "x")
    ok(again == "unchanged" and sets.read_env().get("wlx_try_set", "") == "" and not (root / "boot/vmlinuz-v0.2.23").exists(),
       f"noyau identique au stable : rien à l'essai, jeu abandonné effacé ({again} {why})")
    sets.stage(new_kernel, new_initramfs, "v0.2.23", "7.0.0-56-generic")

    # GRUB a tenté le jeu (wlx_try=0), mais le bureau est arrivé sur le stable.
    env = sets.read_env(); env["wlx_try"] = "0"; sets.write_env(env)
    ok(sets.confirm() == "failed" and not (root / "boot/vmlinuz-v0.2.23").exists()
       and sets.read_env().get("wlx_stable", "") == "", "noyau qui n'atteint pas le bureau : écarté, stable gardé")

    # Préparé puis démarré sur le nouveau jeu : promu.
    sets.stage(new_kernel, new_initramfs, "v0.2.23", "7.0.0-56-generic")
    ok(sets.confirm() == "none", "pas encore tenté (aucun redémarrage) : rien ne change")
    env = sets.read_env(); env["wlx_try"] = "0"; sets.write_env(env)
    cmdline.write_text("BOOT_IMAGE=/boot/vmlinuz-v0.2.23 root=/dev/mapper/winlux\n")
    ok(sets.booted_suffix() == "-v0.2.23", "jeu démarré lu dans BOOT_IMAGE")
    ok(sets.confirm() == "promoted", "bureau tenu sur le nouveau noyau : promu")
    env = sets.read_env()
    ok(env.get("wlx_stable") == "-v0.2.23" and env.get("wlx_stable_release") == "7.0.0-56-generic"
       and env.get("wlx_prev") == "-installe", f"stable = nouveau jeu, précédent = jeu d'origine ({env})")
    ok((root / "boot/vmlinuz").read_bytes() == b"noyau 7.0.0-56\n"
       and (root / "boot/vmlinuz-installe").read_bytes() == b"noyau 7.0.0-48\n",
       "noms d'origine = nouveau stable (menus anciens), ancien noyau gardé à part")
    ok((root / "boot/.vmlinuz.previous").read_bytes() == b"noyau 7.0.0-48\n",
       "ancien fichier des noms d'origine gardé entier pour GRUB jusqu'à la mise à jour suivante (#1379)")

    # Retour sur la réserve : elle n'a que les modules de l'ancien noyau.
    sets.stage(new_kernel, new_initramfs, "v0.2.24", "7.0.0-56-generic")
    ok(not (root / "boot/.vmlinuz.previous").exists() and not (root / "boot/.winlux-initramfs.cpio.gz.previous").exists(),
       "copie de sûreté effacée à la mise à jour suivante")
    sets.clear_try(sets.read_env())
    ok(sets.revert(True) == "reverted", "retour : l'ancien noyau redevient stable")
    env = sets.read_env()
    ok(env.get("wlx_stable") == "-installe" and env.get("wlx_prev", "") == ""
       and (root / "boot/vmlinuz").read_bytes() == b"noyau 7.0.0-48\n"
       and not (root / "boot/vmlinuz-v0.2.23").exists(), f"jeu d'avant rétabli, nouveau effacé ({env})")

    # ── winlux-ab prepare --kernel ──
    cmdline.write_text("BOOT_IMAGE=/boot/vmlinuz root=/dev/mapper/winlux\n")
    abroot = work / "ab"
    admin = abroot / "var/lib/dpkg"
    for folder in ("info", "updates"):
        (admin / folder).mkdir(parents=True)
    (admin / "status").write_text("")
    (admin / "available").write_text("")
    (abroot / "var/log").mkdir(parents=True)
    (abroot / "boot/grub").mkdir(parents=True)
    (abroot / "boot/grub/grub.cfg").write_text(GRUB)
    (abroot / "boot/vmlinuz").write_bytes(b"noyau 7.0.0-48\n")
    (abroot / "boot/winlux-initramfs.cpio.gz").write_bytes(initramfs_bytes("v0.3.0", sets=sets))

    def package(name, version, files):
        tree = work / f"{name}-{version}"
        (tree / "DEBIAN").mkdir(parents=True)
        (tree / "DEBIAN/control").write_text(f"Package: {name}\nVersion: {version}\nArchitecture: all\n"
                                             "Maintainer: Winlux <winlux@localhost>\nDescription: test\n")
        for relative, text in files.items():
            (tree / relative).parent.mkdir(parents=True, exist_ok=True)
            (tree / relative).write_text(text)
        output = tree.with_suffix(".deb")
        subprocess.run(["dpkg-deb", "--root-owner-group", "--build", str(tree), str(output)], check=True, capture_output=True)
        return output

    desktop = lambda v: package("winlux-desktop", v, {"usr/share/winlux/version": f"v{v}\n", "init": f"# {v}\n"})
    old_kernel = package("winlux-kernel", "7.0.0-48-generic", {"boot/vmlinuz": "noyau 7.0.0-48\n",
                                                               "usr/lib/modules/7.0.0-48-generic/modules.dep": "48\n"})
    force = [] if os.geteuid() == 0 else ["--force-not-root"]
    subprocess.run(["dpkg", "--root=" + str(abroot), *force, "--force-script-chrootless", "--log=/dev/null",
                    "--install", str(desktop("0.3.0")), str(old_kernel)], check=True, capture_output=True)
    kernel_deb = package("winlux-kernel", "7.0.0-56-generic+0.3.1",
                         {"usr/lib/modules/7.0.0-56-generic/vmlinuz": "noyau 7.0.0-56\n",
                          "usr/lib/modules/7.0.0-56-generic/modules.dep": "56\n"})
    environment = dict(os.environ, WINLUX_AB_ROOT=str(abroot), WINLUX_CMDLINE=str(cmdline))
    # Noyau stable connu de l'environnement (sinon : uname -r du système qui tourne).
    (abroot / "boot/grub/winlux-kernel.env").write_bytes(sets.env_block({"wlx_stable_release": "7.0.0-48-generic"}))
    run = subprocess.run([sys.executable, "-B", str(project / "scripts/winlux-ab.py"), "prepare", str(desktop("0.3.1")),
                          "v0.3.1", "--kernel", str(kernel_deb), "--initramfs", str(new_initramfs),
                          "--kernel-release", "7.0.0-56-generic"], capture_output=True, text=True, env=environment)
    ok(run.returncode == 0 and "kernel=staged" in run.stdout, f"prepare --kernel : prêt ({(run.stdout + run.stderr).strip()[-300:]})")
    slot = abroot / ".winlux-ab/b"
    ok((slot / "usr/lib/modules/7.0.0-56-generic/modules.dep").is_file()
       and (slot / "usr/lib/modules/7.0.0-48-generic/modules.dep").is_file(),
       "B a les modules du nouveau noyau et ceux du noyau stable")
    ok(not (slot / "boot").exists() and (abroot / "boot/vmlinuz").read_bytes() == b"noyau 7.0.0-48\n",
       "rien sous B/boot, noyau stable intact")
    ok((abroot / "boot/vmlinuz-v0.3.1").read_bytes() == b"noyau 7.0.0-56\n", "nouveau noyau posé dans /boot")
    status = subprocess.run([sys.executable, "-B", str(project / "scripts/winlux-ab.py"), "status"],
                            capture_output=True, text=True, env=environment).stdout
    ok("kernel_try=7.0.0-56-generic" in status and "kernel_stable=7.0.0-48-generic" in status, f"état ({status.strip()})")
    discard = subprocess.run([sys.executable, "-B", str(project / "scripts/winlux-ab.py"), "discard"],
                             capture_output=True, text=True, env=environment)
    ok(discard.returncode == 0 and not (abroot / "boot/vmlinuz-v0.3.1").exists()
       and sets.read_env(abroot / "boot/grub/winlux-kernel.env").get("wlx_try", "0") == "0",
       "mise à jour abandonnée : le nouveau noyau ne sera pas tenté")

for name, needle in ((project / "scripts/stage-desktop-components.sh", "winlux-kernel-sets"),
                     (project / "scripts/stage-apt-root.py", "usr/lib/modules/{release}/vmlinuz")):
    ok(needle in name.read_text(), f"{name.name} : {needle}")

if failures:
    raise SystemExit(f"\n{len(failures)} échec(s)")
print("\nJeux de démarrage : tout est bon")
