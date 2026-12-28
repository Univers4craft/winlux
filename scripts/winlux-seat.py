#!/usr/bin/python3
"""Siège Winlux : le clavier, la souris et les manettes au seul compte à l'écran (#230).

Sans logind (et sans sa balise udev « uaccess »), chaque compte était mis
dans le groupe input : n'importe quel compte, même sans session ou en
arrière-plan, lisait les frappes de la personne à l'écran, mots de passe
compris. Le groupe ne sert plus à personne ; root, ici, donne au compte de la
session active une ACL POSIX lecture-écriture sur :

  - /dev/input/event* et /dev/input/js* (claviers, souris, manettes,
    interrupteur tablette, lus par le runtime pour XInput, DirectInput et
    les entrées brutes, et par winlux-rotation) ;
  - les /dev/hidraw* des fabricants listés dans 70-winlux-manettes.rules et
    71-winlux-eclairage.rules (hid.dll) ;
  - le son, la webcam et la carte graphique (#336) : /dev/snd/*,
    /dev/video*, /dev/media* et /dev/dri/card*, qui allaient aux groupes
    audio et video dont chaque compte était membre : n'importe quel compte
    enregistrait le micro ou filmait par la webcam de la personne à l'écran.
    Son et webcam n'ont pas de révocation : le programme d'un autre compte
    qui les tient (son PipeWire) est arrêté, le son suit la session au
    premier plan. /dev/dri/card* est seulement retiré aux nouvelles
    ouvertures (voir kept_open).

Rien d'autre n'est touché. L'ACL est retirée dès que la session n'est plus
active (changement de compte, fermeture, écran de connexion) : aucune ne
survit à une fermeture de session, et /dev est neuf à chaque démarrage.

    winlux-seat sync            compte actif d'après /run/winlux/sessions.txt
    winlux-seat grant COMPTE    donne le siège à ce compte
    winlux-seat revoke          retire le siège (écran de connexion)
    winlux-seat device CHEMIN   appareil branché : ACL du compte actif (udev)
    winlux-seat watch           ferme un appareil non révocable tenu par un
                                autre compte (descripteur reçu après coup)
    winlux-seat status          compte actif et appareils concernés
"""
import fcntl
import fnmatch
import glob
import os
import pwd
import re
import signal
import struct
import sys
import tempfile
import time
from pathlib import Path

ROOT = os.environ.get("WINLUX_SEAT_ROOT", "")
DEV = Path(ROOT + "/dev")
SYS = Path(ROOT + "/sys")
RUN = Path(ROOT + "/run/winlux")
RULES = [Path(ROOT + d) / name for d in ("/etc/udev/rules.d", "/usr/lib/udev/rules.d", "/lib/udev/rules.d")
         for name in ("70-winlux-manettes.rules", "71-winlux-eclairage.rules")]
# État du siège dans un dossier à root seul : /run/winlux est collant et
# ouvert à tous, un compte aurait pu y poser l'état à l'avance.
STATE_DIR = Path(ROOT + "/run/winlux-seat")
STATE = STATE_DIR / "seat-uid"
EVIOCREVOKE = 0x40044591  # _IOW('E', 0x91, int)
SYS_PIDFD_GETFD = 438
SYS_KCMP = 312  # x86_64
KCMP_FILES = 2
XATTR = "system.posix_acl_access"
# Format de l'attribut étendu POSIX (linux/posix_acl_xattr.h).
VERSION = 2
USER_OBJ, USER, GROUP_OBJ, MASK, OTHER = 0x01, 0x02, 0x04, 0x10, 0x20
UNDEFINED = 0xFFFFFFFF


def hid_patterns():
    """Motifs KERNELS== des règles hidraw de Winlux (« *:045E:* »…)."""
    patterns = []
    for rules in RULES:
        try:
            text = rules.read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        for line in text.splitlines():
            if line.lstrip().startswith("#") or "hidraw" not in line:
                continue
            match = re.search(r'KERNELS=="([^"]+)"', line)
            if match:
                patterns += [p.upper() for p in match.group(1).split("|") if p]
    return patterns


def hid_listed(node, patterns):
    """Le hidraw appartient à un fabricant listé (nom du parent HID)."""
    parent = os.path.basename(os.path.realpath(SYS / "class/hidraw" / node.name / "device")).upper()
    return any(fnmatch.fnmatchcase(parent, p) for p in patterns)


# Son, webcam et carte graphique (#336) : nom des nœuds sous /dev.
MEDIA = (("snd", r"[^/.]+"), ("", r"video\d+"), ("", r"media\d+"), ("dri", r"card\d+"))


def devices():
    found = [Path(p) for p in sorted(glob.glob(str(DEV / "input/event*")) + glob.glob(str(DEV / "input/js*")))]
    for folder, pattern in MEDIA:
        base = DEV / folder if folder else DEV
        try:
            names = sorted(os.listdir(base))
        except OSError:
            continue
        found += [base / n for n in names if re.fullmatch(pattern, n)]
    patterns = hid_patterns()
    if patterns:
        found += [Path(p) for p in sorted(glob.glob(str(DEV / "hidraw*"))) if hid_listed(Path(p), patterns)]
    return [p for p in found if p.is_char_device() and not p.is_symlink()]


def covered(path, patterns=None):
    """Un chemin donné par udev fait-il partie du siège ?"""
    path = Path(path)
    if path.parent == DEV / "input" and re.fullmatch(r"(event|js)\d+", path.name):
        return True
    if path.parent == DEV and re.fullmatch(r"hidraw\d+", path.name):
        return hid_listed(path, hid_patterns() if patterns is None else patterns)
    for folder, pattern in MEDIA:
        if path.parent == (DEV / folder if folder else DEV) and re.fullmatch(pattern, path.name):
            return True
    return False


def kept_open(target):
    """Appareil qu'un autre compte peut garder ouvert : l'ACL retirée lui
    interdit seulement de le rouvrir. Les manettes (js*, axes et boutons sans
    frappe) et la carte graphique (#336) : des programmes graphiques
    ordinaires tiennent /dev/dri/card0, les arrêter fermerait le navigateur
    du compte qui passe derrière ; la carte ne donne ni micro ni webcam."""
    name = os.path.basename(target)
    return name.startswith("js") or (os.path.basename(os.path.dirname(target)) == "dri" and name.startswith("card"))


def acl_for(mode, uid):
    """ACL : bits du propriétaire, du groupe et des autres, plus le compte."""
    owner, group, other = (mode >> 6) & 7, (mode >> 3) & 7, mode & 7
    entries = [(USER_OBJ, owner, UNDEFINED), (USER, 6, uid), (GROUP_OBJ, group, UNDEFINED),
               (MASK, 6 | group, UNDEFINED), (OTHER, other, UNDEFINED)]
    return struct.pack("<I", VERSION) + b"".join(struct.pack("<HHI", *e) for e in entries)


def acl_users(path):
    """Comptes nommés dans l'ACL d'un nœud."""
    try:
        data = os.getxattr(path, XATTR, follow_symlinks=False)
    except OSError:
        return []
    users = []
    for offset in range(4, len(data) - 7, 8):
        tag, _perm, ident = struct.unpack_from("<HHI", data, offset)
        if tag == USER:
            users.append(ident)
    return users


def clear(path):
    """Retire l'ACL et rend au groupe ses droits d'avant (le masque de
    l'ACL avait pris leur place dans le mode du nœud)."""
    try:
        data = os.getxattr(path, XATTR, follow_symlinks=False)
    except OSError:
        return
    group = None
    for offset in range(4, len(data) - 7, 8):
        tag, perm, _ident = struct.unpack_from("<HHI", data, offset)
        if tag == GROUP_OBJ:
            group = perm & 7
    try:
        os.removexattr(path, XATTR, follow_symlinks=False)
        if group is not None:
            mode = os.stat(path, follow_symlinks=False).st_mode & 0o7777
            os.chmod(path, (mode & ~0o070) | (group << 3))
    except (OSError, NotImplementedError):
        pass


def give(path, uid):
    try:
        mode = os.stat(path, follow_symlinks=False).st_mode
        os.setxattr(path, XATTR, acl_for(mode, uid), follow_symlinks=False)
        return True
    except OSError as error:
        print(f"winlux-seat : {path} : {error}", file=sys.stderr)
        return False


def trusted(path):
    """Fichier à root (ou au propriétaire de la racine de test), que ni le
    groupe ni les autres ne peuvent modifier."""
    try:
        info = os.stat(path, follow_symlinks=False)
    except OSError:
        return False
    owner = os.getuid() if ROOT else 0
    return info.st_uid == owner and not info.st_mode & 0o022 and Path(path).is_file() and not Path(path).is_symlink()


def current():
    """Compte qui a le siège ; None si l'état manque ou n'est pas sûr."""
    if not trusted(STATE) or not trusted_dir(STATE_DIR):
        return None
    try:
        value = STATE.read_text().strip()
        return int(value) if value.isdigit() else None
    except OSError:
        return None


def trusted_dir(path):
    try:
        info = os.stat(path, follow_symlinks=False)
    except OSError:
        return False
    owner = os.getuid() if ROOT else 0
    return info.st_uid == owner and not info.st_mode & 0o077 and not Path(path).is_symlink()


def save(uid):
    if STATE_DIR.is_symlink() or (STATE_DIR.exists() and not trusted_dir(STATE_DIR)):
        raise SystemExit(f"winlux-seat : {STATE_DIR} n'est pas sûr")
    STATE_DIR.mkdir(mode=0o700, parents=True, exist_ok=True)
    descriptor, tmp = tempfile.mkstemp(dir=STATE_DIR, prefix=".seat-uid.")
    with os.fdopen(descriptor, "w") as stream:
        stream.write("" if uid is None else f"{uid}\n")
    os.chmod(tmp, 0o644)
    os.replace(tmp, STATE)


def proc_uids(path):
    """uid réel, effectif, sauvé et de système de fichiers (fichier status)."""
    status = (path / "status").read_text()
    return {int(x) for x in next(l for l in status.splitlines() if l.startswith("Uid:")).split()[1:]}


def same_files(pid, tid):
    """Le fil tid partage-t-il la table de descripteurs du processus pid ?
    (kcmp KCMP_FILES ; None si on ne peut le savoir.)"""
    if ROOT:
        return None
    import ctypes
    libc = ctypes.CDLL(None, use_errno=True)
    result = libc.syscall(SYS_KCMP, pid, tid, KCMP_FILES, 0, 0)
    if result < 0:
        global KCMP_TOLD
        if not KCMP_TOLD:
            KCMP_TOLD = True
            print(f"winlux-seat : kcmp indisponible ({os.strerror(ctypes.get_errno())}) : "
                  "descripteurs des fils tenus pour à part", file=sys.stderr)
        return None
    return result == 0


KCMP_TOLD = False


def holders(paths, only=None):
    """(pid, uids, fd, chemin) des descripteurs ouverts sur ces appareils.

    fd est un entier pour la table du processus (celle que pidfd_getfd
    atteint), et un couple (fil, fd) pour un descripteur vu seulement dans
    la table d'un fil (#1453) : fil qui s'est fait sa propre table
    (unshare CLONE_FILES), ou fil encore vivant d'un processus dont le fil
    principal est sorti (zombie : /proc/<pid>/fd ne se lit plus). Un tel
    descripteur ne se récupère pas par le pidfd du processus : son
    programme est arrêté."""
    wanted = {os.path.realpath(p) for p in paths}
    found = []
    procs = [Path(ROOT + f"/proc/{only}")] if only else Path(ROOT + "/proc").glob("[0-9]*")

    def scan(directory):
        hits = []
        try:
            fds = list(directory.iterdir())
        except OSError:
            return hits
        for fd in fds:
            try:
                target = os.readlink(fd)
            except OSError:
                continue
            if target in wanted and fd.name.isdigit():
                hits.append((int(fd.name), target))
        return hits

    for proc in procs:
        try:
            # Pas le propriétaire de /proc/<pid> : un processus rendu non
            # « dumpable » y apparaît comme root. Les uid réel, effectif,
            # sauvé et de système de fichiers viennent de status.
            uid = proc_uids(proc)
            pid = int(proc.name)
        except (OSError, StopIteration, ValueError):
            continue
        main = scan(proc / "fd")
        found += [(pid, uid, fd, target) for fd, target in main]
        try:
            tasks = [t for t in (proc / "task").iterdir() if t.name.isdigit() and int(t.name) != pid]
        except OSError:
            tasks = []
        for task in tasks:
            tid = int(task.name)
            hits = scan(task / "fd")
            if not hits:
                continue
            # Sans réponse de kcmp, fermé par défaut : les descripteurs du fil
            # sont signalés même s'ils ressemblent à ceux du processus (même
            # numéro, même appareil), et le programme sera arrêté.
            if same_files(pid, tid):
                continue  # même table que le processus, déjà vue
            try:
                task_uid = proc_uids(task)  # un fil peut changer ses propres uid
            except (OSError, StopIteration, ValueError):
                task_uid = uid
            for fd, target in hits:
                found.append((pid, uid | task_uid, (tid, fd), target))
    return found


def fd_link(pid, fd):
    """Chemin /proc du descripteur, dans la table du fil s'il y a lieu."""
    if isinstance(fd, tuple):
        return f"/proc/{pid}/task/{fd[0]}/fd/{fd[1]}"
    return f"/proc/{pid}/fd/{fd}"

WATCHDOG_DELAY = float(os.environ.get("WINLUX_SEAT_WATCHDOG", "3"))  # le garde-fou dégèle au bout de ce délai, siège mort ou pas
FROZEN = STATE_DIR / "frozen"


def start_time(pid):
    """Date de démarrage du processus (champ 22 de stat) : un pid réutilisé
    n'a pas la même."""
    try:
        return (Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split())[19]
    except (OSError, IndexError):
        return None


def note_frozen(pid):
    with open(FROZEN, "a") as stream:
        stream.write(f"{pid} {start_time(pid)}\n")
        stream.flush()


def thaw_listed():
    """Dégèle chaque processus noté s'il est toujours le même."""
    try:
        lines = FROZEN.read_text().splitlines()
    except OSError:
        return
    for line in lines:
        try:
            pid, started = line.split()
            if start_time(int(pid)) == started:
                os.kill(int(pid), signal.SIGCONT)
        except (OSError, ValueError):
            pass
    try:
        FROZEN.unlink()
    except OSError:
        pass


def watchdog():
    """Garde-fou indépendant : un processus à part, détaché, qui dégèle
    tout ce qui a été noté au bout de WATCHDOG_DELAY, même si winlux-seat
    est tué entre le gel et le dégel."""
    try:
        FROZEN.unlink()
    except OSError:
        pass
    FROZEN.touch(mode=0o600)
    parent = os.pidfd_open(os.getpid())
    child = os.fork()
    if child == 0:
        try:
            os.setsid()
            signal.signal(signal.SIGTERM, signal.SIG_DFL)
            # Dégel seulement si winlux-seat est mort : tant qu'il vit, c'est
            # lui qui arrête les processus gelés (un dégel à heure fixe en
            # laisserait repartir pendant un long examen).
            import select
            while FROZEN.exists():
                ready, _, _ = select.select([parent], [], [], 0.5)
                if ready:
                    time.sleep(WATCHDOG_DELAY)
                    break
            if FROZEN.exists():
                with open(STATE_DIR / "seat.log", "a") as log:
                    log.write(f"{time.strftime('%H:%M:%S')} garde-fou : dégel après {WATCHDOG_DELAY:.0f} s\n")
                thaw_listed()
        finally:
            os._exit(0)
    os.close(parent)
    return child


def end_watchdog(child):
    try:
        FROZEN.unlink()
    except OSError:
        pass
    try:
        os.kill(child, signal.SIGKILL)
        os.waitpid(child, 0)
    except OSError:
        pass


def revoke_open(keep_uid):
    """Une ACL retirée ne ferme pas ce qui est déjà ouvert : les clavier,
    souris et manettes evdev ouverts par un autre compte sont révoqués
    (EVIOCREVOKE sur leur description de fichier, récupérée par
    pidfd_getfd), les js et hidraw, sans révocation possible, ferment avec
    leur programme."""
    if ROOT:
        return []
    import ctypes
    libc = ctypes.CDLL(None, use_errno=True)
    done = []
    paths = devices()

    def others(uids):
        # Tout compte de personne (uid 1000 et plus, hors nobody) autre que
        # celui qui garde le siège, comme uid_of() pour l'attribution ;
        # jamais root ni les démons. Ne dépend pas de l'état enregistré.
        return {u for u in uids if u >= 1000 and u != 65534 and u != keep_uid}

    # Pas de gel par SIGSTOP : il se voit (SIGCHLD, contrôle des tâches) et
    # sortait du premier plan les commandes du terminal du compte (#379).
    # Il n'en faut pas : l'ACL est déjà retirée, plus rien ne s'ouvre, et
    # une révocation evdev vaut pour toutes les copies de la description
    # (dup, fork, SCM_RIGHTS). Restent les hidraw, non révocables : leur
    # détenteur est arrêté, et l'examen recommence jusqu'à ce qu'un tour ne
    # trouve plus rien à faire.
    # Essai du dernier recours seulement (fiche VM) : tours sautés et
    # balayage sans arrêt, pour atteindre le dernier recours.
    exhaust = bool(os.environ.get("WINLUX_SEAT_TEST_EXHAUST"))
    rounds = 0 if exhaust else 32
    for _round in range(rounds):
        acted = False
        for pid, uid, fd, target in holders(paths):
            if not others(uid):
                continue
            name = os.path.basename(target)
            if kept_open(target):
                continue  # manette (le jeu en arrière-plan garde la sienne) ou carte graphique
            line = f"pid={pid} uids={sorted(uid)} appareil={target} siège_à={keep_uid}"
            if name.startswith("event") and not isinstance(fd, tuple):
                try:
                    pidfd = os.pidfd_open(pid)
                except OSError:
                    continue  # disparu
                try:
                    local = libc.syscall(SYS_PIDFD_GETFD, pidfd, fd, 0)
                    if local >= 0:
                        try:
                            # Le pidfd fixe le processus ; on vérifie que c'est
                            # toujours un autre compte et le même appareil
                            # (pid réutilisé, descripteur remplacé).
                            status = Path(f"/proc/{pid}/status").read_text()
                            now = {int(x) for x in next(l for l in status.splitlines() if l.startswith("Uid:")).split()[1:]}
                            if not others(now) or os.fstat(local).st_rdev != os.stat(target).st_rdev:
                                continue
                            fcntl.ioctl(local, EVIOCREVOKE, 0)
                            done.append("révoqué " + line)
                            acted = True
                            continue
                        except (StopIteration, ValueError):
                            continue
                        except OSError as error:
                            if error.errno == 19:  # ENODEV : description déjà révoquée
                                continue
                        finally:
                            os.close(local)
                finally:
                    os.close(pidfd)
            # hidraw (un clavier y envoie ses touches), ou evdev qu'on n'a pu
            # ni récupérer ni révoquer : le processus est arrêté.
            if kill_holder(pid, fd, target, others):
                done.append("arrêté " + line)
                acted = True
        if not acted:
            break
        time.sleep(0.1)
    else:
        # Tours épuisés (par exemple une avalanche de processus pour faire
        # durer le gel) : rien n'est laissé ouvert, chaque processus d'un
        # autre compte qui tient encore un appareil du siège est arrêté.
        left = []
        for _sweep in range(10):
            left = [h for h in holders(paths) if others(h[1]) and not kept_open(h[3])]
            left = [h for h in left if not (os.path.basename(h[3]).startswith("event") and revoked(h[0], h[2]))]
            done.append(f"balayage {_sweep + 1}/10 : {len(left)} détenteur(s)")
            if not left:
                break
            for pid, uid, fd, target in left:
                if not exhaust and kill_holder(pid, fd, target, others):
                    done.append(f"arrêté (tours épuisés) pid={pid} uids={sorted(uid)} appareil={target} siège_à={keep_uid}")
            time.sleep(0.1)
        else:
            # Dernier recours, après le balayage complet seulement : pour chaque
            # compte qui tient encore un appareil, tous ses processus sont
            # suspendus jusqu'à ce qu'un examen n'en trouve plus un seul en
            # marche (un processus suspendu ne crée plus de fork), puis
            # arrêtés. Seuls sont visés les processus dont TOUS les uid sont
            # ce compte : jamais root (ni un sudo lancé par lui, d'uid
            # effectif 0), jamais le compte qui tient le siège, jamais un
            # démon. Sa session en arrière-plan est perdue ; c'est le prix
            # d'une avalanche de processus.
            for u in sorted({u for h in left for u in others(h[1])}):
                if u == keep_uid or u < 1000 or u == 65534:
                    continue

                def own(proc):
                    try:
                        status = (proc / "status").read_text()
                        uids = {int(x) for x in next(l for l in status.splitlines() if l.startswith("Uid:")).split()[1:]}
                    except (OSError, StopIteration, ValueError):
                        return None
                    return status if uids == {u} else None

                pidfds = {}
                # Garde-fou : si winlux-seat meurt entre le gel et l'arrêt, les
                # processus notés repartent au bout de WATCHDOG_DELAY.
                guard = watchdog()
                for _scan in range(1000):
                    running = 0
                    for proc in Path("/proc").glob("[0-9]*"):
                        pid = int(proc.name)
                        status = own(proc)
                        if status is None or pid in pidfds:
                            continue
                        try:
                            pidfds[pid] = os.pidfd_open(pid)
                            if own(proc) is not None:
                                note_frozen(pid)
                                signal.pidfd_send_signal(pidfds[pid], signal.SIGSTOP)
                                running += 1
                        except OSError:
                            pass
                    if not running:
                        break
                # Essai du garde-fou seulement (fiche VM) : gel tenu plus longtemps.
                time.sleep(float(os.environ.get("WINLUX_SEAT_TEST_HOLD", "0")))
                for pid, pidfd in pidfds.items():
                    try:
                        if own(Path(f"/proc/{pid}")) is not None:
                            signal.pidfd_send_signal(pidfd, signal.SIGKILL)
                    except OSError:
                        pass
                    os.close(pidfd)
                end_watchdog(guard)
                done.append(f"arrêté (dernier recours) {len(pidfds)} processus de uid={u}, siège_à={keep_uid}")
        if left:
            done.append("erreur : tours épuisés, processus restants arrêtés")
    return done


def kill_holder(pid, fd, target, others):
    """Arrête le processus par un pidfd neuf, seulement s'il est encore, une
    fois le pidfd ouvert, un processus d'un autre compte qui tient cet
    appareil sous ce descripteur : un pid réutilisé n'est jamais visé."""
    try:
        pidfd = os.pidfd_open(pid)
    except OSError:
        return False
    try:
        uids = proc_uids(Path(f"/proc/{pid}"))
        if isinstance(fd, tuple):
            uids |= proc_uids(Path(f"/proc/{pid}/task/{fd[0]}"))
        if not others(uids) or os.readlink(fd_link(pid, fd)) != target:
            return False
        signal.pidfd_send_signal(pidfd, signal.SIGKILL)
        return True
    except (OSError, StopIteration, ValueError):
        return False
    finally:
        os.close(pidfd)


def still_held(keep_uid):
    """Détenteurs restants d'un autre compte (evdev non révoqué, hidraw)."""
    if ROOT:
        return []
    left = []
    for pid, uid, fd, target in holders(devices()):
        name = os.path.basename(target)
        if kept_open(target) or not {u for u in uid if u >= 1000 and u != 65534 and u != keep_uid}:
            continue
        if name.startswith("event") and revoked(pid, fd):
            continue
        left.append(f"{pid}:{target}")
    return left


def revoked(pid, fd):
    """La description evdev de ce descripteur est-elle déjà révoquée ?"""
    if isinstance(fd, tuple):
        return False  # table d'un fil : hors de portée de pidfd_getfd (#1453)
    import ctypes
    libc = ctypes.CDLL(None, use_errno=True)
    try:
        pidfd = os.pidfd_open(pid)
    except OSError:
        return True  # processus disparu
    try:
        local = libc.syscall(SYS_PIDFD_GETFD, pidfd, fd, 0)
        if local < 0:
            return False
        try:
            fcntl.ioctl(local, EVIOCREVOKE, 0)
            return True  # révoquée à l'instant
        except OSError as error:
            return error.errno == 19
        finally:
            os.close(local)
    finally:
        os.close(pidfd)


def seat_lock(wait):
    """Verrou exclusif du siège, pris par apply() et watch() : apply()
    commence par save(None), même pour un sync qui garde le même compte, et
    un watch() tombé dans cette fenêtre aurait cru le siège à personne et
    arrêté le PipeWire ou le jeu du compte à l'écran. None : verrou tenu
    ailleurs (sans attente) ou dossier d'état pas sûr."""
    if STATE_DIR.is_symlink() or (STATE_DIR.exists() and not trusted_dir(STATE_DIR)):
        return None
    STATE_DIR.mkdir(mode=0o700, parents=True, exist_ok=True)
    try:
        descriptor = os.open(STATE_DIR / "lock", os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW | os.O_CLOEXEC, 0o600)
    except OSError:
        return None
    try:
        fcntl.flock(descriptor, fcntl.LOCK_EX | (0 if wait else fcntl.LOCK_NB))
    except OSError:
        os.close(descriptor)
        return None
    return descriptor


def apply(uid):
    """Le siège à ce compte (None : à personne) sur tous les appareils."""
    lock = seat_lock(True)
    if lock is None:
        raise SystemExit(f"winlux-seat : {STATE_DIR} n'est pas sûr")
    try:
        apply_locked(uid)
    finally:
        os.close(lock)


def apply_locked(uid):
    save(None)
    # D'abord plus personne, puis la révocation de ce qui est ouvert, et
    # seulement ensuite le nouveau compte.
    for path in devices():
        clear(path)
    lines = revoke_open(uid)
    stopped, left = stop_mappers(uid)
    lines += stopped
    held = still_held(uid) + [f"{pid}:{target} (projection)" for pid, _u, target in left]
    if held:
        # Fermé par défaut : tant qu'un autre compte tient un appareil, le
        # siège n'est donné à personne.
        lines.append(f"erreur : siège non attribué, appareils encore tenus : {held}")
        uid = None
    if uid is not None:
        for path in devices():
            give(path, uid)
    for line in lines:
        print(f"winlux-seat : {line}", file=sys.stderr)
        try:
            with open(STATE_DIR / "seat.log", "a") as log:
                log.write(f"{time.strftime('%H:%M:%S')} {line}\n")
        except OSError:
            pass
    save(uid)


def other_uids(uids, keep_uid):
    return {u for u in uids if u >= 1000 and u != 65534 and u != keep_uid}


def node_ids(paths):
    """(st_dev, st_ino) -> chemin des appareils non révocables du siège :
    une projection se reconnaît à l'identité du nœud (champs dev et inode
    de /proc/<pid>/maps), pas à son nom, qu'un lien ou un espace de noms
    pourrait changer."""
    ids = {}
    for path in paths:
        if kept_open(str(path)):
            continue
        try:
            info = os.stat(path)
        except OSError:
            continue
        ids[(info.st_dev, info.st_ino)] = os.path.realpath(path)
    return ids


def process_maps(pid):
    """Projections du processus. Fil principal sorti (zombie), sa table
    est vide : celle d'un fil encore vivant, qui partage la mémoire (#1453)."""
    try:
        maps = Path(ROOT + f"/proc/{pid}/maps").read_text()
    except OSError:
        maps = ""
    if maps:
        return maps
    try:
        tasks = sorted(t for t in Path(ROOT + f"/proc/{pid}/task").iterdir() if t.name.isdigit())
    except OSError:
        return ""
    for task in tasks:
        try:
            maps = (task / "maps").read_text()
        except OSError:
            continue
        if maps:
            return maps
    return ""


def mapped_node(pid, ids):
    """Premier appareil du siège projeté par ce processus, ou None."""
    maps = process_maps(pid)
    for line in maps.splitlines():
        parts = line.split(None, 5)
        if len(parts) < 5:
            continue
        try:
            major, minor = (int(x, 16) for x in parts[3].split(":"))
            inode = int(parts[4])
        except ValueError:
            continue
        target = ids.get((os.makedev(major, minor), inode))
        if target and inode:
            return target
    return None


def uids_of(pid):
    """uid du processus et de chacun de ses fils (un fil peut changer ses
    propres uid, #1453)."""
    try:
        uids = proc_uids(Path(ROOT + f"/proc/{pid}"))
    except (OSError, StopIteration, ValueError):
        return None
    try:
        tasks = list(Path(ROOT + f"/proc/{pid}/task").iterdir())
    except OSError:
        tasks = []
    for task in tasks:
        try:
            uids |= proc_uids(task)
        except (OSError, StopIteration, ValueError):
            continue
    return uids


def mappers(paths, keep_uid):
    """(pid, uids, chemin) des processus d'un autre compte qui gardent un
    appareil non révocable projeté en mémoire : un tampon de capture ALSA
    projeté puis le descripteur fermé continue de recevoir le micro sans
    apparaître dans /proc/<pid>/fd (#336)."""
    return mappers_of(node_ids(paths), keep_uid)


def mappers_of(ids, keep_uid):
    found = []
    if not ids:
        return found
    for proc in Path(ROOT + "/proc").glob("[0-9]*"):
        uids = uids_of(proc.name)
        if not uids or not other_uids(uids, keep_uid):
            continue
        target = mapped_node(proc.name, ids)
        if target:
            found.append((int(proc.name), uids, target))
    return found


def stop_mappers(keep_uid):
    """Arrête les processus de mappers(), sans gel au changement de compte
    (#379) : chaque processus est arrêté directement, par un pidfd ouvert
    avant de revérifier compte et projection (un pid réutilisé n'est jamais
    visé). Un fork hérite de la projection : on recommence tant qu'un tour
    en arrête ; si les tours s'épuisent, le dernier recours ci-dessous.
    Rend (lignes, reste) ; un reste non vide fait refuser le siège à tout
    le monde (fermé par défaut)."""
    if ROOT:
        return [], []
    lines = []
    for _round in range(32):
        # Mêmes identités pour l'examen et la revérification, relues à
        # chaque tour (appareil branché entre-temps).
        ids = node_ids(devices())
        acted = False
        for pid, _uids, _target in mappers_of(ids, keep_uid):
            try:
                pidfd = os.pidfd_open(pid)
            except OSError:
                continue
            try:
                uids = uids_of(pid)
                target = mapped_node(pid, ids)
                if uids and other_uids(uids, keep_uid) and target:
                    signal.pidfd_send_signal(pidfd, signal.SIGKILL)
                    lines.append(f"arrêté (projection) pid={pid} uids={sorted(uids)} appareil={target} siège_à={keep_uid}")
                    acted = True
            except OSError:
                pass
            finally:
                os.close(pidfd)
        if not acted:
            # Rien d'arrêté : vrai seulement si deux nouveaux examens de
            # suite ne trouvent plus rien (un fork né pendant l'examen) ;
            # sinon, le dernier recours. Sans gel (#379), un fork qui
            # échapperait encore est rattrapé par watch() 3 s plus tard.
            if not mappers(devices(), keep_uid):
                time.sleep(0.05)
                if not mappers(devices(), keep_uid):
                    return lines, []
            break
        time.sleep(0.05)
    left = mappers(devices(), keep_uid)
    if left:
        # Dernier recours, comme pour revoke_open() : tous les processus du
        # compte (uid réel, effectif, sauvé et de fichiers tous égaux à lui,
        # jamais root ni le compte du siège) sont suspendus jusqu'à ce qu'un
        # examen n'en trouve plus un seul en marche, puis arrêtés.
        for u in sorted({u for _p, uids, _t in left for u in other_uids(uids, keep_uid)}):
            lines.append(stop_account(u, keep_uid))
        left = mappers(devices(), keep_uid)
        if left:
            lines.append(f"erreur : projections restantes {[f'{pid}:{t}' for pid, _u, t in left]}")
    return lines, left


def stop_account(u, keep_uid):
    pidfds = {}
    for _scan in range(1000):
        running = 0
        for proc in Path("/proc").glob("[0-9]*"):
            pid = int(proc.name)
            if pid in pidfds or uids_of(pid) != {u}:
                continue
            try:
                pidfds[pid] = os.pidfd_open(pid)
                if uids_of(pid) == {u}:
                    signal.pidfd_send_signal(pidfds[pid], signal.SIGSTOP)
                    running += 1
            except OSError:
                pass
        if not running:
            break
    for pid, pidfd in pidfds.items():
        try:
            if uids_of(pid) == {u}:
                signal.pidfd_send_signal(pidfd, signal.SIGKILL)
        except OSError:
            pass
        os.close(pidfd)
    return f"arrêté (dernier recours, projection) {len(pidfds)} processus de uid={u}, siège_à={keep_uid}"


def watch():
    """Contrôle périodique (init, toutes les quelques secondes) : un appareil
    non révocable (son, webcam, hidraw) tenu par un compte autre que celui
    qui a le siège est fermé en arrêtant son détenteur. Un descripteur en
    transit dans une socket (SCM_RIGHTS) pendant le changement de compte
    n'apparaît dans aucun /proc/<pid>/fd et échappe au retrait ; il est
    attrapé ici dès qu'un processus le reçoit (#336)."""
    if ROOT:
        return []
    lock = seat_lock(False)
    if lock is None:
        return []  # un apply() est en cours : l'état est momentanément vide
    try:
        return watch_locked()
    finally:
        os.close(lock)


def watch_locked():
    keep = current()
    lines = []

    def others(uids):
        return {u for u in uids if u >= 1000 and u != 65534 and u != keep}

    for pid, uid, fd, target in holders(devices()):
        if kept_open(target) or not others(uid):
            continue
        if os.path.basename(target).startswith("event") and revoked(pid, fd):
            lines.append(f"révoqué (contrôle) pid={pid} uids={sorted(uid)} appareil={target} siège_à={keep}")
            continue
        if kill_holder(pid, fd, target, others):
            lines.append(f"arrêté (contrôle) pid={pid} uids={sorted(uid)} appareil={target} siège_à={keep}")
    stopped, _left = stop_mappers(keep)
    lines += stopped
    for line in lines:
        print(f"winlux-seat : {line}", file=sys.stderr)
        try:
            with open(STATE_DIR / "seat.log", "a") as log:
                log.write(f"{time.strftime('%H:%M:%S')} {line}\n")
        except OSError:
            pass
    return lines


def active_account():
    """Compte de la session au premier plan, d'après winlux-sessions."""
    listing = RUN / "sessions.txt"
    if not trusted(listing):
        return None
    try:
        text = listing.read_text()
    except OSError:
        return None
    for line in text.splitlines():
        if line.startswith("session=") and line.rstrip().endswith("|active"):
            return line[len("session="):].split("|", 1)[0]
    return None


def uid_of(name):
    if not name or name == "root":
        return None
    try:
        uid = pwd.getpwnam(name).pw_uid
    except KeyError:
        return None
    return uid if uid >= 1000 else None


def main(argv):
    if os.geteuid() != 0 and not ROOT:
        print("winlux-seat : réservé à root", file=sys.stderr)
        return 1
    # Un arrêt demandé passe par les « finally » : le gel est toujours levé.
    for sig in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
        signal.signal(sig, lambda number, frame: sys.exit(128 + number))
    command = argv[1] if len(argv) > 1 else "status"
    if command == "sync":
        apply(uid_of(active_account()))
    elif command == "grant" and len(argv) == 3:
        uid = uid_of(argv[2])
        if uid is None:
            print(f"winlux-seat : compte refusé : {argv[2]}", file=sys.stderr)
            return 2
        apply(uid)
    elif command == "revoke":
        apply(None)
    elif command == "watch":
        watch()
    elif command == "device" and len(argv) == 3:
        path = Path(argv[2])
        if not covered(path) or not path.is_char_device():
            return 0
        clear(path)
        uid = current()
        if uid is not None:
            give(path, uid)
    elif command == "status":
        uid = current()
        print(f"seat_uid={'' if uid is None else uid}")
        for path in devices():
            print(f"device={path}|{','.join(map(str, acl_users(path)))}")
    else:
        print("usage : winlux-seat sync|grant COMPTE|revoke|device CHEMIN|watch|status", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
