#!/usr/bin/python3
"""Mises à jour A/B de Winlux (#31) : deux emplacements système, une réserve.

    winlux-ab prepare PAQUET.deb VERSION [--kernel NOYAU.deb --initramfs INITRAMFS
                      [--kernel-release RELEASE]]
                                           installe la mise à jour dans l'emplacement B
    winlux-ab status                       état (clé=valeur)
    winlux-ab confirm                      le bureau a tenu : la version à l'essai est validée
    winlux-ab rollback [RAISON]            revenir à la réserve au prochain démarrage (manual, session)
    winlux-ab discard                      oublier une mise à jour préparée non appliquée
    winlux-ab refresh                      refaire la préparation si des paquets ont changé depuis
    winlux-ab refresh-later                idem, en fond, après la fin d'APT (crochet DPkg::Post-Invoke)

Le système actif n'est jamais modifié pendant une mise à jour. `prepare`
construit l'emplacement B (`/.winlux-ab/b`) à partir du système actif : liens
physiques pour /usr et /opt/winlux (seuls les fichiers que le paquet change
prennent de la place, dpkg remplaçant chaque fichier par renommage), copie de
/var/lib/dpkg et de /init. dpkg y installe le paquet sans chroot
(`--root`, `--force-script-chrootless` : les scripts du paquet respectent
DPKG_ROOT), puis vérifie chaque fichier installé. Au redémarrage, `/init`
appelle `winlux --ab-boot` (runtime/src/abslots.rs) qui échange atomiquement
les deux emplacements : l'ancienne version devient la réserve, la seule
gardée. Trois démarrages sans bureau, ou un bureau en échec, ramènent la
réserve.

Avec --kernel et --initramfs (#182), le paquet winlux-kernel est installé
dans B avec le bureau ; B garde aussi les modules du noyau qui tourne, pour
démarrer sur l'un ou l'autre. Le nouveau noyau et l'initramfs sont posés à
côté du jeu stable dans /boot et GRUB les tente une seule fois
(scripts/winlux-kernel-sets.py) ; `confirm` les rend stables si le bureau a
tenu avec eux, `rollback` revient aussi au noyau d'avant.

Un paquet qui demande un paquet Ubuntu absent ne peut pas s'installer ainsi
(dpkg n'a pas le réseau) : code de sortie 3, le client de mise à jour garde
alors l'installation APT habituelle.
"""
import importlib.machinery
import importlib.util
import os
from pathlib import Path
import shutil
import stat
import subprocess
import sys

ROOT = Path(os.environ.get("WINLUX_AB_ROOT", "/"))
DIR = ROOT / ".winlux-ab"
SLOT = DIR / "b"
STATE = DIR / "state"
PACKAGE = "winlux-desktop"
# Chemins échangés au démarrage : même liste que runtime/src/abslots.rs.
PAIRS = ("usr", "var/lib/dpkg", "opt/winlux", "init")
HARDLINKED = ("usr", "opt/winlux")
NEEDS_APT = 3
KERNEL_PACKAGE = "winlux-kernel"


def kernel_sets():
    """scripts/winlux-kernel-sets.py, ou /usr/bin/winlux-kernel-sets à côté de ce script."""
    here = Path(__file__).resolve().parent
    for path in (here / "winlux-kernel-sets", here / "winlux-kernel-sets.py"):
        if path.is_file():
            loader = importlib.machinery.SourceFileLoader("winlux_kernel_sets", str(path))
            spec = importlib.util.spec_from_loader("winlux_kernel_sets", loader)
            module = importlib.util.module_from_spec(spec)
            loader.exec_module(module)
            return module
    return None


def module_trees(root):
    folder = root / "usr/lib/modules"
    return {p.name for p in folder.iterdir() if p.is_dir() and not p.is_symlink()} if folder.is_dir() else set()


def owned_releases(admin):
    """Versions de noyau dont les modules appartiennent au paquet winlux-kernel."""
    try:
        lines = (admin / "info" / f"{KERNEL_PACKAGE}.list").read_text().splitlines()
    except OSError:
        return set()
    releases = set()
    for line in lines:
        parts = line.strip("/").split("/")
        for index in range(len(parts) - 2):
            if parts[index:index + 2] == ["lib", "modules"]:
                releases.add(parts[index + 2])
                break
    return releases


def keep_kernel_modules(sets):
    """B démarre sur le nouveau noyau et sur le noyau stable (repli de GRUB,
    entrée « noyau précédent ») : leurs modules y restent, les autres
    anciens arbres que dpkg ne possède plus s'en vont."""
    values = sets.read_env() if sets else {}
    keep = owned_releases(SLOT / "var/lib/dpkg")
    keep |= {values.get("wlx_stable_release", ""), values.get("wlx_prev_release", "")}
    if ROOT == Path("/"):
        keep.add(os.uname().release)
    keep.discard("")
    active = module_trees(ROOT)
    for release in sorted(keep & active - module_trees(SLOT)):
        (SLOT / "usr/lib/modules" / release).parent.mkdir(parents=True, exist_ok=True)
        link_tree(ROOT / "usr/lib/modules" / release, SLOT / "usr/lib/modules" / release)
    for release in sorted(module_trees(SLOT) - keep):
        remove(SLOT / "usr/lib/modules" / release)


def read_state():
    try:
        text = STATE.read_text()
    except OSError:
        return {}
    return dict(line.split("=", 1) for line in text.splitlines() if "=" in line)


def write_state(state):
    DIR.mkdir(mode=0o700, exist_ok=True)
    temporary = STATE.with_suffix(".tmp")
    with temporary.open("w") as handle:
        handle.write("".join(f"{k}={v}\n" for k, v in sorted(state.items())))
        handle.flush()
        os.fsync(handle.fileno())
    temporary.replace(STATE)
    descriptor = os.open(DIR, os.O_RDONLY)
    try:
        os.fsync(descriptor)
    finally:
        os.close(descriptor)


def link_tree(source, target):
    """Copie de `source` en liens physiques : dossiers recréés avec leurs
    droits et propriétaires, fichiers liés, liens symboliques recopiés."""
    for folder, directories, files in os.walk(source):
        relative = Path(folder).relative_to(source)
        destination = target / relative
        info = os.lstat(folder)
        destination.mkdir(exist_ok=True)
        for name in files + [d for d in directories if os.path.islink(os.path.join(folder, d))]:
            path = Path(folder) / name
            if path.is_symlink():
                os.symlink(os.readlink(path), destination / name)
                os.lchown(destination / name, path.lstat().st_uid, path.lstat().st_gid)
            elif stat.S_ISREG(path.lstat().st_mode):
                os.link(path, destination / name)
            # Fichiers spéciaux (tubes, périphériques) : jamais dans /usr.
        directories[:] = [d for d in directories if not os.path.islink(os.path.join(folder, d))]
        os.chown(destination, info.st_uid, info.st_gid)
        os.chmod(destination, stat.S_IMODE(info.st_mode))


def copy_path(source, target):
    target.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(["cp", "-a", str(source), str(target)], check=True)


def package_files(admin):
    path = admin / "info" / f"{PACKAGE}.list"
    try:
        return path.read_text().splitlines()
    except OSError:
        return []


def copy_etc(files, source_root, target):
    """Fichiers du paquet sous /etc, depuis la racine donnée."""
    for name in files:
        if not name.startswith("/etc/"):
            continue
        path = source_root / name.lstrip("/")
        if path.is_file() or path.is_symlink():
            copy_path(path, target / name[len("/etc/"):])


def remove(path):
    if path.is_dir() and not path.is_symlink():
        shutil.rmtree(path)
    elif path.exists() or path.is_symlink():
        path.unlink()


def dpkg_stamp():
    info = (ROOT / "var/lib/dpkg/status").stat()
    return f"{int(info.st_mtime)}.{info.st_mtime_ns % 1_000_000_000}"


def dpkg(*args):
    command = ["dpkg", "--root=" + str(SLOT), "--log=" + str(SLOT / "var/log/dpkg.log")]
    if os.geteuid() != 0:
        command.append("--force-not-root")
    return subprocess.run(command + list(args), capture_output=True, text=True)


def refresh_caches():
    """Ce que le postinst fait sur un système actif, appliqué à B."""
    tools = [["update-desktop-database", str(SLOT / "usr/share/applications")],
             ["update-mime-database", str(SLOT / "usr/share/mime")]]
    for theme in ("Winlux", "Winlux-Sombre"):
        if (SLOT / "usr/share/icons" / theme / "index.theme").is_file():
            tools.append(["gtk-update-icon-cache", "-f", "-q", str(SLOT / "usr/share/icons" / theme)])
    for tool in tools:
        if shutil.which(tool[0]):
            subprocess.run(tool, capture_output=True)


def tree_bytes(path):
    total = 0
    for folder, _, files in os.walk(path):
        for name in files:
            try:
                total += os.lstat(os.path.join(folder, name)).st_size
            except OSError:
                pass
    return total


def check_space(package):
    """Place nécessaire : le paquet décompressé, la copie de /var/lib/dpkg et
    une marge de 256 Mio. Refus clair plutôt qu'un emplacement B à moitié écrit."""
    field = subprocess.run(["dpkg-deb", "-f", str(package), "Installed-Size"],
                           capture_output=True, text=True).stdout.strip()
    unpacked = int(field) * 1024 if field.isdigit() else package.stat().st_size * 4
    needed = unpacked + tree_bytes(ROOT / "var/lib/dpkg") + 256 * 1024 * 1024
    free = shutil.disk_usage(ROOT).free
    if free < needed:
        raise RuntimeError(f"Espace insuffisant pour préparer la mise à jour : {needed // 1048576} Mio "
                           f"nécessaires, {free // 1048576} Mio libres. Rien n’a été modifié.")


def prepare(package, version, kernel=None, new_initramfs=None, release=""):
    check_space(package)
    if (kernel is None) != (new_initramfs is None):
        raise RuntimeError("--kernel et --initramfs vont ensemble.")
    if kernel is not None:
        name = subprocess.run(["dpkg-deb", "-f", str(kernel), "Package"], capture_output=True, text=True).stdout.strip()
        if name != KERNEL_PACKAGE:
            raise RuntimeError(f"{kernel} n’est pas le paquet {KERNEL_PACKAGE}.")
        if not Path(new_initramfs).is_file():
            raise RuntimeError(f"initramfs introuvable : {new_initramfs}")
    state = read_state()
    if state.get("state") == "trial":
        raise RuntimeError("La version précédente est encore à l’essai : redémarrez et attendez sa validation.")
    current_version = (ROOT / "usr/share/winlux/version").read_text().strip() if (ROOT / "usr/share/winlux/version").is_file() else ""
    # Jamais une version plus ancienne (#1260) : le retour en arrière passe
    # par la réserve (rollback), pas par une préparation.
    offered = subprocess.run(["dpkg-deb", "-f", str(package), "Version"], capture_output=True, text=True).stdout.strip()
    if current_version and offered and subprocess.run(
            ["dpkg", "--compare-versions", offered, "gt", current_version.removeprefix("v")],
            stderr=subprocess.DEVNULL).returncode != 0:
        raise RuntimeError(f"Le paquet {offered} n’est pas plus récent que la version installée "
                           f"{current_version} : préparation refusée. Rien n’a été modifié.")
    # L'ancienne réserve laisse la place : on ne garde qu'une version précédente.
    DIR.mkdir(mode=0o700, exist_ok=True)
    os.chmod(DIR, 0o700)
    STATE.unlink(missing_ok=True)
    remove(SLOT)
    SLOT.mkdir(mode=0o755)
    for relative in HARDLINKED:
        if (ROOT / relative).is_dir():
            (SLOT / relative).parent.mkdir(parents=True, exist_ok=True)
            link_tree(ROOT / relative, SLOT / relative)
    # Instant de la copie de la base dpkg (#1347) : un paquet installé
    # pendant la préparation la rend périmée, jamais ignoré.
    stamp = dpkg_stamp()
    copy_path(ROOT / "var/lib/dpkg", SLOT / "var/lib/dpkg")
    if (ROOT / "init").is_file():
        copy_path(ROOT / "init", SLOT / "init")
    for relative in ("bin", "lib", "lib64", "sbin"):
        if (ROOT / relative).is_symlink():
            os.symlink(os.readlink(ROOT / relative), SLOT / relative)
    (SLOT / "var/log").mkdir(parents=True, exist_ok=True)
    (SLOT / "tmp").mkdir(mode=0o1777, exist_ok=True)
    before = package_files(ROOT / "var/lib/dpkg")
    copy_etc(before, ROOT, SLOT / "etc-current")
    # dpkg lit sa configuration et les fichiers de configuration du paquet
    # dans <racine>/etc.
    if (ROOT / "etc/dpkg").is_dir():
        copy_path(ROOT / "etc/dpkg", SLOT / "etc/dpkg")
    copy_etc(before, ROOT, SLOT / "etc")
    packages = [str(package)] + ([str(kernel)] if kernel is not None else [])
    result = dpkg("--force-script-chrootless", "--no-triggers", "--force-confold", "--install", *packages)
    if result.returncode != 0:
        output = result.stdout + result.stderr
        remove(SLOT)
        if "dependency problems" in output or "dépendances" in output:
            print(output, file=sys.stderr)
            return NEEDS_APT
        raise RuntimeError("Installation dans l’emplacement B impossible :\n" + output[-2000:])
    installed = (SLOT / "usr/share/winlux/version").read_text().strip() if (SLOT / "usr/share/winlux/version").is_file() else ""
    if version and installed.removeprefix("v") != version.removeprefix("v"):
        remove(SLOT)
        raise RuntimeError(f"Version installée dans l’emplacement B incorrecte : {installed}")
    sets = kernel_sets() if kernel is not None else None
    if kernel is not None:
        keep_kernel_modules(sets)
    refresh_caches()
    report = dpkg("--verify", PACKAGE, *([KERNEL_PACKAGE] if kernel is not None else []))
    problems = [line for line in report.stdout.splitlines()
                if line.strip() and not (len(line) > 10 and line[10] == "c")]
    if problems:
        remove(SLOT)
        raise RuntimeError("Fichiers incorrects dans l’emplacement B :\n" + "\n".join(problems[:20]))
    copy_etc(package_files(SLOT / "var/lib/dpkg"), SLOT, SLOT / "etc-next")
    remove(SLOT / "etc")
    state = {"state": "prepared", "version": installed, "previous_version": current_version,
             "dpkg_status": stamp}
    if sets is not None:
        result, detail = stage_kernel(sets, installed or version, release, new_initramfs)
        state["kernel"] = result
        print(f"kernel={result}: {detail}")
    else:
        # Un ancien jeu à l'essai (mise à jour abandonnée) ne doit plus démarrer.
        sets = kernel_sets()
        if sets is not None and sets.ENV.is_file():
            sets.clear_try(sets.read_env())
    for pair in PAIRS:
        if (SLOT / pair).exists() and (ROOT / pair).exists():
            state[f"next_ino.{pair}"] = str((SLOT / pair).lstat().st_ino)
            state[f"current_ino.{pair}"] = str((ROOT / pair).lstat().st_ino)
    os.sync()
    write_state(state)
    print(f"Mise à jour {installed} prête dans l’emplacement B : elle s’appliquera au prochain démarrage.")
    return 0


def stage_kernel(sets, version, release, new_initramfs):
    """Noyau et initramfs de B posés dans /boot, à l'essai une fois."""
    release = release or next(iter(sorted(owned_releases(SLOT / "var/lib/dpkg"))), "")
    vmlinuz = SLOT / "usr/lib/modules" / release / "vmlinuz"
    if not vmlinuz.is_file():
        # Ancien paquet winlux-kernel : dpkg a écrit le noyau dans B/boot.
        vmlinuz = SLOT / "boot/vmlinuz"
    if not release or not vmlinuz.is_file():
        return "skipped", "noyau introuvable dans le paquet winlux-kernel"
    try:
        return sets.stage(vmlinuz, new_initramfs, version, release)
    finally:
        remove(SLOT / "boot")



def confirm():
    state = read_state()
    if state.get("state") == "trial":
        state["state"] = "confirmed"
        state.pop("boots", None)
        sets = kernel_sets()
        if sets is not None and sets.ENV.is_file():
            outcome = sets.confirm()
            if outcome != "none":
                state["kernel_result"] = outcome
                print("Noyau : " + ("le nouveau devient le noyau de référence" if outcome == "promoted"
                                    else "le nouveau n’a pas atteint le bureau, l’ancien reste"))
        write_state(state)
        print("Version validée : " + state.get("version", ""))
    return 0


def rollback(reason="manual"):
    state = read_state()
    if state.get("state") not in ("trial", "confirmed"):
        raise RuntimeError("Aucune version de réserve disponible.")
    sets = kernel_sets()
    if sets is not None and sets.ENV.is_file():
        values = sets.read_env()
        trial_set = values.get("wlx_try_set", "")
        if reason == "session" and state.get("state") == "trial" and trial_set and sets.booted_suffix() == trial_set:
            # Le bureau a échoué sur le nouveau noyau : c'est lui qu'on écarte.
            # La version à l'essai repart sur le noyau stable, qui a ses modules dans B.
            sets.clear_try(values)
            state["kernel_result"] = "failed"
            write_state(state)
            print("Nouveau noyau écarté : redémarrage sur le noyau de référence, version à l’essai gardée.")
            return 0
        sets.revert(state.get("kernel_result") == "promoted")
    state["state"] = "rollback"
    state["reason"] = reason
    write_state(state)
    print("Retour à " + state.get("previous_version", "la version précédente") + " au prochain démarrage.")
    return 0


def discard():
    state = read_state()
    if state.get("state") in ("prepared", "stale"):
        STATE.unlink(missing_ok=True)
        remove(SLOT)
        sets = kernel_sets()
        if sets is not None and sets.ENV.is_file():
            sets.clear_try(sets.read_env())
    return 0


CACHED = ROOT / "var/cache/winlux/installed.deb"
INHIBIT = ROOT / "run/winlux/update-inhibit"
DPKG_LOCKS = (ROOT / "var/lib/dpkg/lock-frontend", ROOT / "var/lib/dpkg/lock")


def dpkg_locked():
    import fcntl
    for path in DPKG_LOCKS:
        try:
            with open(path, "r+") as handle:
                fcntl.lockf(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except FileNotFoundError:
            continue
        except OSError:
            return True
    return False


def publish_inhibit():
    """/run/winlux est collant et ouvert à tous : le drapeau est écrit dans un
    temporaire à nom imprévisible puis renommé, jamais en suivant un fichier
    ou un lien qu'un compte aurait posé d'avance (comme publish_run, #644)."""
    import tempfile
    INHIBIT.parent.mkdir(parents=True, exist_ok=True)
    fd, temporary = tempfile.mkstemp(prefix=".update-inhibit.", dir=INHIBIT.parent)
    try:
        with os.fdopen(fd, "w") as out:
            out.write(str(os.getpid()))
        os.chmod(temporary, 0o644)
        os.replace(temporary, INHIBIT)
    except BaseException:
        try:
            os.unlink(temporary)
        except OSError:
            pass
        raise


CACHED_KERNEL = ROOT / "var/cache/winlux/installed-kernel.deb"
CACHED_INITRAMFS = ROOT / "var/cache/winlux/installed-initramfs.cpio.gz"
KERNEL_STAGED = ROOT / "var/lib/winlux/kernel-staged"


def cached_kernel():
    """Noyau et initramfs gardés par le client quand winlux-ab les a posés à
    l'essai (#182) ; (None, None, "") sinon."""
    try:
        release = KERNEL_STAGED.read_text().split()[0]
    except (OSError, IndexError):
        return None, None, ""
    if not CACHED_KERNEL.is_file() or not CACHED_INITRAMFS.is_file():
        return None, None, ""
    return CACHED_KERNEL, CACHED_INITRAMFS, release


def refresh():
    """Logiciel installé entre la préparation et le redémarrage (#1347) :
    l'emplacement B est refait depuis le paquet gardé en cache, pour que le
    redémarrage applique la mise à jour sans perdre ce logiciel. L'arrêt
    attend la fin (drapeau update-inhibit, lu par winlux-update --busy)."""
    for _ in range(3):
        state = read_state()
        if state.get("state") != "prepared" or state.get("dpkg_status") == dpkg_stamp():
            return 0
        version = state.get("version", "")
        offered = subprocess.run(["dpkg-deb", "-f", str(CACHED), "Version"], capture_output=True,
                                 text=True).stdout.strip() if CACHED.is_file() else ""
        if not offered or offered != version.removeprefix("v"):
            return 0
        publish_inhibit()
        try:
            print(f"Paquets modifiés depuis la préparation : mise à jour {version} préparée de nouveau.")
            kernel = cached_kernel()
            # Avec le noyau livré (#182, PR 1361) : sans lui, prepare annulerait
            # l'essai du nouveau noyau.
            prepare(CACHED, version, *kernel) if kernel[0] else prepare(CACHED, version)
        finally:
            INHIBIT.unlink(missing_ok=True)
    return 0


def refresh_later():
    """Crochet APT : rend la main tout de suite, attend la fin d'APT puis refait."""
    state = read_state()
    if state.get("state") != "prepared" or state.get("dpkg_status") == dpkg_stamp():
        return 0
    if os.fork():
        return 0
    os.setsid()
    import time
    for _ in range(600):
        if not dpkg_locked():
            break
        time.sleep(1)
    # Journal dans un dossier de root, jamais dans /run/winlux ouvert à tous ;
    # s'il ne s'ouvre pas, le rafraîchissement a lieu quand même.
    log = ROOT / "var/lib/winlux/ab-refresh.log"
    try:
        log.parent.mkdir(parents=True, exist_ok=True)
        fd = os.open(log, os.O_WRONLY | os.O_CREAT | os.O_APPEND | os.O_NOFOLLOW, 0o644)
    except OSError:
        fd = os.open(os.devnull, os.O_WRONLY)
    os.dup2(fd, 1); os.dup2(fd, 2)
    try:
        refresh()
    except (OSError, RuntimeError, subprocess.SubprocessError) as error:
        print(error, file=sys.stderr)
    sys.stdout.flush(); sys.stderr.flush()
    os._exit(0)


def status():
    state = read_state()
    for key in ("state", "version", "previous_version", "boots", "reason", "error"):
        if key in state:
            print(f"{key}={state[key]}")
    print("reserve=" + ("yes" if state.get("state") in ("trial", "confirmed") else "no"))
    if "kernel_result" in state:
        print("kernel_result=" + state["kernel_result"])
    sets = kernel_sets()
    if sets is not None and sets.ENV.is_file():
        values = sets.read_env()
        print("kernel_stable=" + values.get("wlx_stable_release", ""))
        print("kernel_prev=" + values.get("wlx_prev_release", ""))
        print("kernel_try=" + values.get("wlx_try_release", ""))
    return 0


def main(argv):
    if len(argv) >= 2 and argv[1] == "status":
        return status()
    if os.geteuid() != 0 and ROOT == Path("/"):
        print("Droits administrateur requis.", file=sys.stderr)
        return 1
    if len(argv) >= 4 and argv[1] == "prepare":
        options, rest = {}, argv[4:]
        while rest:
            if len(rest) < 2 or rest[0] not in ("--kernel", "--initramfs", "--kernel-release"):
                print(__doc__, file=sys.stderr)
                return 2
            options[rest[0]] = rest[1]
            rest = rest[2:]
        kernel = Path(options["--kernel"]) if "--kernel" in options else None
        new_initramfs = Path(options["--initramfs"]) if "--initramfs" in options else None
        return prepare(Path(argv[2]), argv[3], kernel, new_initramfs, options.get("--kernel-release", ""))
    if len(argv) == 3 and argv[1] == "rollback" and argv[2] in ("manual", "session"):
        return rollback(argv[2])
    commands = {"confirm": confirm, "rollback": rollback, "discard": discard, "refresh": refresh,
                "refresh-later": refresh_later}
    if len(argv) == 2 and argv[1] in commands:
        return commands[argv[1]]()
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv))
    except (OSError, RuntimeError, subprocess.SubprocessError) as error:
        print(error, file=sys.stderr)
        sys.exit(1)
