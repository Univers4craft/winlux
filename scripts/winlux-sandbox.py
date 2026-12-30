#!/usr/bin/python3
"""Bac à sable : ouvrir un programme Windows inconnu dans un profil jetable (#3474).

Clic droit sur un .exe ou un .msi › « Ouvrir dans un bac à sable ». Le
programme part avec un dossier personnel vide créé pour l'occasion (C:\\,
Documents, Bureau, registre et AppData neufs), qui est effacé à sa fermeture.

Isolation (bubblewrap, déjà présent dans l'ISO avec flatpak) :
- le reste du système est en lecture seule ;
- le vrai dossier personnel, /home, /root, /mnt, /media, /run/media et les
  lecteurs réseau (/run/winlux/drives) sont invisibles ;
- /run est vide sauf le son (PipeWire, PulseAudio) et le fichier DNS : ni bus
  de session, ni relais root de Winlux, ni imprimante ;
- seuls /dev/dri (carte graphique) et /dev/snd sont repris de /dev ;
- le dossier du programme est visible en lecture seule s'il est rangé à part
  (~/Jeux/Démo, /opt/x…) ; dans le dossier personnel, un dossier juste
  dessous (Téléchargements, Bureau…), un dossier caché, /tmp ou la racine
  d'une clé, seul le fichier est recopié dans le profil.

Ce n'est pas une machine virtuelle : le programme partage le serveur X (il
voit les autres fenêtres) et le noyau. Si l'isolation est impossible, le
programme n'est pas lancé du tout : jamais de repli sans isolation.

    winlux-sandbox [--sans-reseau] PROGRAMME [ARGUMENTS…]
"""
import os
from pathlib import Path
import secrets
import shutil
import signal
import stat
import subprocess
import sys


def _interface_lang():
    code = os.environ.get("WINLUX_LANG", "")
    if not code:
        try:
            with open("/etc/winlux/locale.conf", encoding="utf-8") as conf:
                for line in conf:
                    if line.startswith("LANG="): code = line[5:].strip()
        except OSError:
            pass
    code = (code or os.environ.get("LANG", "fr"))[:2].lower()
    return code if code in ("fr", "en", "es", "de") else ("en" if code.isalpha() and code not in ("c", "po") else "fr")


_LANG = _interface_lang()
_COL = {"en": 0, "es": 1, "de": 2}
_TR = {
    'Bac à sable': ('Sandbox', 'Espacio aislado', 'Sandbox'),
    'Ce programme s’ouvre dans un bac à sable : il ne voit pas vos fichiers, et tout ce qu’il crée sera effacé à sa fermeture.':
        ('This program opens in a sandbox: it cannot see your files, and everything it creates is erased when it closes.',
         'Este programa se abre en un espacio aislado: no ve sus archivos y todo lo que cree se borrará al cerrarlo.',
         'Dieses Programm wird in einer Sandbox geöffnet: Es sieht Ihre Dateien nicht, und alles, was es erstellt, wird beim Schließen gelöscht.'),
    'Le bac à sable n’est pas disponible sur ce système. Le programme n’a pas été ouvert.':
        ('The sandbox is not available on this system. The program was not opened.',
         'El espacio aislado no está disponible en este sistema. El programa no se ha abierto.',
         'Die Sandbox ist auf diesem System nicht verfügbar. Das Programm wurde nicht geöffnet.'),
    'Le bac à sable s’ouvre depuis un compte utilisateur, pas depuis le compte administrateur. Le programme n’a pas été ouvert.':
        ('The sandbox opens from a user account, not from the administrator account. The program was not opened.',
         'El espacio aislado se abre desde una cuenta de usuario, no desde la cuenta de administrador. El programa no se ha abierto.',
         'Die Sandbox wird über ein Benutzerkonto geöffnet, nicht über das Administratorkonto. Das Programm wurde nicht geöffnet.'),
    'Fichier introuvable : {name}': ('File not found: {name}', 'Archivo no encontrado: {name}', 'Datei nicht gefunden: {name}'),
}


def _t(text):
    row = _TR.get(text)
    return row[_COL[_LANG]] if row and _LANG in _COL else text


# Dossiers connus du dossier personnel (XDG) : un programme qui s'y trouve est
# recopié seul, pour ne pas montrer tout Téléchargements ou tout le Bureau.
XDG_KEYS = ("DESKTOP", "DOWNLOAD", "TEMPLATES", "PUBLICSHARE", "DOCUMENTS", "MUSIC", "PICTURES", "VIDEOS")
# Variables qui mèneraient hors du profil jetable : retirées.
DROPPED_ENV = ("DBUS_SESSION_BUS_ADDRESS", "SSH_AUTH_SOCK", "GPG_AGENT_INFO", "WINLUX_DRIVE_C", "WINLUX_HOME",
               "WINLUX_REGISTRY_PATH", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_STATE_HOME",
               "XDG_CONFIG_DIRS", "WINLUX_CONTROL_DEMAND", "SESSION_MANAGER", "WINLUX_EXIT_CODE_FILE")
HIDDEN = ("/home", "/root", "/mnt", "/media", "/srv", "/tmp", "/var/tmp", "/run")


def user_dirs(home, text):
    """Dossiers connus lus dans user-dirs.dirs : {"DOWNLOAD": Path, …}."""
    found = {}
    for line in text.splitlines():
        line = line.strip()
        if not line.startswith("XDG_") or "=" not in line: continue
        key, value = line.split("=", 1)
        key = key[4:].removesuffix("_DIR")
        value = value.strip().strip('"')
        if value.startswith("$HOME"): value = str(home) + value[5:]
        if key in XDG_KEYS and value.startswith("/"): found[key] = Path(os.path.normpath(value))
    return found


def _within(child, parent):
    return child == parent or parent in child.parents


def program_inside(program, home, profile, known, ismount=os.path.ismount, realpath=os.path.realpath):
    """Chemin du programme vu dans le bac à sable, et ce qu'il faut monter ou
    copier : ("copy", source, destination dans le profil) ou ("bind", dossier).

    Le dossier du programme n'est montré (en lecture seule) que s'il ne
    contient rien de ce qui doit rester caché : ni la racine, ni /home, /tmp…,
    ni le dossier personnel ou un de ses dossiers connus, ni un dossier
    caché, ni la racine d'un disque ou d'un lecteur réseau. Sinon le fichier
    est recopié seul dans le profil."""
    program = Path(os.path.normpath(program))
    real = Path(realpath(program))
    folder = real.parent
    home = Path(os.path.normpath(home))
    # Tout est comparé sous les deux formes, telle quelle et résolue (lien
    # symbolique vers /home, dossier personnel ailleurs…) : un seul désaccord
    # suffit pour recopier le fichier au lieu de montrer le dossier.
    def forms(path):
        path = Path(os.path.normpath(path))
        return {path, Path(realpath(path))}
    folders = forms(program.parent) | {folder}
    homes = forms(home)
    guarded = set().union(*(forms(g) for g in (home, profile, *known.values(), *HIDDEN)))
    known_dirs = set().union(set(), *(forms(k) for k in known.values()))
    def unsafe(candidate):
        hidden_part = any(_within(candidate, h) and any(part.startswith(".") for part in candidate.relative_to(h).parts)
                          for h in homes)
        return (any(_within(g, candidate) for g in guarded) or candidate in known_dirs
                or candidate.parent in homes or hidden_part or ismount(str(candidate)))
    if any(unsafe(candidate) for candidate in folders):
        base = next((h for h in (home, *homes) if _within(program.parent, h)), None)
        relative = program.parent.relative_to(base) if base else Path()
        return home / relative / program.name, ("copy", real, Path(profile) / relative / program.name)
    return real, ("bind", folder)


def build_command(program, args, *, home, profile, runtime_dir, opener, network=True,
                  exists=os.path.exists, realpath=os.path.realpath, known=None, ismount=lambda _path: False):
    """Ligne de commande bwrap. Pure (tests) : exists/realpath/ismount sont injectables."""
    known = known or {}
    inside, placement = program_inside(program, home, profile, known, ismount=ismount)
    cmd = ["bwrap", "--ro-bind", "/", "/",
           "--dev", "/dev", "--proc", "/proc",
           "--unshare-pid", "--unshare-uts", "--unshare-cgroup-try",
           "--die-with-parent", "--new-session", "--cap-drop", "ALL"]
    if not network: cmd.append("--unshare-net")
    for device in ("/dev/dri", "/dev/snd"):
        if exists(device): cmd += ["--dev-bind", device, device]
    for hidden in HIDDEN:
        if exists(hidden): cmd += ["--tmpfs", hidden]
    if exists("/run/media"): cmd += ["--tmpfs", "/run/media"]
    # Après les tmpfs : ce qui doit rester visible.
    cmd += ["--ro-bind-try", "/tmp/.X11-unix", "/tmp/.X11-unix"]
    resolv = realpath("/etc/resolv.conf")
    if resolv.startswith(("/run/", "/tmp/")) and exists(resolv): cmd += ["--ro-bind", resolv, resolv]
    for name in ("/run/winlux/control.txt", "/run/winlux/firmware"):
        if exists(name): cmd += ["--ro-bind", name, name]
    cmd += ["--dir", runtime_dir, "--chmod", "0700", runtime_dir]
    for socket in ("pipewire-0", "pulse/native"):
        source = os.path.join(runtime_dir, socket)
        if exists(source): cmd += ["--ro-bind", source, source]
    cmd += ["--bind", str(profile), str(home)]
    if placement[0] == "bind": cmd += ["--ro-bind", str(placement[1]), str(placement[1])]
    # Le programme d'ouverture lui-même (winlux-open, ou un faux dans les tests).
    cmd += ["--ro-bind", opener, opener]
    cmd += ["--chdir", str(home), "--", opener, str(inside), *args]
    return cmd


def sandbox_env(env, home, runtime_dir, xauthority=None):
    clean = {key: value for key, value in env.items() if key not in DROPPED_ENV and not key.startswith("WINLUX_DRIVE_")}
    clean.update(HOME=str(home), TMPDIR="/tmp", XDG_RUNTIME_DIR=runtime_dir, WINLUX_SANDBOX="1")
    if xauthority: clean["XAUTHORITY"] = xauthority
    else: clean.pop("XAUTHORITY", None)
    return clean


def remove_tree(path):
    def writable(function, name, _error):
        try:
            # Jamais à travers un lien : il pourrait viser un fichier hors du profil.
            os.chmod(os.path.dirname(name), stat.S_IRWXU)
            if not os.path.islink(name): os.chmod(name, stat.S_IRWXU)
            function(name)
        except OSError:
            pass
    for root, folders, _files in os.walk(path):
        for folder in folders:
            target = os.path.join(root, folder)
            if os.path.islink(target): continue
            try: os.chmod(target, stat.S_IRWXU)
            except OSError: pass
    shutil.rmtree(path, onerror=writable)


def profiles_root(env, home):
    return Path(env.get("XDG_CACHE_HOME") or Path(home) / ".cache") / "winlux" / "bac-a-sable"


def clean_stale(root):
    """Profils restés après une coupure de courant : effacés s'ils n'ont plus de
    processus vivant."""
    try: entries = list(Path(root).iterdir())
    except OSError: return
    for entry in entries:
        try: pid = int((entry / ".pid").read_text().strip())
        except (OSError, ValueError): pid = 0
        if pid and Path(f"/proc/{pid}").exists(): continue
        remove_tree(entry)


def make_profile(root, home, user_dirs_text, known):
    root.mkdir(parents=True, exist_ok=True)
    os.chmod(root, 0o700)
    profile = root / secrets.token_hex(6)
    profile.mkdir(mode=0o700)
    (profile / ".pid").write_text(str(os.getpid()))
    if user_dirs_text:
        (profile / ".config").mkdir()
        (profile / ".config/user-dirs.dirs").write_text(user_dirs_text, encoding="utf-8")
    for folder in known.values():
        try: (profile / folder.relative_to(home)).mkdir(parents=True, exist_ok=True)
        except (ValueError, OSError): pass
    return profile


def message(text, error=True):
    print(text, file=sys.stderr)
    if os.environ.get("WINLUX_SANDBOX_QUIET") or not os.environ.get("DISPLAY"): return
    if not error:
        # Notification par D-Bus (winlux-notifications), envoyée avant
        # l'entrée dans le bac à sable ; notify-send n'est pas dans l'ISO.
        try:
            import gi
            from gi.repository import Gio, GLib
            bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
            bus.call_sync("org.freedesktop.Notifications", "/org/freedesktop/Notifications",
                          "org.freedesktop.Notifications", "Notify",
                          GLib.Variant("(susssasa{sv}i)", ("Winlux", 0, "security-high", _t("Bac à sable"), text, [], {}, -1)),
                          None, Gio.DBusCallFlags.NONE, 2000, None)
            return
        except Exception:  # pas de bus, pas de serveur, pas de PyGObject
            pass
        if shutil.which("notify-send"):
            subprocess.run(["notify-send", "-i", "security-high", _t("Bac à sable"), text], check=False,
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        return
    try:
        import gi
        gi.require_version("Gtk", "3.0")
        from gi.repository import Gtk
        dialog = Gtk.MessageDialog(message_type=Gtk.MessageType.ERROR, buttons=Gtk.ButtonsType.OK, text=_t("Bac à sable"))
        dialog.format_secondary_text(text)
        dialog.set_title(_t("Bac à sable"))
        dialog.run()
        dialog.destroy()
    except (ImportError, ValueError):
        pass


def x_cookie(env, home, target):
    """Cookie X de la session recopié dans le profil, s'il y en a un.

    Pas de cookie « non fiable » (extension SECURITY) : les serveurs X de
    Winlux acceptent aussi le compte par son identité (xhost si:localuser),
    un programme pourrait donc s'en passer. Seul un serveur X imbriqué
    isolerait vraiment l'affichage."""
    source = env.get("XAUTHORITY") or str(home / ".Xauthority")
    if os.path.isfile(source):
        shutil.copyfile(source, target)
        return True
    return False


def isolation_works(bwrap):
    try:
        return subprocess.run([bwrap, "--ro-bind", "/", "/", "--unshare-pid", "--proc", "/proc", "--dev", "/dev", "true"],
                              stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=20).returncode == 0
    except (OSError, subprocess.TimeoutExpired):
        return False


def main(argv):
    network = True
    while argv and argv[0] in ("--sans-reseau", "--no-network"):
        network = False
        argv = argv[1:]
    if not argv or argv[0].startswith("-"):
        print(__doc__.strip().splitlines()[-1].strip(), file=sys.stderr)
        return 2
    program = Path(os.path.abspath(argv[0]))
    if not program.is_file():
        message(_t("Fichier introuvable : {name}").format(name=program.name))
        return 2
    if os.getuid() == 0 and not os.environ.get("WINLUX_SANDBOX_ALLOW_ROOT"):
        message(_t("Le bac à sable s’ouvre depuis un compte utilisateur, pas depuis le compte administrateur. Le programme n’a pas été ouvert."))
        return 3
    bwrap = shutil.which("bwrap")
    if not bwrap or not isolation_works(bwrap):
        message(_t("Le bac à sable n’est pas disponible sur ce système. Le programme n’a pas été ouvert."))
        return 3
    env = dict(os.environ)
    home = Path(os.path.normpath(env.get("HOME") or Path.home()))
    try: dirs_text = (Path(env.get("XDG_CONFIG_HOME") or home / ".config") / "user-dirs.dirs").read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError): dirs_text = ""
    known = {key: path for key, path in user_dirs(home, dirs_text).items() if str(path).startswith(str(home) + "/")}
    root = profiles_root(env, home)
    clean_stale(root)
    profile = make_profile(root, home, dirs_text, known)
    runtime_dir = env.get("XDG_RUNTIME_DIR") or f"/run/user/{os.getuid()}"
    xauthority = str(home / ".Xauthority") if x_cookie(env, home, profile / ".Xauthority") else None
    opener = env.get("WINLUX_SANDBOX_OPEN") or "/usr/bin/winlux-open"
    _inside, placement = program_inside(program, home, profile, known)
    if placement[0] == "copy":
        placement[2].parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(placement[1], placement[2])
    cmd = build_command(program, argv[1:], home=home, profile=profile, runtime_dir=runtime_dir,
                        opener=opener, network=network, known=known, ismount=os.path.ismount)
    cmd[0] = bwrap
    message(_t("Ce programme s’ouvre dans un bac à sable : il ne voit pas vos fichiers, et tout ce qu’il crée sera effacé à sa fermeture."), error=False)
    child = None

    def stop(signum, _frame):
        if child and child.poll() is None: child.terminate()
        raise SystemExit(128 + signum)
    for signum in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
        signal.signal(signum, stop)
    try:
        child = subprocess.Popen(cmd, env=sandbox_env(env, home, runtime_dir, xauthority))
        return child.wait()
    finally:
        if child and child.poll() is None:
            child.kill()
            child.wait()
        remove_tree(profile)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
