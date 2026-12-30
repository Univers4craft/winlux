#!/usr/bin/python3
"""Stockage et nettoyage automatique de Winlux (#1327).

Deux moitiés dans un seul fichier, installé en /usr/bin/winlux-storage :

* le service, sous le compte (jamais root) :

    winlux-storage status              état en JSON : disque, réglages, tailles, dernier nettoyage
    winlux-storage run [--dry-run]     nettoie maintenant avec les réglages choisis
    winlux-storage set CLÉ VALEUR      auto on|off, when lowspace|daily|weekly|monthly,
                                       temp on|off, trash_days N, downloads_days N
    winlux-storage watch               veille du nettoyage automatique (une seule par compte)
    winlux-storage tick                une vérification de la veille (tests)

* la page « Stockage » des Paramètres (classe StoragePanel), chargée comme
  module par winlux-settings-pages.

Le nettoyage automatique est désactivé par défaut. Tant qu'il l'est, aucun
processus ne tourne : la session ne lance la veille que s'il est activé, et
la veille s'arrête d'elle-même dès qu'on le désactive.

Ce qui peut être retiré, chaque catégorie réglable à part :
- les fichiers temporaires des programmes Windows (%TEMP%, soit
  ~/AppData/Local/Temp) restés sans modification depuis un jour et ouverts
  par aucun programme ;
- les éléments de la Corbeille supprimés depuis plus de N jours (30 par défaut) ;
- les fichiers de Téléchargements ni ouverts ni modifiés depuis N jours
  (jamais par défaut).
Rien d'autre n'est touché. Un lien symbolique n'est jamais suivi : il est
retiré lui-même, jamais sa cible.
"""
import errno
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import sys
import time


def _interface_lang():
    code = os.environ.get("WINLUX_LANG", "")
    if not code:
        try:
            with open("/etc/winlux/locale.conf", encoding="utf-8") as conf:
                for line in conf:
                    if line.startswith("LANG="):
                        code = line[5:].strip()
        except OSError:
            pass
    code = (code or os.environ.get("LANG", "fr"))[:2].lower()
    return code if code in ("fr", "en", "es", "de") else ("en" if code.isalpha() and code not in ("c", "po") else "fr")


_LANG = _interface_lang()
_COL = {"en": 0, "es": 1, "de": 2}

# Texte français -> (anglais, espagnol, allemand).
_TR = {
    "Stockage": ("Storage", "Almacenamiento", "Speicher"),
    "Disque du dossier personnel": ("Home folder disk", "Disco de la carpeta personal", "Datenträger des persönlichen Ordners"),
    "{used} utilisés sur {total} · {free} libres": ("{used} used of {total} · {free} free", "{used} usados de {total} · {free} libres", "{used} von {total} belegt · {free} frei"),
    "Il reste peu de place sur ce disque.": ("This disk is running out of space.", "Queda poco espacio en este disco.", "Auf diesem Datenträger wird der Platz knapp."),
    "Nettoyage automatique": ("Automatic cleanup", "Limpieza automática", "Automatische Bereinigung"),
    "Libère de la place tout seul en retirant les fichiers inutiles choisis ci-dessous.": (
        "Frees space on its own by removing the unneeded files chosen below.",
        "Libera espacio por sí solo quitando los archivos innecesarios elegidos abajo.",
        "Gibt selbstständig Platz frei, indem die unten gewählten unnötigen Dateien entfernt werden."),
    "Désactivé : rien n’est supprimé sans que vous le demandiez.": (
        "Off: nothing is deleted unless you ask.", "Desactivado: no se elimina nada sin que lo pida.",
        "Aus: Es wird nichts gelöscht, ohne dass Sie es verlangen."),
    "Quand le lancer": ("When to run it", "Cuándo ejecutarla", "Wann ausführen"),
    "Quand il reste peu de place": ("When free space is low", "Cuando queda poco espacio", "Wenn der Speicher knapp wird"),
    "Chaque jour": ("Every day", "Cada día", "Täglich"),
    "Chaque semaine": ("Every week", "Cada semana", "Wöchentlich"),
    "Chaque mois": ("Every month", "Cada mes", "Monatlich"),
    "Fichiers à retirer": ("Files to remove", "Archivos que quitar", "Zu entfernende Dateien"),
    "Fichiers temporaires des programmes": ("Temporary files of programs", "Archivos temporales de los programas", "Temporäre Dateien von Programmen"),
    "Ceux qu’aucun programme n’utilise et qui n’ont pas changé depuis un jour.": (
        "Those no program is using and that have not changed for a day.",
        "Los que ningún programa usa y que no han cambiado desde hace un día.",
        "Solche, die kein Programm verwendet und die sich seit einem Tag nicht geändert haben."),
    "Corbeille": ("Recycle Bin", "Papelera de reciclaje", "Papierkorb"),
    "Supprimer les éléments qui y sont depuis plus de :": ("Delete items that have been there for more than:", "Eliminar los elementos que lleven allí más de:", "Elemente löschen, die länger darin liegen als:"),
    "Téléchargements": ("Downloads", "Descargas", "Downloads"),
    "Supprimer les fichiers ni ouverts ni modifiés depuis :": ("Delete files not opened or changed for:", "Eliminar los archivos no abiertos ni modificados desde hace:", "Dateien löschen, die nicht geöffnet oder geändert wurden seit:"),
    "Jamais": ("Never", "Nunca", "Nie"),
    "1 jour": ("1 day", "1 día", "1 Tag"),
    "{n} jours": ("{n} days", "{n} días", "{n} Tagen"),
    "Nettoyer maintenant": ("Clean now", "Limpiar ahora", "Jetzt bereinigen"),
    "Nettoyage en cours…": ("Cleaning…", "Limpiando…", "Wird bereinigt…"),
    "Pas encore de nettoyage.": ("No cleanup yet.", "Todavía no hay ninguna limpieza.", "Noch keine Bereinigung."),
    "Dernier nettoyage : {date}, {freed} libérés.": ("Last cleanup: {date}, {freed} freed.", "Última limpieza: {date}, {freed} liberados.", "Letzte Bereinigung: {date}, {freed} freigegeben."),
    "Nettoyage terminé : {freed} libérés.": ("Cleanup finished: {freed} freed.", "Limpieza terminada: {freed} liberados.", "Bereinigung abgeschlossen: {freed} freigegeben."),
    "Rien à nettoyer pour l’instant.": ("Nothing to clean right now.", "Nada que limpiar por ahora.", "Im Moment gibt es nichts zu bereinigen."),
    "Nettoyage automatique : {freed} libérés": ("Automatic cleanup: {freed} freed", "Limpieza automática: {freed} liberados", "Automatische Bereinigung: {freed} freigegeben"),
    "Fichiers temporaires, Corbeille et Téléchargements, selon vos réglages de Stockage.": (
        "Temporary files, Recycle Bin and Downloads, following your Storage settings.",
        "Archivos temporales, Papelera y Descargas, según sus ajustes de Almacenamiento.",
        "Temporäre Dateien, Papierkorb und Downloads, gemäß Ihren Speichereinstellungen."),
    "Prêt à être retiré maintenant : {size}": ("Ready to remove now: {size}", "Listo para quitar ahora: {size}", "Jetzt entfernbar: {size}"),
    "Le nettoyage a échoué": ("The cleanup failed", "La limpieza ha fallado", "Die Bereinigung ist fehlgeschlagen"),
    "o": ("B", "B", "B"),
    "Ko": ("KB", "KB", "KB"),
    "Mo": ("MB", "MB", "MB"),
    "Go": ("GB", "GB", "GB"),
    "To": ("TB", "TB", "TB"),
}


def _t(text):
    row = _TR.get(text)
    return row[_COL[_LANG]] if row and _LANG in _COL else text


# ── Emplacements ────────────────────────────────────────────────────────────

def home():
    return Path(os.environ.get("WINLUX_STORAGE_HOME") or os.environ.get("HOME") or os.path.expanduser("~"))


def config_path():
    if os.environ.get("WINLUX_STORAGE_CONFIG"): return Path(os.environ["WINLUX_STORAGE_CONFIG"])
    base = os.environ.get("XDG_CONFIG_HOME") or str(home() / ".config")
    return Path(base) / "winlux" / "storage.json"


def state_path():
    if os.environ.get("WINLUX_STORAGE_STATE"): return Path(os.environ["WINLUX_STORAGE_STATE"])
    base = os.environ.get("XDG_STATE_HOME") or str(home() / ".local/state")
    return Path(base) / "winlux" / "storage-state.json"


def lock_path():
    base = os.environ.get("XDG_RUNTIME_DIR") or str(home() / ".cache")
    return Path(base) / "winlux-storage-watch.lock"


def temp_dir():
    """%TEMP% des programmes Windows : C:\\Users\\<compte>\\AppData\\Local\\Temp = ~/AppData/Local/Temp."""
    if os.environ.get("WINLUX_STORAGE_TEMP"): return Path(os.environ["WINLUX_STORAGE_TEMP"])
    return home() / "AppData" / "Local" / "Temp"


def trash_dir():
    if os.environ.get("WINLUX_STORAGE_TRASH"): return Path(os.environ["WINLUX_STORAGE_TRASH"])
    base = os.environ.get("XDG_DATA_HOME") or str(home() / ".local/share")
    return Path(base) / "Trash"


def downloads_dir():
    """Dossier Téléchargements (XDG_DOWNLOAD_DIR de user-dirs.dirs), jamais le dossier personnel lui-même."""
    if os.environ.get("WINLUX_STORAGE_DOWNLOADS"): return Path(os.environ["WINLUX_STORAGE_DOWNLOADS"])
    base = home()
    dirs = Path(os.environ.get("XDG_CONFIG_HOME") or str(base / ".config")) / "user-dirs.dirs"
    try:
        for line in dirs.read_text(encoding="utf-8").splitlines():
            if line.startswith("XDG_DOWNLOAD_DIR="):
                value = line.split("=", 1)[1].strip().strip('"').replace("$HOME", str(base))
                path = Path(value)
                if path.is_absolute() and path.resolve() != base.resolve(): return path
    except OSError:
        pass
    for name in ("Téléchargements", "Downloads"):
        if (base / name).is_dir(): return base / name
    return base / "Downloads"


# ── Réglages ────────────────────────────────────────────────────────────────

DEFAULTS = {"auto": False, "when": "lowspace", "temp": True, "trash_days": 30, "downloads_days": 0}
WHEN = ("lowspace", "daily", "weekly", "monthly")
DAY_CHOICES = (0, 1, 14, 30, 60)
PERIOD = {"daily": 86400, "weekly": 7 * 86400, "monthly": 30 * 86400}
# Peu de place : moins de 10 % du disque ou moins de 2 Gio libres.
LOW_RATIO, LOW_BYTES = 0.10, 2 << 30
# Quand il reste peu de place, pas plus d'un passage par heure.
LOW_SPACING = 3600
TEMP_AGE = 86400
DAY = 86400


def load_config():
    config = dict(DEFAULTS)
    try:
        saved = json.loads(config_path().read_text(encoding="utf-8"))
    except (OSError, ValueError):
        saved = {}
    if isinstance(saved, dict):
        if isinstance(saved.get("auto"), bool): config["auto"] = saved["auto"]
        if saved.get("when") in WHEN: config["when"] = saved["when"]
        if isinstance(saved.get("temp"), bool): config["temp"] = saved["temp"]
        for key in ("trash_days", "downloads_days"):
            if saved.get(key) in DAY_CHOICES and not isinstance(saved.get(key), bool): config[key] = saved[key]
    return config


def _write_json(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(path.name + ".tmp")
    tmp.write_text(json.dumps(data, indent=1, sort_keys=True) + "\n", encoding="utf-8")
    os.replace(tmp, path)


def save_config(config):
    _write_json(config_path(), {key: config[key] for key in DEFAULTS})


def load_state():
    try:
        state = json.loads(state_path().read_text(encoding="utf-8"))
        return state if isinstance(state, dict) else {}
    except (OSError, ValueError):
        return {}


def set_value(key, value):
    """Change un réglage ; renvoie la configuration. ValueError si la valeur est refusée."""
    config = load_config()
    if key in ("auto", "temp"):
        if value not in ("on", "off", "1", "0", "true", "false"): raise ValueError(value)
        config[key] = value in ("on", "1", "true")
    elif key == "when":
        if value not in WHEN: raise ValueError(value)
        config[key] = value
    elif key in ("trash_days", "downloads_days"):
        if not value.isdigit() or int(value) not in DAY_CHOICES: raise ValueError(value)
        config[key] = int(value)
    else:
        raise KeyError(key)
    save_config(config)
    return config


# ── Disque ──────────────────────────────────────────────────────────────────

def disk(path=None):
    path = Path(path or home())
    while not path.exists() and path != path.parent: path = path.parent
    info = os.statvfs(path)
    total = info.f_blocks * info.f_frsize
    free = info.f_bavail * info.f_frsize
    return {"total": total, "free": free, "used": max(0, total - info.f_bfree * info.f_frsize)}


def space_is_low(info):
    return info["total"] > 0 and (info["free"] < LOW_BYTES or info["free"] < info["total"] * LOW_RATIO)


def human(size):
    """Taille lisible : 512 o, 3,4 Mo, 120 Go (unités de 1024)."""
    value, unit = float(size), "o"
    for unit in ("o", "Ko", "Mo", "Go", "To"):
        if value < 1000 or unit == "To": break
        value /= 1024
    if unit == "o": return f"{int(value)} {_t(unit)}"
    text = f"{value:.1f}" if value < 10 else f"{value:.0f}"
    if _LANG != "en": text = text.replace(".", ",")
    return f"{text} {_t(unit)}"


# ── Ce qui peut partir ──────────────────────────────────────────────────────

def _lsize(path):
    """Taille d'un fichier, d'un lien (lui-même) ou d'un dossier, sans suivre de lien."""
    try:
        info = os.lstat(path)
    except OSError:
        return 0
    if not stat.S_ISDIR(info.st_mode): return info.st_blocks * 512 if info.st_blocks else info.st_size
    total = info.st_blocks * 512
    for root, dirs, files in os.walk(path, followlinks=False):
        for name in dirs + files:
            try:
                sub = os.lstat(os.path.join(root, name))
                total += sub.st_blocks * 512 if sub.st_blocks else sub.st_size
            except OSError:
                pass
    return total


def _newest(path):
    """Dernière modification dans un fichier ou un dossier (le plus récent de son contenu), sans suivre de lien."""
    try:
        info = os.lstat(path)
    except OSError:
        return time.time()
    newest = info.st_mtime
    if stat.S_ISDIR(info.st_mode):
        for root, dirs, files in os.walk(path, followlinks=False):
            for name in dirs + files:
                try:
                    sub = os.lstat(os.path.join(root, name))
                    newest = max(newest, sub.st_mtime)
                except OSError:
                    pass
    return newest


def open_paths(under):
    """Fichiers sous `under` ouverts par un processus du compte (descripteurs de /proc)."""
    under = str(under).rstrip("/") + "/"
    found = set()
    proc = Path(os.environ.get("WINLUX_STORAGE_PROC", "/proc"))
    try:
        pids = [p for p in os.listdir(proc) if p.isdigit()]
    except OSError:
        return found
    for pid in pids:
        fd_dir = proc / pid / "fd"
        try:
            names = os.listdir(fd_dir)
        except OSError:
            continue
        for fd in names:
            try:
                target = os.readlink(fd_dir / fd)
            except OSError:
                continue
            if target.startswith(under): found.add(target)
        try:
            cwd = os.readlink(proc / pid / "cwd")
            if (cwd + "/").startswith(under): found.add(cwd)
        except OSError:
            pass
    return found


def _in_use(path, busy):
    text = str(path)
    return any(item == text or item.startswith(text + "/") for item in busy)


def temp_candidates(now=None):
    now = time.time() if now is None else now
    root = temp_dir()
    try:
        entries = list(os.scandir(root))
    except OSError:
        return []
    busy = open_paths(root)
    out = []
    for entry in entries:
        path = Path(entry.path)
        if _newest(path) > now - TEMP_AGE or _in_use(path, busy): continue
        out.append(path)
    return out


def _trash_date(info_file):
    try:
        for line in info_file.read_text(encoding="utf-8", errors="replace").splitlines():
            if line.startswith("DeletionDate="):
                return time.mktime(time.strptime(line.split("=", 1)[1].strip()[:19], "%Y-%m-%dT%H:%M:%S"))
    except (OSError, ValueError, OverflowError):
        pass
    return None


def trash_candidates(days, now=None):
    """(élément de files/, fiche de info/) supprimés depuis plus de `days` jours."""
    if not days: return []
    now = time.time() if now is None else now
    root = trash_dir()
    out = []
    try:
        infos = list(os.scandir(root / "info"))
    except OSError:
        return []
    for entry in infos:
        if not entry.name.endswith(".trashinfo") or entry.is_symlink(): continue
        when = _trash_date(Path(entry.path))
        if when is None or when > now - days * DAY: continue
        name = entry.name[:-len(".trashinfo")]
        if not name or "/" in name or name in (".", ".."): continue
        out.append((root / "files" / name, Path(entry.path)))
    return out


def downloads_candidates(days, now=None):
    """Fichiers de Téléchargements ni ouverts ni modifiés depuis `days` jours (les dossiers restent)."""
    if not days: return []
    now = time.time() if now is None else now
    root = downloads_dir()
    limit = now - days * DAY
    if not root.is_dir() or root.is_symlink(): return []
    busy = open_paths(root)
    out = []
    for base, dirs, files in os.walk(root, followlinks=False):
        for name in files:
            path = Path(base) / name
            try:
                info = os.lstat(path)
            except OSError:
                continue
            if max(info.st_mtime, info.st_atime) > limit or _in_use(path, busy): continue
            out.append(path)
    return out


def plan(config, now=None):
    """Ce que le nettoyage retirerait : {catégorie: [chemins]} (Corbeille : couples)."""
    return {"temp": temp_candidates(now) if config["temp"] else [],
            "trash": trash_candidates(config["trash_days"], now),
            "downloads": downloads_candidates(config["downloads_days"], now)}


def plan_sizes(work):
    return {"temp": sum(_lsize(p) for p in work["temp"]),
            "trash": sum(_lsize(f) + _lsize(i) for f, i in work["trash"]),
            "downloads": sum(_lsize(p) for p in work["downloads"])}


# ── Suppression ─────────────────────────────────────────────────────────────

def _inside(path, root):
    """Vrai si `path` est dans `root` sans passer par un lien (dossier parent réel)."""
    try:
        parent = Path(os.path.realpath(path.parent))
        base = Path(os.path.realpath(root))
    except OSError:
        return False
    return parent == base or base in parent.parents


def remove(path, root):
    """Retire un fichier, un lien (lui-même) ou un dossier ; jamais hors de `root`."""
    if not _inside(path, root): return False
    try:
        info = os.lstat(path)
    except FileNotFoundError:
        return True
    except OSError:
        return False
    try:
        if stat.S_ISDIR(info.st_mode):
            shutil.rmtree(path)
        else:
            os.unlink(path)
        return True
    except OSError:
        return False


def _prune_empty(root):
    """Dossiers vides laissés dans Téléchargements par le nettoyage (la racine reste)."""
    for base, dirs, files in os.walk(root, topdown=False, followlinks=False):
        if Path(base) == Path(root): continue
        try:
            os.rmdir(base)
        except OSError:
            pass


def clean(config, dry_run=False, now=None):
    work = plan(config, now)
    sizes = plan_sizes(work)
    if dry_run:
        return {"freed": sum(sizes.values()), "sizes": sizes, "items": sum(len(v) for v in work.values()), "dry_run": True}
    freed, items = 0, 0
    for path in work["temp"]:
        size = _lsize(path)
        if remove(path, temp_dir()): freed, items = freed + size, items + 1
    trash = trash_dir()
    for item, info in work["trash"]:
        size = _lsize(item) + _lsize(info)
        if remove(item, trash / "files"):
            remove(info, trash / "info")
            freed, items = freed + size, items + 1
    removed_downloads = False
    for path in work["downloads"]:
        size = _lsize(path)
        if remove(path, downloads_dir()):
            freed, items, removed_downloads = freed + size, items + 1, True
    if removed_downloads: _prune_empty(downloads_dir())
    return {"freed": freed, "sizes": sizes, "items": items, "dry_run": False}


def record(result, reason):
    state = load_state()
    state.update({"last_run": int(time.time()), "last_freed": int(result["freed"]),
                  "last_items": int(result["items"]), "last_reason": reason})
    _write_json(state_path(), state)
    return state


def notify(freed):
    if os.environ.get("WINLUX_STORAGE_NO_NOTIFY"): return
    title = _t("Nettoyage automatique : {freed} libérés").format(freed=human(freed))
    body = _t("Fichiers temporaires, Corbeille et Téléchargements, selon vos réglages de Stockage.")
    tool = shutil.which("notify-send")
    try:
        if tool:
            subprocess.run([tool, "-a", _t("Stockage"), "-i", "drive-harddisk", title, body], timeout=5,
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    except (OSError, subprocess.SubprocessError):
        pass


# ── Veille ──────────────────────────────────────────────────────────────────

def due(config, state, info, now=None):
    """Raison de nettoyer maintenant (lowspace, daily…), sinon None."""
    if not config["auto"]: return None
    now = time.time() if now is None else now
    last = state.get("last_run") if isinstance(state.get("last_run"), (int, float)) else 0
    if config["when"] == "lowspace":
        return "lowspace" if space_is_low(info) and now - last >= LOW_SPACING else None
    return config["when"] if now - last >= PERIOD[config["when"]] else None


def tick(now=None):
    """Une vérification : nettoie si c'est le moment. Renvoie le résultat ou None."""
    config = load_config()
    reason = due(config, load_state(), disk(), now)
    if reason is None: return None
    result = clean(config, now=now)
    record(result, reason)
    if result["freed"] > 0: notify(result["freed"])
    return result


def watch():
    """Veille unique du compte : vérifie toutes les 30 minutes, s'arrête si le nettoyage est désactivé."""
    import fcntl
    path = lock_path()
    path.parent.mkdir(parents=True, exist_ok=True)
    handle = open(path, "a+")
    try:
        fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError as error:
        if error.errno in (errno.EAGAIN, errno.EACCES): return 0
        raise
    interval = float(os.environ.get("WINLUX_STORAGE_INTERVAL", "1800"))
    # Premier passage un peu après l'ouverture de session : pas pendant le démarrage du bureau.
    time.sleep(float(os.environ.get("WINLUX_STORAGE_DELAY", "120")))
    while load_config()["auto"]:
        try:
            tick()
        except Exception as error:  # la veille ne doit jamais mourir sur un fichier bizarre
            print(f"winlux-storage: {error}", file=sys.stderr)
        slept = 0.0
        while slept < interval:
            time.sleep(min(60.0, interval - slept))
            slept += 60.0
            if not load_config()["auto"]: return 0
    return 0


def start_watch():
    """Lance la veille détachée (activation depuis Paramètres) ; elle reste seule grâce au verrou."""
    args = [sys.executable, os.path.abspath(__file__), "watch"]
    try:
        subprocess.Popen(args, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                         start_new_session=True)
    except OSError:
        pass


def status():
    config = load_config()
    info = disk()
    sizes = plan_sizes(plan(config))
    return {"config": config, "disk": info, "low": space_is_low(info), "ready": sizes,
            "ready_total": sum(sizes.values()), "state": load_state(),
            "paths": {"temp": str(temp_dir()), "trash": str(trash_dir()), "downloads": str(downloads_dir())}}


def main(argv):
    command = argv[1] if len(argv) > 1 else "status"
    if command == "status":
        print(json.dumps(status(), ensure_ascii=False))
        return 0
    if command == "run":
        dry = "--dry-run" in argv[2:]
        result = clean(load_config(), dry_run=dry)
        if not dry: record(result, "manual")
        print(json.dumps(result))
        return 0
    if command == "set" and len(argv) == 4:
        try:
            config = set_value(argv[2], argv[3])
        except (KeyError, ValueError):
            print(f"winlux-storage: réglage refusé : {argv[2]} {argv[3]}", file=sys.stderr)
            return 2
        if argv[2] == "auto" and config["auto"] and not os.environ.get("WINLUX_STORAGE_NO_WATCH"): start_watch()
        print(json.dumps(config))
        return 0
    if command == "watch":
        return watch()
    if command == "tick":
        result = tick()
        print(json.dumps(result))
        return 0
    print(__doc__.split("\n\n")[1], file=sys.stderr)
    return 2


# ── Page « Stockage » des Paramètres ────────────────────────────────────────

def available():
    return True


def page(host):
    return StoragePanel(host)


class StoragePanel:
    """Page Stockage : disque du dossier personnel et nettoyage automatique."""

    def __init__(self, host):
        import gi
        gi.require_version("Gtk", "3.0")
        from gi.repository import GLib, Gtk
        self.Gtk, self.GLib, self.host = Gtk, GLib, host
        self.building = True
        config = load_config()
        info = disk()

        box = host.card()
        bar = Gtk.LevelBar(min_value=0, max_value=1)
        bar.set_name("storage-bar")
        bar.set_value(info["used"] / info["total"] if info["total"] else 0)
        bar.set_size_request(260, 8)
        usage = _t("{used} utilisés sur {total} · {free} libres").format(
            used=human(info["used"]), total=human(info["total"]), free=human(info["free"]))
        host.row(box, _t("Disque du dossier personnel"), bar, usage)
        if space_is_low(info):
            warn = Gtk.Label(label=_t("Il reste peu de place sur ce disque."), xalign=0, wrap=True)
            warn.get_style_context().add_class("error")
            box.pack_start(warn, False, False, 0)

        host.section(_t("Nettoyage automatique"))
        box = host.card()
        self.auto = host.switch(box, _t("Nettoyage automatique"), config["auto"], self.toggle,
                                _t("Libère de la place tout seul en retirant les fichiers inutiles choisis ci-dessous.")
                                if config["auto"] else _t("Désactivé : rien n’est supprimé sans que vous le demandiez."))
        self.auto.set_name("storage-auto")
        self.when = host.combo(box, _t("Quand le lancer"),
                               [("lowspace", _t("Quand il reste peu de place")), ("daily", _t("Chaque jour")),
                                ("weekly", _t("Chaque semaine")), ("monthly", _t("Chaque mois"))],
                               config["when"], lambda value: self.set("when", value))
        self.when.set_name("storage-when")
        self.when.set_sensitive(config["auto"])

        host.section(_t("Fichiers à retirer"))
        box = host.card()
        temp = host.switch(box, _t("Fichiers temporaires des programmes"), config["temp"],
                           lambda on: self.set("temp", "on" if on else "off"),
                           _t("Ceux qu’aucun programme n’utilise et qui n’ont pas changé depuis un jour."))
        temp.set_name("storage-temp")
        days = [(n, _t("Jamais") if n == 0 else _t("1 jour") if n == 1 else _t("{n} jours").format(n=n)) for n in DAY_CHOICES]
        trash = host.combo(box, _t("Corbeille"), days, config["trash_days"],
                           lambda value: self.set("trash_days", value),
                           _t("Supprimer les éléments qui y sont depuis plus de :"))
        trash.set_name("storage-trash")
        downloads = host.combo(box, _t("Téléchargements"), days, config["downloads_days"],
                               lambda value: self.set("downloads_days", value),
                               _t("Supprimer les fichiers ni ouverts ni modifiés depuis :"))
        downloads.set_name("storage-downloads")

        box = host.card()
        self.last = Gtk.Label(xalign=0, wrap=True)
        self.last.set_name("storage-last")
        self.last.get_style_context().add_class("subtitle")
        box.pack_start(self.last, False, False, 0)
        self.ready = Gtk.Label(xalign=0, wrap=True)
        self.ready.set_name("storage-ready")
        self.ready.get_style_context().add_class("subtitle")
        box.pack_start(self.ready, False, False, 0)
        host.actions(box, [(_t("Nettoyer maintenant"), self.clean_now)])
        self.show_last(load_state())
        self.building = False
        self.refresh_ready()

    def set(self, key, value):
        if self.building: return
        try:
            set_value(key, str(value))
        except (KeyError, ValueError):
            return
        self.refresh_ready()

    def toggle(self, on):
        if self.building: return
        set_value("auto", "on" if on else "off")
        self.when.set_sensitive(on)
        subtitle = self.host_subtitle(self.auto)
        if subtitle is not None:
            subtitle.set_text(_t("Libère de la place tout seul en retirant les fichiers inutiles choisis ci-dessous.")
                              if on else _t("Désactivé : rien n’est supprimé sans que vous le demandiez."))
        if on and not os.environ.get("WINLUX_STORAGE_NO_WATCH"): start_watch()

    @staticmethod
    def host_subtitle(widget):
        try:
            labels = widget.get_parent().get_children()[0].get_children()
            return labels[1] if len(labels) > 1 else None
        except (AttributeError, IndexError):
            return None

    def show_last(self, state):
        if state.get("last_run"):
            date = time.strftime("%d/%m/%Y %H:%M" if _LANG != "en" else "%Y-%m-%d %H:%M", time.localtime(state["last_run"]))
            self.last.set_text(_t("Dernier nettoyage : {date}, {freed} libérés.").format(date=date, freed=human(state.get("last_freed", 0))))
        else:
            self.last.set_text(_t("Pas encore de nettoyage."))

    def refresh_ready(self):
        """Taille prête à partir, calculée hors du fil GTK (dossiers volumineux)."""
        import threading
        config = load_config()

        def work():
            try:
                total = sum(plan_sizes(plan(config)).values())
            except Exception:
                total = None
            self.GLib.idle_add(self.show_ready, total)
        threading.Thread(target=work, daemon=True).start()

    def show_ready(self, total):
        if total is not None:
            self.ready.set_text(_t("Prêt à être retiré maintenant : {size}").format(size=human(total)))
        return False

    def clean_now(self):
        import threading
        self.ready.set_text(_t("Nettoyage en cours…"))
        config = load_config()

        def work():
            try:
                result = clean(config)
                state = record(result, "manual")
                self.GLib.idle_add(self.cleaned, result, state, None)
            except Exception as error:
                self.GLib.idle_add(self.cleaned, None, None, str(error))
        threading.Thread(target=work, daemon=True).start()

    def cleaned(self, result, state, error):
        if error:
            self.host.show_error(_t("Le nettoyage a échoué"), error)
            return False
        self.show_last(state)
        self.ready.set_text(_t("Nettoyage terminé : {freed} libérés.").format(freed=human(result["freed"]))
                            if result["freed"] else _t("Rien à nettoyer pour l’instant."))
        return False


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
