#!/usr/bin/python3
"""Plantage d'une application Linux du bureau (#57).

Le noyau lance ce programme à chaque vidage mémoire (core_pattern, posé par
l'init de Winlux) :

    |/usr/lib/winlux/winlux-core %P %u %s %t %E

Il tourne en root, hors de toute session. Il ne garde pas le vidage
lui-même (rien n'est lu sur l'entrée standard) : il note le plantage dans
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


def as_account(uid, directory, crash, env, since):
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
        record(directory, entry)
        if repeated(directory, key, since):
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
    path_arg = argv[5] if len(argv) > 5 else ""
    env = environ(pid)
    if not env.get("DISPLAY"):
        return 0
    exe, candidate = program(pid, path_arg)
    if exe in RUNTIME:
        return 0
    directory = journal_dir(uid)
    if directory is None:
        return 0
    as_account(uid, directory, (exe, candidate, pid, sig, ts), env, ts)
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv))
    except Exception:
        sys.exit(0)
