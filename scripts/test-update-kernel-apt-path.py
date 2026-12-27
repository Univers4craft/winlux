#!/usr/bin/python3
"""Noyau posé quand le bureau s'installe avec APT sur place (#1478).

Sans root, sur des dossiers temporaires : les modules du noyau stable
survivent au remplacement du paquet winlux-kernel, le jeu est posé à l'essai
et noté, un paquet qui ne s'installe pas laisse le bureau tranquille,
kernel_pending reconnaît un bureau à jour dont le noyau manque, et un bureau
qui échoue sur le noyau à l'essai écarte ce noyau, pas la version.
"""
import hashlib
from pathlib import Path
import runpy
import subprocess
import tempfile

project = Path(__file__).resolve().parent.parent
module = runpy.run_path(str(project / "scripts/winlux-update-apt.py"), run_name="kernel_apt_test")
g = module["manifest"].__globals__
failures = 0
def check(condition, label):
    global failures
    print(("ok   " if condition else "FAIL ") + label); failures += not condition

KERNEL = {"kernel_asset": "winlux-kernel-6.18.70-winlux+0.2.23.deb", "kernel_sha256": "b" * 64, "kernel_bytes": "20",
          "kernel_release": "6.18.70-winlux", "initramfs_asset": "winlux-initramfs-v0.2.23.cpio.gz",
          "initramfs_sha256": "c" * 64, "initramfs_bytes": "30"}

class Sets:
    """winlux-kernel-sets simulé : note ce qu'on lui demande."""
    def __init__(self, root, values):
        self.ENV = root / "grubenv"; self.ENV.write_text("x"); self.values = dict(values)
        self.staged = None; self.cleared = False; self.booted = ""; self.boot = root / "boot"
    def kernel(self, suffix=""): return self.boot / f"vmlinuz{suffix}"
    def durable_replace(self, path, data): Path(path).write_bytes(data)
    def read_env(self): return dict(self.values)
    def stage(self, vmlinuz, initramfs, version, release):
        self.staged = (Path(vmlinuz).read_text(), version, release)
        return "staged", f"noyau {release} à l'essai"
    def booted_suffix(self): return self.booted
    def clear_try(self, values): self.cleared = True
    def confirm(self): return "none"

with tempfile.TemporaryDirectory() as temporary:
    root = Path(temporary)
    modules = root / "modules"; modules.mkdir()
    stable = modules / "7.0.0-48-generic"; (stable / "kernel").mkdir(parents=True)
    (stable / "kernel/virtio.ko.zst").write_text("module stable")
    state = root / "state"; state.mkdir()
    g["MODULES"] = modules
    g["KERNEL_STAGED"] = state / "kernel-staged"
    g["phase"] = lambda *a: None
    g["public_write"] = lambda path, text: Path(path).write_text(text)

    (root / "boot").mkdir(); (root / "boot/vmlinuz").write_text("noyau ubuntu")
    def install_like_dpkg(package):
        # dpkg remplace winlux-kernel : l'ancien arbre part, le nouveau arrive,
        # et le paquet écrit son noyau dans /boot/vmlinuz.
        subprocess.run(["rm", "-rf", str(stable)], check=True)
        (root / "boot/vmlinuz").write_text("noyau winlux")
        new = modules / "6.18.70-winlux"; new.mkdir()
        (new / "vmlinuz").write_text("noyau winlux")
    g["install_kernel_package"] = install_like_dpkg
    sets = Sets(root, {"wlx_stable_release": "7.0.0-48-generic"})
    files = [root / "k.part", root / "i.part"]
    for f in files: f.write_text("x")
    result = g["stage_kernel_in_place"](KERNEL, files, "v0.2.23", sets)
    check(result == "staged", "noyau posé après une installation APT sur place")
    check((stable / "kernel/virtio.ko.zst").read_text() == "module stable",
          "modules du noyau stable remis après le remplacement du paquet (repli de GRUB)")
    check(sets.staged == ("noyau winlux", "v0.2.23", "6.18.70-winlux"), "vmlinuz du paquet passé à winlux-kernel-sets")
    check((root / "boot/vmlinuz").read_text() == "noyau ubuntu",
          "/boot/vmlinuz d'origine remis : l'entrée « noyau précédent » garde l'ancien noyau")
    check(g["KERNEL_STAGED"].read_text() == g["kernel_marker"](KERNEL), "noyau noté : pas retéléchargé")
    check(not any(p.name.startswith(".winlux-keep-") for p in modules.iterdir()), "copie de garde retirée")

    # Paquet du noyau refusé par APT : rien de posé, bureau inchangé, arbre gardé.
    g["KERNEL_STAGED"].unlink()
    def failing(package):
        subprocess.run(["rm", "-rf", str(stable)], check=True)
        raise subprocess.CalledProcessError(100, "apt-get")
    g["install_kernel_package"] = failing
    sets = Sets(root, {"wlx_stable_release": "7.0.0-48-generic"})
    result = g["stage_kernel_in_place"](KERNEL, files, "v0.2.23", sets)
    check(result == "skipped" and sets.staged is None, "paquet du noyau en échec : skipped, rien de posé")
    check((stable / "kernel/virtio.ko.zst").is_file(), "paquet du noyau en échec : modules stables toujours là")

    # Sans winlux-kernel-sets : rien n'est installé.
    called = []
    g["install_kernel_package"] = lambda package: called.append(package)
    g["kernel_sets"] = lambda: None
    check(g["stage_kernel_in_place"](KERNEL, files, "v0.2.23") == "skipped" and not called,
          "pas de winlux-kernel-sets : noyau inchangé, paquet non installé")

    # kernel_pending : bureau à jour (v0.2.23), noyau du manifeste absent.
    g["installed_version"] = lambda: "v0.2.23"
    pending_sets = Sets(root, {"wlx_stable_release": "7.0.0-48-generic"})
    g["kernel_sets"] = lambda: pending_sets
    data = {"version": "v0.2.23", **KERNEL}
    g["KERNEL_STAGED"].unlink(missing_ok=True)
    check(g["kernel_pending"](data) == KERNEL, "bureau à jour sans son noyau : noyau attendu")
    pending_sets.ENV = root / "absent"
    check(g["kernel_pending"](data) == KERNEL, "v0.2.22 sans bloc d'environnement GRUB : noyau attendu quand même")
    check(g["kernel_pending"]({**data, "version": "v0.2.24"}) is None, "version plus récente : chemin normal, pas ce rattrapage")
    check(g["kernel_pending"]({k: v for k, v in data.items() if not k.startswith(("kernel_", "initramfs_"))}) is None,
          "manifeste sans noyau : rien à rattraper")
    g["KERNEL_STAGED"].write_text(g["kernel_marker"](KERNEL))
    check(g["kernel_pending"](data) is None, "noyau déjà noté (posé ou refusé) : rien à rattraper")
    g["KERNEL_STAGED"].unlink()
    pending_sets.values["wlx_stable_release"] = "6.18.70-winlux"
    check(g["kernel_pending"](data) is None, "noyau déjà de référence : rien à rattraper")

    # Bureau en échec démarré sur le noyau à l'essai : ce noyau est écarté.
    g["ab_state"] = lambda: {}
    restarted = []
    g["restart"] = lambda: restarted.append(1)
    trial = Sets(root, {"wlx_try_set": "-v0.2.23"}); trial.booted = "-v0.2.23"
    g["kernel_sets"] = lambda: trial
    check(g["session_failed"]() is True and trial.cleared and restarted, "bureau en échec sur le noyau à l'essai : noyau écarté, redémarrage")

    # Rattrapage : mode --apply-kernel (jamais --apply), journal hors de /run/winlux.
    started = []
    g["STATE"] = state
    g["read"] = lambda path: ("format=3" if str(path).endswith("available-manifest") else "")
    g["manifest"] = lambda text: data
    g["kernel_pending"] = lambda d: KERNEL
    g["busy"] = lambda: False
    g["paused_until"] = lambda: 0
    class Popen:
        def __init__(self, command, **options): started.append((command, options))
    g["subprocess"] = type("S", (), {"Popen": Popen, "DEVNULL": subprocess.DEVNULL, "STDOUT": subprocess.STDOUT})
    g["kernel_catch_up"]()
    check(started and started[0][0][-1] == "--apply-kernel", "rattrapage lancé en --apply-kernel, pas --apply")
    check((state / "kernel-catch-up.log").is_file(), "journal du rattrapage dans le dossier d'état root")
    started.clear(); g["paused_until"] = lambda: 1
    g["kernel_catch_up"]()
    check(not started, "mises à jour en pause : pas de rattrapage")

raise SystemExit(1 if failures else 0)
