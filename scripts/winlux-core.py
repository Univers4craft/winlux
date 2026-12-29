#!/usr/bin/python3
"""Plantage d'une application Linux du bureau (#57).

Le noyau lance ce programme à chaque vidage mémoire (core_pattern, posé par
l'init de Winlux) :

    |/usr/lib/winlux/winlux-core %P %u %s %t %d %E

Il tourne en root, hors de toute session. Il ne garde pas le vidage
lui-même : il en lit seulement la pile du fil fautif, sous le compte et
jamais en root (#363), puis note le plantage dans
le journal du compte, au même format que les .exe (`crash.log`, lu par
winlux-report, l'Observateur d'événements et l'envoi automatique), puis
ouvre la boîte « … s'est fermé de façon inattendue » dans la session du
compte, sous son identité.

Ne sont retenus que les programmes d'une session graphique (DISPLAY dans
leur environnement) : un démon qui plante n'ouvre pas de fenêtre ici. Les
.exe ont déjà leur propre gestion dans le runtime : /usr/bin/winlux est
ignoré.

Rien de ce que le programme planté a laissé (nom, ligne de commande,
environnement) n'est exécuté en root : ces valeurs ne servent qu'au texte
du journal, toujours nettoyé, et à l'environnement d'un processus qui a
déjà quitté les droits root.
"""
import os
import pwd
import re
import signal
import sys
import time
from pathlib import Path

RUN = Path(os.environ.get("WINLUX_CORE_RUN", "/run/winlux"))
PROC = Path(os.environ.get("WINLUX_CORE_PROC", "/proc"))
APPS = [Path(p) for p in os.environ.get(
    "WINLUX_CORE_APPS",
    "/usr/share/applications:/usr/local/share/applications:/var/lib/flatpak/exports/share/applications").split(":")]
REPORT = os.environ.get("WINLUX_CORE_REPORT", "/usr/bin/winlux-report")
RUNTIME = ("/usr/bin/winlux",)
# Composants que la session relance d'elle-même (#1520) : leur plantage est
# noté au journal (Observateur d'événements, rapport manuel) mais n'ouvre pas
# la boîte « Signaler un problème » ; l'écran revient tout seul, comme le
# compositeur d'un autre système de bureau.
RESTARTED = ("/usr/bin/picom",)
INTERPRETERS = re.compile(r"^(python[0-9.]*|perl|ruby|sh|bash|dash|node|gjs|java)$")
# Variables reprises de l'environnement du programme planté pour ouvrir la
# boîte dans sa session ; rien d'autre (pas de LD_*, PATH, PYTHON*…).
SESSION_VARS = ("DISPLAY", "XAUTHORITY", "DBUS_SESSION_BUS_ADDRESS", "XDG_RUNTIME_DIR",
                "LANG", "LANGUAGE", "LC_ALL", "LC_MESSAGES")
# Un même programme qui replante en boucle n'ouvre qu'une boîte par minute.
REPEAT = 60


def clean(text, limit=120):
    """Texte venu du programme planté : une ligne, sans caractère de contrôle."""
    text = re.sub(r"[\x00-\x1f\x7f]", " ", str(text))
    return text.strip()[:limit] or "?"


def environ(pid):
    try:
        raw = (PROC / str(pid) / "environ").read_bytes()
    except OSError:
        return {}
    env = {}
    for item in raw.split(b"\0"):
        key, sep, value = item.partition(b"=")
        if sep and key.decode("ascii", "replace") in SESSION_VARS:
            env[key.decode()] = value.decode("utf-8", "replace")
    return env


def program(pid, path_arg):
    """Chemin du programme et, pour un interpréteur, le script candidat
    (vérifié plus tard, sous l'identité du compte : en root, tester un
    chemin choisi par le programme dirait si un fichier protégé existe)."""
    try:
        exe = os.readlink(PROC / str(pid) / "exe")
    except OSError:
        exe = path_arg.replace("!", "/")
    exe = exe.removesuffix(" (deleted)")
    try:
        argv = (PROC / str(pid) / "cmdline").read_bytes().split(b"\0")
    except OSError:
        argv = []
    if INTERPRETERS.match(os.path.basename(exe)):
        # Le premier argument qui n'est pas une option, s'il désigne un
        # fichier : jamais le code passé par -c, -e ou -m (il peut contenir
        # n'importe quoi), qui ne doit pas finir dans le journal.
        for arg in argv[1:]:
            arg = arg.decode("utf-8", "replace")
            if not arg:
                continue
            if arg.startswith("-"):
                if arg in ("-c", "-e", "-m", "--eval", "--command") or arg.startswith(("-c", "-e")):
                    break
                continue
            if arg.startswith("/"):
                return exe, arg
            break
    return exe, None


def app_name(script, lang):
    """Nom affiché par le menu (.desktop dont la commande lance ce programme)."""
    base = os.path.basename(script)
    keys = []
    if lang:
        code = lang.split(".")[0]
        keys = [f"Name[{code}]", f"Name[{code.split('_')[0]}]"]
    best = None  # (rang, nom) : l'entrée visible qui lance le programme sans option gagne
    for folder in APPS:
        try:
            entries = sorted(folder.glob("*.desktop"))
        except OSError:
            continue
        for entry in entries:
            try:
                text = entry.read_text(encoding="utf-8", errors="replace")
            except OSError:
                continue
            fields = {}
            for line in text.split("\n[", 1)[0].splitlines():
                key, sep, value = line.partition("=")
                if sep and key not in fields:
                    fields[key.strip()] = value.strip()
            words = fields.get("Exec", "").split()
            words = [w for w in words if w != "env" and "=" not in w]
            if not words:
                continue
            command, rest = os.path.basename(words[0]), words[1:]
            if INTERPRETERS.match(command) and rest:
                command, rest = os.path.basename(rest[0]), rest[1:]
            if command != base:
                continue
            name = next((fields[k] for k in keys + ["Name"] if fields.get(k)), "")
            if not name:
                continue
            # « mousepad --preferences » (NoDisplay) ne doit pas nommer Mousepad.
            hidden = fields.get("NoDisplay", "").lower() == "true" or fields.get("Hidden", "").lower() == "true"
            option = any(w.startswith("-") for w in rest)
            rank = 2 * hidden + option
            if best is None or rank < best[0]:
                best = (rank, name)
            if rank == 0:
                return name
    if best:
        return best[1]
    return base


def journal_dir(uid):
    """Dossier du journal du compte (#633), seulement s'il est bien à lui."""
    path = RUN / ("journal" if uid == 0 else f"journal-{uid}")
    try:
        info = os.lstat(path)
    except FileNotFoundError:
        try:
            os.mkdir(path, 0o755 if uid == 0 else 0o700)
            os.chown(path, uid, -1, follow_symlinks=False)
            info = os.lstat(path)
        except OSError:
            return None
    except OSError:
        return None
    if not os.path.isdir(path) or os.path.islink(path) or info.st_uid != uid:
        return None
    return path


def record(directory, entry):
    flags = os.O_WRONLY | os.O_APPEND | os.O_CREAT | os.O_NOFOLLOW | os.O_CLOEXEC
    fd = os.open(directory / "crash.log", flags, 0o600)
    try:
        os.write(fd, entry.encode("utf-8", "replace"))
    finally:
        os.close(fd)


def repeated(directory, key, now):
    marker = directory / "core-last"
    try:
        last_key, last_ts = marker.read_text().split("\n")[:2]
        if last_key == key and now - int(last_ts) < REPEAT:
            return True
    except (OSError, ValueError):
        pass
    try:
        fd = os.open(marker, os.O_WRONLY | os.O_CREAT | os.O_TRUNC | os.O_NOFOLLOW | os.O_CLOEXEC, 0o600)
        os.write(fd, f"{key}\n{now}\n".encode())
        os.close(fd)
    except OSError:
        pass
    return False


def describe(exe, candidate, pid, sig, ts, env):
    """Entrée du journal ; appelé sous l'identité du compte."""
    script = candidate if candidate and os.path.isfile(candidate) else exe
    try:
        name = signal.Signals(sig).name
    except ValueError:
        name = f"SIG{sig}"
    base = clean(os.path.basename(script), 60)
    app = clean(app_name(script, env.get("LC_ALL") or env.get("LC_MESSAGES") or env.get("LANG", "")), 80)
    entry = (f"[CRASH] ts={ts} sig={sig} stop=APPLICATION_FAILURE exception=LINUX_SIGNAL "
             f"code=0x{sig:X} exe={base.replace(' ', '_')} module={base.replace(' ', '_')} pid={pid}\n"
             f"  path={clean(script, 300)}\n"
             f"  detail=signal={name}\n"
             f"  detail=app={app}\n")
    return script, entry


# --- Pile du plantage (#363) -------------------------------------------------
# Le noyau écrit le vidage sur notre entrée standard. Il n'est lu qu'après
# la perte des droits root (sous le compte, dans as_account) : c'est une
# donnée du programme planté, donc non fiable. On n'en lit que le début
# (en-têtes, notes) et la pile du fil fautif, au plus CORE_READ_MAX octets,
# puis on ferme le tube : le noyau arrête alors l'écriture.
CORE_READ_MAX = 1 << 30
STACK_BYTES = 64 * 1024
FRAMES = 32
NT_PRSTATUS, NT_FILE, NT_GNU_BUILD_ID = 1, 0x46494C45, 3
PT_LOAD, PT_NOTE, PF_X = 1, 4, 1
# struct elf_prstatus (x86_64) : pr_reg commence à l'octet 112 ; dans
# user_regs_struct, rbp est le 5e mot, rip le 17e, rsp le 20e.
PR_REG = 112
REG_RBP, REG_RIP, REG_RSP = 4, 16, 19


class CoreReader:
    """Lecture en avant seulement d'un tube, bornée."""

    def __init__(self, stream, limit):
        self.stream, self.pos, self.limit = stream, 0, limit

    def read(self, n):
        if n < 0 or self.pos + n > self.limit:
            raise ValueError("vidage trop grand")
        data = b""
        while len(data) < n:
            chunk = self.stream.read(n - len(data))
            if not chunk:
                raise ValueError("vidage tronqué")
            data += chunk
        self.pos += n
        return data

    def seek(self, offset):
        if offset < self.pos or offset > self.limit:
            raise ValueError("vidage dans le désordre")
        while self.pos < offset:
            self.read(min(1 << 20, offset - self.pos))


def u64(data, at):
    return int.from_bytes(data[at:at + 8], "little")


def notes(data):
    at = 0
    while at + 12 <= len(data):
        namesz, descsz, kind = (int.from_bytes(data[at + i:at + i + 4], "little") for i in (0, 4, 8))
        name_at = at + 12
        desc_at = name_at + ((namesz + 3) & ~3)
        end = desc_at + ((descsz + 3) & ~3)
        if end > len(data):
            return
        yield data[name_at:name_at + namesz].rstrip(b"\0"), kind, data[desc_at:desc_at + descsz]
        at = end


def file_maps(desc):
    """NT_FILE : [(début, fin, décalage en octets, chemin)]."""
    count, page = u64(desc, 0), u64(desc, 8)
    if count > 65536 or 16 + count * 24 > len(desc):
        return []
    names = desc[16 + count * 24:].split(b"\0")
    return [(u64(desc, 16 + i * 24), u64(desc, 24 + i * 24), u64(desc, 32 + i * 24) * page,
             names[i].decode("utf-8", "replace") if i < len(names) else "?")
            for i in range(count)]


def core_stack(stream, limit=CORE_READ_MAX):
    """Pile du fil fautif d'un vidage x86_64 : (cadres, modules).

    Un cadre est « module+0xdécalage » (décalage depuis l'adresse de
    chargement du module, celui qu'attend addr2line -e module). Les cadres
    suivent d'abord la chaîne des pointeurs de cadre (rbp) ; à défaut, les
    adresses de retour plausibles trouvées sur la pile, marquées « ? ».
    """
    core = CoreReader(stream, limit)
    head = core.read(64)
    if head[:4] != b"\x7fELF" or head[4] != 2 or head[5] != 1:
        return [], {}
    if int.from_bytes(head[16:18], "little") != 4 or int.from_bytes(head[18:20], "little") != 62:
        return [], {}
    phoff, phentsize, phnum = u64(head, 32), int.from_bytes(head[54:56], "little"), int.from_bytes(head[56:58], "little")
    if phentsize != 56 or not 0 < phnum < 0xFFFF:
        return [], {}
    core.seek(phoff)
    raw = core.read(56 * phnum)
    segments = []
    for i in range(phnum):
        p = raw[i * 56:(i + 1) * 56]
        segments.append((int.from_bytes(p[0:4], "little"), int.from_bytes(p[4:8], "little"),
                         u64(p, 8), u64(p, 16), u64(p, 32), u64(p, 40)))
    note = next((s for s in segments if s[0] == PT_NOTE), None)
    if note is None or note[4] > 16 << 20:
        return [], {}
    core.seek(note[2])
    regs, maps = None, []
    for name, kind, desc in notes(core.read(note[4])):
        if name != b"CORE":
            continue
        if kind == NT_PRSTATUS and regs is None and len(desc) >= PR_REG + 27 * 8:
            regs = [u64(desc, PR_REG + i * 8) for i in range(27)]
        elif kind == NT_FILE and not maps:
            maps = file_maps(desc)
    if regs is None:
        return [], {}
    rip, rsp, rbp = regs[REG_RIP], regs[REG_RSP], regs[REG_RBP]

    # Modules : segments exécutables d'un fichier projeté ; base = début de
    # sa projection au décalage 0.
    bases = {}
    for start, end, offset, path in maps:
        if offset == 0 and (path not in bases or start < bases[path]):
            bases[path] = start
    code = []
    for kind, flags, _, vaddr, _, memsz in segments:
        if kind != PT_LOAD or not flags & PF_X:
            continue
        for start, end, _, path in maps:
            if start <= vaddr < end and path in bases:
                code.append((vaddr, vaddr + memsz, path, bases[path]))
                break

    def where(addr):
        for start, end, path, base in code:
            if start <= addr < end:
                return path, addr - base
        return None

    used = {}

    def frame(addr, guess=False):
        hit = where(addr)
        if hit is None:
            # Jamais d'adresse brute : elle dirait où sont chargées les pages.
            return "<hors module>"
        path, off = hit
        used.setdefault(path, None)
        return f"{clean(os.path.basename(path), 60)}+0x{off:x}" + (" ?" if guess else "")

    frames = [frame(rip)]
    stack = next((s for s in segments if s[0] == PT_LOAD and s[3] <= rsp < s[3] + s[4]), None)
    if stack is not None:
        size = min(STACK_BYTES, stack[3] + stack[4] - rsp)
        try:
            core.seek(stack[2] + rsp - stack[3])
            data = core.read(size)
        except ValueError:
            data = b""

        def word(addr):
            at = addr - rsp
            return u64(data, at) if 0 <= at <= len(data) - 8 else None

        bp, chain = rbp, []
        while len(chain) < FRAMES and bp % 8 == 0 and word(bp + 8) is not None:
            ret, nxt = word(bp + 8), word(bp)
            if where(ret) is None:
                break
            chain.append(frame(ret))
            if nxt is None or nxt <= bp:
                break
            bp = nxt
        if len(chain) >= 2:
            frames += chain
        else:
            for at in range(0, len(data) - 7, 8):
                value = u64(data, at)
                if where(value) is not None:
                    frames.append(frame(value, guess=True))
                    if len(frames) > FRAMES:
                        break
    return frames[:FRAMES + 1], used


def build_id(path):
    """Identifiant de construction (note GNU) du module sur le disque, lu
    sous le compte ; None s'il manque ou si le fichier n'est pas un ELF."""
    try:
        fd = os.open(path, os.O_RDONLY | os.O_NONBLOCK | os.O_NOFOLLOW | os.O_CLOEXEC)
    except OSError:
        return None
    try:
        import stat
        if not stat.S_ISREG(os.fstat(fd).st_mode):
            return None
        head = os.pread(fd, 64, 0)
        if head[:4] != b"\x7fELF" or head[4] != 2 or head[5] != 1:
            return None
        phoff, phnum = u64(head, 32), int.from_bytes(head[56:58], "little")
        raw = os.pread(fd, 56 * min(phnum, 64), phoff)
        for i in range(len(raw) // 56):
            p = raw[i * 56:(i + 1) * 56]
            if int.from_bytes(p[0:4], "little") != PT_NOTE or u64(p, 32) > 1 << 16:
                continue
            for name, kind, desc in notes(os.pread(fd, u64(p, 32), u64(p, 8))):
                if name == b"GNU" and kind == NT_GNU_BUILD_ID:
                    return desc.hex()[:80]
    except OSError:
        return None
    finally:
        os.close(fd)
    return None


def stack_allowed(pid, uid, dump_mode):
    """La pile n'est lue que si le vidage ne contient que ce qui appartient
    au compte : mode de vidage 1 (%d, jamais un programme qui a changé
    d'identité, setuid ou non), pas root, et tous les uid et gid du
    processus (réel, effectif, sauvegardé, fichiers) identiques à ceux du
    compte. Lu en root, avant de quitter les droits."""
    if dump_mode != "1" or uid == 0:
        return False
    try:
        status = (PROC / str(pid) / "status").read_text()
        account = pwd.getpwuid(uid)
    except (OSError, KeyError):
        return False
    ids = {}
    for line in status.splitlines():
        key, _, value = line.partition(":")
        if key in ("Uid", "Gid"):
            ids[key] = value.split()
    return (ids.get("Uid") == [str(uid)] * 4 and ids.get("Gid") == [str(account.pw_gid)] * 4)


def stack_lines(stream):
    """Lignes « frame# » et « detail=build-id= » ajoutées à l'entrée."""
    import stat
    try:
        # Seul le tube du noyau est lu : jamais un terminal ou un fichier.
        if not stat.S_ISFIFO(os.fstat(stream.fileno()).st_mode):
            return ""
        frames, used = core_stack(stream)
    except (ValueError, OSError, MemoryError):
        return ""
    lines = [f"  frame#{i} {f}\n" for i, f in enumerate(frames)]
    for path in list(used)[:8]:
        bid = build_id(path)
        if bid:
            lines.append(f"  detail=build-id={clean(os.path.basename(path), 60)}:{bid}\n")
    return "".join(lines)


def as_account(uid, directory, crash, env, since, read_stack=False):
    """Tout ce qui suit se fait sous l'identité du compte, jamais en root :
    le dossier du journal est à lui, il peut le remplacer à tout moment
    (par un lien vers un dossier système, par exemple) ; écrire dedans en
    root ouvrirait une course. Le processus est détaché : le noyau
    n'attend pas la boîte."""
    if os.fork():
        return
    try:
        os.setsid()
        if os.fork():
            os._exit(0)
        account = pwd.getpwuid(uid)
        if os.geteuid() != uid:
            os.initgroups(account.pw_name, account.pw_gid)
            os.setgid(account.pw_gid)
            os.setuid(uid)
        key, entry = describe(*crash, env)
        # Le vidage n'est lu qu'ici, sans les droits root (#363).
        if read_stack:
            entry += stack_lines(sys.stdin.buffer)
        record(directory, entry)
        if crash[0] in RESTARTED or repeated(directory, key, since):
            os._exit(0)
        session = {"PATH": "/usr/local/bin:/usr/bin:/bin", "HOME": account.pw_dir,
                   "USER": account.pw_name, "LOGNAME": account.pw_name}
        session.update(env)
        os.chdir(account.pw_dir if os.path.isdir(account.pw_dir) else "/")
        null = os.open(os.devnull, os.O_RDWR)
        for fd in (0, 1, 2):
            os.dup2(null, fd)
        os.execve(REPORT, [REPORT, "--crash", "--since", str(since)], session)
    except Exception:
        pass
    os._exit(0)


def main(argv):
    if len(argv) < 5:
        return 0
    try:
        pid, uid, sig, ts = (int(x) for x in argv[1:5])
    except ValueError:
        return 0
    # « %P %u %s %t %d %E » ; l'ancienne forme sans %d ne lit jamais la pile.
    dump_mode, path_arg = (argv[5], argv[6]) if len(argv) > 6 else ("", argv[5] if len(argv) > 5 else "")
    env = environ(pid)
    if not env.get("DISPLAY"):
        return 0
    exe, candidate = program(pid, path_arg)
    if exe in RUNTIME:
        return 0
    directory = journal_dir(uid)
    if directory is None:
        return 0
    as_account(uid, directory, (exe, candidate, pid, sig, ts), env, ts,
               read_stack=stack_allowed(pid, uid, dump_mode))
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv))
    except Exception:
        sys.exit(0)
