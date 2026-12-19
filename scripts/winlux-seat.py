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
    71-winlux-eclairage.rules (hid.dll).

Rien d'autre n'est touché. L'ACL est retirée dès que la session n'est plus
active (changement de compte, fermeture, écran de connexion) : aucune ne
survit à une fermeture de session, et /dev est neuf à chaque démarrage.

    winlux-seat sync            compte actif d'après /run/winlux/sessions.txt
    winlux-seat grant COMPTE    donne le siège à ce compte
    winlux-seat revoke          retire le siège (écran de connexion)
    winlux-seat device CHEMIN   appareil branché : ACL du compte actif (udev)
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
RULES = [Path(ROOT + d) / name for d in ("/etc/udev/rules.d", "/lib/udev/rules.d")
         for name in ("70-winlux-manettes.rules", "71-winlux-eclairage.rules")]
# État du siège dans un dossier à root seul : /run/winlux est collant et
# ouvert à tous, un compte aurait pu y poser l'état à l'avance.
STATE_DIR = Path(ROOT + "/run/winlux-seat")
STATE = STATE_DIR / "seat-uid"
EVIOCREVOKE = 0x40044591  # _IOW('E', 0x91, int)
SYS_PIDFD_GETFD = 438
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


def devices():
    found = [Path(p) for p in sorted(glob.glob(str(DEV / "input/event*")) + glob.glob(str(DEV / "input/js*")))]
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
    return False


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


def holders(paths, only=None):
    """(pid, uids, fd, chemin) des descripteurs ouverts sur ces appareils."""
    wanted = {os.path.realpath(p) for p in paths}
    found = []
    procs = [Path(ROOT + f"/proc/{only}")] if only else Path(ROOT + "/proc").glob("[0-9]*")
    for proc in procs:
        try:
            # Pas le propriétaire de /proc/<pid> : un processus rendu non
            # « dumpable » y apparaît comme root. Les uid réel, effectif,
            # sauvé et de système de fichiers viennent de status.
            status = (proc / "status").read_text()
            uid = {int(x) for x in next(l for l in status.splitlines() if l.startswith("Uid:")).split()[1:]}
            fds = list((proc / "fd").iterdir())
        except (OSError, StopIteration, ValueError):
            continue
        for fd in fds:
            try:
                target = os.readlink(fd)
            except OSError:
                continue
            if target in wanted:
                found.append((int(proc.name), uid, int(fd.name), target))
    return found


FREEZE_LIMIT = 1.0     # secondes de gel au plus par tour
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
    child = os.fork()
    if child == 0:
        try:
            os.setsid()
            signal.signal(signal.SIGTERM, signal.SIG_DFL)
            time.sleep(WATCHDOG_DELAY)
            if FROZEN.exists():
                with open(STATE_DIR / "seat.log", "a") as log:
                    log.write(f"{time.strftime('%H:%M:%S')} garde-fou : dégel après {WATCHDOG_DELAY:.0f} s\n")
                thaw_listed()
        finally:
            os._exit(0)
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

    # 1. Gel : tous les processus de ces comptes sont suspendus, pour que rien
    #    ne s'ouvre, ne se duplique ni ne se transmette pendant le retrait
    #    (l'ACL est déjà retirée : aucune nouvelle ouverture n'est possible).
    # 2. Chaque description evdev atteinte est révoquée, sans test préalable ;
    #    la révocation vaut pour toutes ses copies (dup, fork, SCM_RIGHTS).
    # 3. Un processus qui tient un hidraw (non révocable ; un clavier y envoie
    #    ses touches) ou un evdev qu'on n'a pas pu révoquer est arrêté.
    # 4. Dégel, puis nouvel examen : un hidraw transmis entre-temps fait
    #    recommencer, jusqu'à ce qu'aucun ne reste.
    # Essai du dernier recours seulement (fiche VM) : tours sautés et
    # balayage sans arrêt, pour atteindre le dernier recours.
    exhaust = bool(os.environ.get("WINLUX_SEAT_TEST_EXHAUST"))
    rounds = 0 if exhaust else 32
    for _round in range(rounds):
        last = _round == rounds - 1
        frozen, stopped_before = {}, set()
        started = time.monotonic()
        guard = watchdog()
        unresolved = False
        try:
            for proc in Path("/proc").glob("[0-9]*"):
                if time.monotonic() - started > FREEZE_LIMIT:
                    break
                try:
                    status = (proc / "status").read_text()
                    uids = {int(x) for x in next(l for l in status.splitlines() if l.startswith("Uid:")).split()[1:]}
                except (OSError, StopIteration, ValueError):
                    continue
                if not others(uids):
                    continue
                pid = int(proc.name)
                if "\nState:\tT" in status:
                    stopped_before.add(pid)  # déjà suspendu (Ctrl+Z) : le reste
                try:
                    pidfd = os.pidfd_open(pid)
                except OSError:
                    continue
                if pid not in stopped_before:
                    # Noté pour le garde-fou avant d'être gelé.
                    note_frozen(pid)
                try:
                    signal.pidfd_send_signal(pidfd, signal.SIGSTOP)
                    frozen[pid] = pidfd
                except OSError:
                    os.close(pidfd)
            # Essai du garde-fou seulement (fiche VM) : gel tenu plus longtemps.
            time.sleep(float(os.environ.get("WINLUX_SEAT_TEST_HOLD", "0")))
            for pid, uid, fd, target in holders(paths):
                if time.monotonic() - started > FREEZE_LIMIT and not os.environ.get("WINLUX_SEAT_TEST_HOLD"):
                    unresolved = True  # gel trop long : dégel, puis un nouveau tour
                    break
                if not others(uid):
                    continue
                name = os.path.basename(target)
                if name.startswith("js"):
                    continue  # axes et boutons de manette, sans frappe : le jeu en arrière-plan garde la sienne
                if pid not in frozen:
                    # Né après le gel (fork) ou non gelé : pas réglé, un autre
                    # tour ; au dernier, arrêté par un pidfd neuf.
                    unresolved = True
                    if last and kill_holder(pid, fd, target, others):
                        done.append(f"arrêté (non gelé) pid={pid} uids={sorted(uid)} appareil={target} siège_à={keep_uid}")
                    continue
                pidfd = frozen[pid]
                line = f"pid={pid} uids={sorted(uid)} appareil={target} siège_à={keep_uid}"
                if name.startswith("event"):
                    local = libc.syscall(SYS_PIDFD_GETFD, pidfd, fd, 0)
                    if local >= 0:
                        try:
                            fcntl.ioctl(local, EVIOCREVOKE, 0)
                            done.append("révoqué " + line)
                            unresolved = True  # un tour de plus doit le confirmer
                            continue
                        except OSError as error:
                            if error.errno == 19:  # ENODEV : description déjà révoquée
                                continue
                        finally:
                            os.close(local)
                else:
                    unresolved = True
                try:
                    signal.pidfd_send_signal(pidfd, signal.SIGKILL)
                    done.append("arrêté " + line)
                except OSError:
                    pass
        finally:
            for pid, pidfd in frozen.items():
                try:
                    if pid not in stopped_before:
                        signal.pidfd_send_signal(pidfd, signal.SIGCONT)
                except OSError:
                    pass
                os.close(pidfd)
            end_watchdog(guard)
            if frozen:
                done.append(f"gel pids={len(frozen)} ms={int((time.monotonic() - started) * 1000)}")
        if not unresolved:
            break
        time.sleep(0.2)
    else:
        # Tours épuisés (par exemple une avalanche de processus pour faire
        # durer le gel) : rien n'est laissé ouvert, chaque processus d'un
        # autre compte qui tient encore un appareil du siège est arrêté.
        for _sweep in range(10):
            left = [h for h in holders(paths) if others(h[1]) and not os.path.basename(h[3]).startswith("js")]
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
                                signal.pidfd_send_signal(pidfds[pid], signal.SIGSTOP)
                                running += 1
                        except OSError:
                            pass
                    if not running:
                        break
                for pid, pidfd in pidfds.items():
                    try:
                        if own(Path(f"/proc/{pid}")) is not None:
                            signal.pidfd_send_signal(pidfd, signal.SIGKILL)
                    except OSError:
                        pass
                    os.close(pidfd)
                done.append(f"arrêté (dernier recours) {len(pidfds)} processus de uid={u}, siège_à={keep_uid}")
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
        status = Path(f"/proc/{pid}/status").read_text()
        uids = {int(x) for x in next(l for l in status.splitlines() if l.startswith("Uid:")).split()[1:]}
        if not others(uids) or os.readlink(f"/proc/{pid}/fd/{fd}") != target:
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
        if name.startswith("js") or not {u for u in uid if u >= 1000 and u != 65534 and u != keep_uid}:
            continue
        if name.startswith("event") and revoked(pid, fd):
            continue
        left.append(f"{pid}:{target}")
    return left


def revoked(pid, fd):
    """La description evdev de ce descripteur est-elle déjà révoquée ?"""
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


def apply(uid):
    """Le siège à ce compte (None : à personne) sur tous les appareils."""
    save(None)
    # D'abord plus personne, puis la révocation de ce qui est ouvert, et
    # seulement ensuite le nouveau compte.
    for path in devices():
        clear(path)
    lines = revoke_open(uid)
    held = still_held(uid)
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
        print("usage : winlux-seat sync|grant COMPTE|revoke|device CHEMIN|status", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
