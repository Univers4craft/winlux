"""Plantage d'un outil Winlux écrit en Python : pile au journal, d'elle-même.

Chargé au démarrage de chaque Python par winlux-crashhook.pth, ce module ne
fait rien pour les programmes qui ne sont pas à Winlux. Pour les nôtres
(/usr/bin/winlux-*, /usr/lib/winlux/*), une exception non rattrapée, dans
le fil principal, dans un autre fil ou dans un rappel GTK, écrit une entrée
[CRASH] dans crash.log du compte, au format des .exe : type et message de
l'exception, et la pile, fichier:ligne et fonction, la plus profonde en
premier. winlux-report y ajoute la version et le commit de l'image et, si
l'envoi automatique est activé, le rapport part sans qu'on ait à reproduire.

Rien de personnel : les chemins sous /home/<compte> deviennent /home/<utilisateur>, et le
message de l'exception est coupé à une ligne de 200 caractères. Un même
plantage n'est noté qu'une fois par minute.
"""
import os
import sys

OURS = ("/usr/bin/winlux", "/usr/lib/winlux/", "/usr/libexec/winlux")
REPEAT = 60


def ours(path=None):
    try:
        path = os.path.realpath(path or sys.argv[0])
    except (AttributeError, IndexError, OSError, TypeError):
        return False
    return path.startswith(OURS) and os.environ.get("WINLUX_CRASHHOOK") != "off"


def journal():
    uid = os.geteuid()
    base = os.environ.get("WINLUX_JOURNAL_DIR") or ("/run/winlux/journal" if uid == 0 else f"/run/winlux/journal-{uid}")
    try:
        info = os.lstat(base)
    except OSError:
        return None
    import stat
    if not stat.S_ISDIR(info.st_mode) or info.st_uid != uid:
        return None
    return base


def private(text, limit=200):
    import re
    text = re.sub(r"[\x00-\x1f\x7f]", " ", str(text))
    # Le nom du compte disparaît, le chemin reste reconnaissable : le masquage
    # de winlux-report (noms de fichiers sous /home) s'applique ensuite.
    text = re.sub(r"/home/[^/\s'\"]+", "/home/<utilisateur>", text)
    text = re.sub(r"/run/user/\d+", "/run/user/UID", text)
    return text.strip()[:limit]


def entry(kind, value, tb, where="main"):
    import time
    import traceback
    frames = traceback.extract_tb(tb)[::-1][:40]
    script = os.path.realpath(sys.argv[0]) if sys.argv and sys.argv[0] else "python"
    base = os.path.basename(script).replace(" ", "_") or "python"
    first = frames[0] if frames else None
    where_code = f"{os.path.basename(first.filename)}:{first.name}" if first else "?"
    lines = [f"[CRASH] ts={int(time.time())} sig=0 stop=APPLICATION_FAILURE exception=PYTHON_EXCEPTION "
             f"code=0x0 exe={base} module={base} pid={os.getpid()}",
             f"  path={private(script, 300)}",
             f"  detail=fonction={private(where_code, 120)}",
             f"  detail=type={private(kind.__qualname__, 80)}",
             f"  detail=message={private(value) or '-'}",
             f"  detail=fil={where}",
             f"  detail=python={sys.version.split()[0]}"]
    for frame in frames:
        lines.append(f"  frame#{len(lines)} {private(frame.filename, 160)}:{frame.lineno} {private(frame.name, 80)}")
    # Numérotation à partir de 0, comme les .exe.
    out, n = [], 0
    for line in lines:
        if line.startswith("  frame#"):
            line = f"  frame#{n} " + line.split(" ", 3)[3]
            n += 1
        out.append(line)
    return where_code, "\n".join(out) + "\n"


def repeated(directory, key, now):
    marker = os.path.join(directory, "pycrash-last")
    try:
        with open(marker) as stream:
            last_key, last_ts = stream.read().split("\n")[:2]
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


def record(kind, value, tb, where="main"):
    """Note le plantage ; ne lève jamais rien (on est déjà dans une erreur)."""
    try:
        if kind is None or issubclass(kind, (KeyboardInterrupt, SystemExit, BrokenPipeError)):
            return
        directory = journal()
        if directory is None:
            return
        import time
        key, text = entry(kind, value, tb, where)
        now = int(time.time())
        if repeated(directory, f"{os.path.basename(sys.argv[0])}|{key}|{kind.__qualname__}", now):
            return
        fd = os.open(os.path.join(directory, "crash.log"),
                     os.O_WRONLY | os.O_APPEND | os.O_CREAT | os.O_NOFOLLOW | os.O_CLOEXEC, 0o600)
        try:
            os.write(fd, text.encode("utf-8", "replace"))
        finally:
            os.close(fd)
        offer(now)
    except Exception:
        pass


def offer(since):
    """Proposition de signalement (et envoi automatique s'il est activé),
    dans la session seulement, sans attendre."""
    if not (os.environ.get("DISPLAY") or os.environ.get("WAYLAND_DISPLAY")):
        return
    report = "/usr/bin/winlux-report"
    if os.path.realpath(sys.argv[0]) == report or not os.access(report, os.X_OK):
        return
    import subprocess
    try:
        subprocess.Popen([report, "--crash", "--since", str(since - 1)], stdin=subprocess.DEVNULL,
                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True,
                         env={k: v for k, v in os.environ.items() if not k.startswith(("LD_", "PYTHON"))})
    except OSError:
        pass


def install():
    if not ours():
        return
    previous = sys.excepthook

    def hook(kind, value, tb):
        record(kind, value, tb)
        previous(kind, value, tb)

    sys.excepthook = hook
    import threading
    previous_thread = threading.excepthook

    def thread_hook(args):
        record(args.exc_type, args.exc_value, args.exc_traceback,
               where=getattr(args.thread, "name", "fil") or "fil")
        previous_thread(args)

    threading.excepthook = thread_hook


install()
