#!/usr/bin/python3
"""Bureau de Winlux (#799), sans xfdesktop.

Une fenêtre « bureau » par écran : le fond d'écran (étiré pour remplir,
sans déformation), et sur l'écran principal les icônes.

- Icônes système : Corbeille (vide ou pleine) par défaut ; Ce PC, dossier
  personnel et lecteurs amovibles quand ils sont activés dans Paramètres.
- Fichiers, dossiers et raccourcis du dossier Bureau du compte (son nom suit
  la langue : xdg-user-dirs) ; lanceurs .desktop avec leur nom et leur icône,
  raccourcis .lnk par leur lanceur généré (winlux-applications), aperçu des
  images ; un fichier ajouté apparaît aussitôt.
- Clic : sélection ; Ctrl, Maj et rectangle de sélection ; double-clic ou
  Entrée : ouvrir (dossiers et Corbeille dans l'Explorateur, le reste par
  winlux-open) ; Suppr : Corbeille ; F2 : renommer ; F5 : actualiser ;
  Ctrl+A, Ctrl+C, Ctrl+X, Ctrl+V ; flèches.
- Clic droit sur le fond : le menu du Bureau de Winlux (winlux-run
  desktop-menu, même source que Windows + F10) ; sur une icône : Ouvrir,
  Ouvrir avec, Couper, Copier, Renommer, Supprimer, Propriétés, et selon le
  cas Extraire tout, Copier le texte de l'image, Vider la Corbeille.
- Glisser-déposer : déplacer les icônes sur la grille, déposer des fichiers
  venus d'ailleurs, emporter des icônes vers une autre application.
- Places gardées par compte (~/.config/winlux/desktop.json).

Réglages lus : ~/.config/winlux/desktop.json (icônes système, places) et
wallpaper.json (fond par écran) ; à défaut, la dernière configuration
d'xfdesktop est reprise une fois, telle quelle.

  winlux-desktop-shell             lance le bureau
  winlux-desktop-shell --arrange   range les icônes (bureau en cours)
"""
import hashlib
import json
import math
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import sys
import time
from urllib.parse import quote, unquote, urlparse
import xml.etree.ElementTree as ET

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
gi.require_version("GdkPixbuf", "2.0")
gi.require_version("Pango", "1.0")
gi.require_version("PangoCairo", "1.0")
from gi.repository import GLib, Gdk, GdkPixbuf, Gio, Gtk, Pango, PangoCairo  # noqa: E402

HOME = Path(os.environ.get("HOME") or Path.home())
CONFIG = Path(os.environ.get("XDG_CONFIG_HOME") or HOME / ".config")
CACHE = Path(os.environ.get("XDG_CACHE_HOME") or HOME / ".cache")
DATA = Path(os.environ.get("XDG_DATA_HOME") or HOME / ".local/share")
STORE = CONFIG / "winlux/desktop.json"
WALLPAPERS = CONFIG / "winlux/wallpaper.json"
XFCE_DESKTOP = CONFIG / "xfce4/xfconf/xfce-perchannel-xml/xfce4-desktop.xml"
TRASH = DATA / "Trash"
SHARE = Path(os.environ.get("WINLUX_SHARE", "/usr/share/winlux"))

ICON = 50            # taille des icônes (celle de l'ancien bureau)
CELL = (100, 112)    # case de la grille : largeur, hauteur
MARGIN = 10          # marge de la grille dans la zone de travail
SYSTEM_DEFAULTS = {"trash": True, "filesystem": False, "home": False, "removable": False}
IMAGE_TYPES = {".png", ".jpg", ".jpeg", ".gif", ".bmp", ".webp", ".svg", ".tif", ".tiff", ".ico"}
SANDBOX_TYPES = {".exe", ".msi"}
ARCHIVES = (".zip", ".7z", ".rar", ".tar", ".tgz", ".gz", ".bz2", ".xz", ".tbz2", ".txz", ".cab", ".iso")
THUMB_MAX = 40 * 1024 * 1024
LAUNCHER_MAX = 1024 * 1024    # un lanceur plus gros n'est pas lu
THUMB_PIXELS = 50_000_000   # au-delà, pas d'aperçu (mémoire au décodage)


# ── Langue ──────────────────────────────────────────────────────────────────

def interface_language():
    code = os.environ.get("WINLUX_LANG", "")
    if not code:
        try:
            for line in Path("/etc/winlux/locale.conf").read_text(encoding="utf-8").splitlines():
                if line.startswith("LANG="):
                    code = line[5:].strip()
        except OSError:
            pass
    code = (code or os.environ.get("LANG", "fr"))[:2].lower()
    return code if code in ("fr", "en", "es", "de") else ("en" if code.isalpha() and code not in ("c", "po") else "fr")


LANG = interface_language()
TEXTS = {
    "Corbeille": ("Recycle Bin", "Papelera de reciclaje", "Papierkorb"),
    "Ce PC": ("This PC", "Este equipo", "Dieser PC"),
    "Dossier personnel": ("Home folder", "Carpeta personal", "Persönlicher Ordner"),
    "Ouvrir": ("Open", "Abrir", "Öffnen"),
    "Ouvrir avec…": ("Open with…", "Abrir con…", "Öffnen mit…"),
    "Couper": ("Cut", "Cortar", "Ausschneiden"),
    "Copier": ("Copy", "Copiar", "Kopieren"),
    "Renommer": ("Rename", "Cambiar nombre", "Umbenennen"),
    "Supprimer": ("Delete", "Eliminar", "Löschen"),
    "Propriétés": ("Properties", "Propiedades", "Eigenschaften"),
    "Extraire tout…": ("Extract all…", "Extraer todo…", "Alle extrahieren…"),
    "Ouvrir dans un bac à sable": ("Open in a sandbox", "Abrir en un espacio aislado", "In einer Sandbox öffnen"),
    "Copier le texte de l’image": ("Copy text from image", "Copiar el texto de la imagen", "Text aus Bild kopieren"),
    "Renommer plusieurs fichiers…": ("Rename several files…", "Cambiar el nombre de varios archivos…",
                                     "Mehrere Dateien umbenennen…"),
    "Vider la Corbeille": ("Empty Recycle Bin", "Vaciar la Papelera de reciclaje", "Papierkorb leeren"),
    "Retirer du Bureau": ("Remove from desktop", "Quitar del escritorio", "Vom Desktop entfernen"),
    "Éjecter": ("Eject", "Expulsar", "Auswerfen"),
    "Nouveau nom :": ("New name:", "Nuevo nombre:", "Neuer Name:"),
    "Annuler": ("Cancel", "Cancelar", "Abbrechen"),
    "Fermer": ("Close", "Cerrar", "Schließen"),
    "Ce nom est déjà pris sur le Bureau.": ("This name is already used on the desktop.",
                                            "Este nombre ya existe en el escritorio.",
                                            "Dieser Name ist auf dem Desktop schon vergeben."),
    "Un nom de fichier ne peut contenir ni « / » ni rester vide.": (
        "A file name can't contain « / » or be empty.", "Un nombre de archivo no puede contener « / » ni estar vacío.",
        "Ein Dateiname darf kein « / » enthalten und nicht leer sein."),
    "Supprimer définitivement {count} élément(s) ?": ("Permanently delete {count} item(s)?",
                                                     "¿Eliminar definitivamente {count} elemento(s)?",
                                                     "{count} Element(e) endgültig löschen?"),
    "Vider la Corbeille ? {count} élément(s) seront supprimés définitivement.": (
        "Empty the Recycle Bin? {count} item(s) will be permanently deleted.",
        "¿Vaciar la Papelera de reciclaje? Se eliminarán definitivamente {count} elemento(s).",
        "Papierkorb leeren? {count} Element(e) werden endgültig gelöscht."),
    "Ce raccourci n’est pas encore approuvé": ("This shortcut isn't approved yet",
                                               "Este acceso directo aún no está aprobado",
                                               "Diese Verknüpfung ist noch nicht freigegeben"),
    "« {name} » ({file}) lance : {command}\nNe l’ouvrez que si vous savez d’où il vient.": (
        "“{name}” ({file}) runs: {command}\nOnly open it if you know where it comes from.",
        "«{name}» ({file}) ejecuta: {command}\nÁbralo solo si sabe de dónde viene.",
        "„{name}“ ({file}) startet: {command}\nÖffnen Sie sie nur, wenn Sie wissen, woher sie stammt."),
    "(commande coupée, {count} caractères au total)": ("(command cut, {count} characters in all)",
                                                        "(orden cortada, {count} caracteres en total)",
                                                        "(Befehl gekürzt, insgesamt {count} Zeichen)"),
    "Ce raccourci est illisible.": ("This shortcut can't be read.", "No se puede leer este acceso directo.",
                                    "Diese Verknüpfung ist nicht lesbar."),
    "Approuver et ouvrir": ("Approve and open", "Aprobar y abrir", "Freigeben und öffnen"),
    "Type": ("Type", "Tipo", "Typ"),
    "Emplacement": ("Location", "Ubicación", "Ort"),
    "Taille": ("Size", "Tamaño", "Größe"),
    "Modifié le": ("Modified", "Modificado", "Geändert am"),
    "Contenu": ("Contents", "Contenido", "Inhalt"),
    "{count} élément(s)": ("{count} item(s)", "{count} elemento(s)", "{count} Element(e)"),
    "Dossier": ("Folder", "Carpeta", "Ordner"),
    "Raccourci": ("Shortcut", "Acceso directo", "Verknüpfung"),
    "Impossible de déplacer « {name} » dans la Corbeille.": (
        "Couldn't move « {name} » to the Recycle Bin.", "No se pudo mover « {name} » a la Papelera de reciclaje.",
        "« {name} » konnte nicht in den Papierkorb verschoben werden."),
}
COLUMN = {"en": 0, "es": 1, "de": 2}


def _t(text, **values):
    row = TEXTS.get(text)
    result = row[COLUMN[LANG]] if row and LANG in COLUMN else text
    return result.format(**values) if values else result


# ── Réglages ────────────────────────────────────────────────────────────────

def read_json(path):
    try:
        data = json.loads(Path(path).read_text(encoding="utf-8"))
        return data if isinstance(data, dict) else {}
    except (OSError, ValueError):
        return {}


def write_json(path, data):
    path = Path(path)
    try:
        path.parent.mkdir(parents=True, exist_ok=True)
        temporary = path.with_name(path.name + f".{os.getpid()}")
        temporary.write_text(json.dumps(data, ensure_ascii=False, indent=1), encoding="utf-8")
        temporary.replace(path)
    except OSError as error:
        print("bureau : écriture impossible", path, error, file=sys.stderr)


def xfce_desktop_values():
    """Dernière configuration d'xfdesktop (reprise une seule fois)."""
    values = {}
    try:
        root = ET.parse(XFCE_DESKTOP).getroot()
    except (OSError, ET.ParseError):
        return values

    def walk(node, prefix):
        for child in node.findall("property"):
            name = f"{prefix}/{child.get('name')}"
            if child.get("value") is not None:
                values[name] = child.get("value")
            walk(child, name)
    walk(root, "")
    return values


def system_icons():
    """Icônes système voulues : desktop.json, sinon xfdesktop, sinon la Corbeille seule."""
    stored = read_json(STORE).get("icons", {})
    legacy = xfce_desktop_values()
    shown = {}
    for key, default in SYSTEM_DEFAULTS.items():
        if isinstance(stored.get(key), bool):
            shown[key] = stored[key]
        elif f"/desktop-icons/file-icons/show-{key}" in legacy:
            shown[key] = legacy[f"/desktop-icons/file-icons/show-{key}"] == "true"
        else:
            shown[key] = default
    return shown


def release_memory():
    """Rend au système la mémoire du décodage d'une grande image : sans cela,
    malloc la garde et le bureau reste plus gros après chaque fond 4K."""
    try:
        import ctypes
        ctypes.CDLL("libc.so.6").malloc_trim(0)
    except (OSError, AttributeError):
        pass


def default_wallpaper(height):
    base = SHARE / "wallpapers/winlux-prisme-aurore"
    for limit, suffix in ((1800, "-3840x2160.png"), (1260, "-2560x1440.png"), (0, ".png")):
        if height >= limit and Path(f"{base}{suffix}").is_file():
            return str(Path(f"{base}{suffix}"))
    for candidate in (SHARE / "wallpapers/winlux-prisme-nuit.png", SHARE / "wallpaper.bmp"):
        if candidate.is_file():
            return str(candidate)
    return None


WALLPAPER_FITS = ("fill", "fit", "stretch", "tile", "center")
BACKDROP = 0x14121FFF  # fond sous une image qui ne couvre pas l'écran


def wallpaper_fit():
    """Ajustement du fond (#1292) : clé « fit » de wallpaper.json, « fill » sinon."""
    fit = read_json(WALLPAPERS).get("fit")
    return fit if fit in WALLPAPER_FITS else "fill"


def fit_geometry(fit, source_width, source_height, width, height):
    """Taille (dw, dh) de l'image décodée et position (x, y) de son coin dans
    un écran width × height. Pour « tile », la première tuile en (0, 0)."""
    if fit in ("tile", "center") and source_width * source_height > 50_000_000:
        fit = "fit"  # une image géante n'est pas décodée à sa taille
    if fit == "stretch":
        return width, height, 0, 0
    if fit in ("tile", "center"):
        dw, dh = source_width, source_height
    elif fit == "fit":
        ratio = min(width / source_width, height / source_height)
        dw = max(1, min(width, round(source_width * ratio)))
        dh = max(1, min(height, round(source_height * ratio)))
    else:
        ratio = max(width / source_width, height / source_height)
        dw = max(1, math.ceil(source_width * ratio))
        dh = max(1, math.ceil(source_height * ratio))
    if fit == "tile":
        return dw, dh, 0, 0
    return dw, dh, (width - dw) // 2, (height - dh) // 2


def wallpaper_color():
    """Couleur unie du fond (#1293) : « color » de wallpaper.json, (r, g, b)
    entre 0 et 1, ou None quand le fond est une image."""
    value = read_json(WALLPAPERS).get("color")
    if isinstance(value, str) and re.fullmatch(r"#[0-9a-fA-F]{6}", value):
        return tuple(int(value[i:i + 2], 16) / 255 for i in (1, 3, 5))
    return None


def wallpaper_for(output, height):
    """Fond d'un écran : wallpaper.json (par sortie, puis commun), xfdesktop, défaut."""
    stored = read_json(WALLPAPERS)
    outputs = stored.get("outputs", {}) if isinstance(stored.get("outputs"), dict) else {}
    for candidate in (outputs.get(output), stored.get("default")):
        if isinstance(candidate, str) and Path(candidate).is_file():
            return candidate
    legacy = xfce_desktop_values()
    for key in (f"/backdrop/screen0/monitor{output}/workspace0/last-image",):
        if Path(legacy.get(key, "")).is_file():
            return legacy[key]
    for key, value in sorted(legacy.items()):
        if key.endswith("/workspace0/last-image") and Path(value).is_file():
            return value
    return default_wallpaper(height)


def desktop_folder():
    try:
        for line in (CONFIG / "user-dirs.dirs").read_text(encoding="utf-8").splitlines():
            if line.startswith("XDG_DESKTOP_DIR="):
                value = line.split("=", 1)[1].strip().strip('"').replace("$HOME", str(HOME))
                if value and Path(value) != HOME:
                    return Path(value)
    except OSError:
        pass
    for name in ("Bureau", "Desktop", "Escritorio", "Schreibtisch"):
        if (HOME / name).is_dir():
            return HOME / name
    return HOME / {"en": "Desktop", "es": "Escritorio", "de": "Schreibtisch"}.get(LANG, "Bureau")


# ── Éléments du bureau ──────────────────────────────────────────────────────

class Entry:
    """Une icône : fichier du Bureau ou icône système."""

    def __init__(self, key, label, path=None, kind="file", icon_names=(), gfile=None, mount=None):
        self.key, self.label, self.path, self.kind = key, label, path, kind
        self.icon_names = list(icon_names)
        self.gfile = gfile
        self.mount = mount
        self.pixbuf = None
        self.preview = False
        self.cell = None
        self.exec_line = None
        self.desktop = None

    @property
    def uri(self):
        if self.path is not None:
            return Gio.File.new_for_path(str(self.path)).get_uri()
        if self.kind == "trash":
            return "trash:///"
        if self.gfile is not None:
            return self.gfile.get_uri()
        return None


def trash_count():
    try:
        info = Gio.File.new_for_uri("trash:///").query_info("trash::item-count", Gio.FileQueryInfoFlags.NONE, None)
        return info.get_attribute_uint32("trash::item-count")
    except GLib.Error:
        try:
            return sum(1 for _ in (TRASH / "files").iterdir())
        except OSError:
            return 0


def hidden_names(folder):
    try:
        return {line.strip() for line in (folder / ".hidden").read_text(encoding="utf-8").splitlines() if line.strip()}
    except (OSError, UnicodeDecodeError):
        return set()


def thumbnail_path(uri, size="normal"):
    return CACHE / "thumbnails" / size / (hashlib.md5(uri.encode()).hexdigest() + ".png")


def image_thumbnail(path):
    """Aperçu d'une image, avec le cache partagé ~/.cache/thumbnails (spécification freedesktop)."""
    try:
        stat = path.stat()
    except OSError:
        return None
    if stat.st_size > THUMB_MAX:
        return None
    # Le poids du fichier ne dit pas la taille une fois décodé : les
    # dimensions sont lues d'abord, et une image trop grande n'a pas d'aperçu.
    _format, width, height = GdkPixbuf.Pixbuf.get_file_info(str(path))
    if not width or not height or width * height > THUMB_PIXELS:
        return None
    uri = Gio.File.new_for_path(str(path)).get_uri()
    cached = thumbnail_path(uri)
    try:
        pixbuf = GdkPixbuf.Pixbuf.new_from_file(str(cached))
        if pixbuf.get_option("tEXt::Thumb::MTime") == str(int(stat.st_mtime)):
            return pixbuf
    except GLib.Error:
        pass
    try:
        pixbuf = GdkPixbuf.Pixbuf.new_from_file_at_scale(str(path), 128, 128, True)
        pixbuf = pixbuf.apply_embedded_orientation() or pixbuf
    except GLib.Error:
        return None
    try:
        cached.parent.mkdir(parents=True, exist_ok=True)
        os.chmod(cached.parent, 0o700)
        temporary = cached.with_name(cached.name + f".{os.getpid()}.png")
        pixbuf.savev(str(temporary), "png", ["tEXt::Thumb::URI", "tEXt::Thumb::MTime"], [uri, str(int(stat.st_mtime))])
        os.chmod(temporary, 0o600)
        temporary.replace(cached)
    except (GLib.Error, OSError):
        pass
    return pixbuf


def program_icon(path):
    """Icône d'un .exe posé sur le Bureau : celle du programme, extraite par
    winlux-applications thumbnail (le vignetteur livré), gardée dans le cache
    partagé ~/.cache/thumbnails. Elle venait de tumbler sous XFCE (#799)."""
    try:
        stat = path.stat()
    except OSError:
        return None
    if stat.st_size > 512 * 1024 * 1024:
        return None
    uri = Gio.File.new_for_path(str(path)).get_uri()
    cached = thumbnail_path(uri)
    try:
        pixbuf = GdkPixbuf.Pixbuf.new_from_file(str(cached))
        if pixbuf.get_option("tEXt::Thumb::MTime") == str(int(stat.st_mtime)):
            return pixbuf
    except GLib.Error:
        pass
    program = shutil.which("winlux-applications")
    if program is None:
        return None
    try:
        cached.parent.mkdir(parents=True, exist_ok=True)
        os.chmod(cached.parent, 0o700)
        temporary = cached.with_name(cached.name + f".{os.getpid()}.png")
        subprocess.run([program, "thumbnail", str(path), str(temporary), "128"], stdin=subprocess.DEVNULL,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=10, check=True)
        pixbuf = GdkPixbuf.Pixbuf.new_from_file(str(temporary))
        pixbuf.savev(str(temporary), "png", ["tEXt::Thumb::URI", "tEXt::Thumb::MTime"], [uri, str(int(stat.st_mtime))])
        os.chmod(temporary, 0o600)
        temporary.replace(cached)
        return pixbuf
    except (GLib.Error, OSError, subprocess.SubprocessError):
        try:
            temporary.unlink()
        except (OSError, UnboundLocalError):
            pass
        return None


def load_keyfile(path, data=None):
    keyfile = GLib.KeyFile()
    try:
        if data is None:
            keyfile.load_from_file(str(path), GLib.KeyFileFlags.KEEP_TRANSLATIONS)
        else:
            keyfile.load_from_bytes(GLib.Bytes.new(data), GLib.KeyFileFlags.KEEP_TRANSLATIONS)
    except GLib.Error:
        return None
    return keyfile


def desktop_file_info(path, keyfile=None):
    """(nom, icône, Exec) d'un lanceur .desktop, dans la langue de l'interface."""
    keyfile = keyfile or load_keyfile(path)
    if keyfile is None:
        return None
    group = "Desktop Entry"

    def get(key, localized=False):
        try:
            if localized:
                return keyfile.get_locale_string(group, key, LANG)
            return keyfile.get_string(group, key)
        except GLib.Error:
            return None
    kind = get("Type") or "Application"
    target = get("URL") if kind == "Link" else get("Exec")
    return get("Name", True) or path.stem, get("Icon"), kind, target


TRUST_SUM = "metadata::xfce-exe-checksum"   # nom gardé : déjà posé par le menu Démarrer et winlux-trust-shortcuts


def content_sum(path):
    try:
        return hashlib.sha256(Path(path).read_bytes()).hexdigest()
    except OSError:
        return None


def trusted(path, checksum=None):
    """Lanceur approuvé : exécutable, marqué, et inchangé depuis l'approbation
    (somme SHA-256 du contenu posée avec la marque ; checksum = somme du
    contenu qui sera lancé)."""
    if not os.access(path, os.X_OK):
        return False
    try:
        info = Gio.File.new_for_path(str(path)).query_info(f"metadata::trusted,{TRUST_SUM}", Gio.FileQueryInfoFlags.NONE, None)
    except GLib.Error:
        return False
    if info.get_attribute_string("metadata::trusted") != "true":
        return False
    return info.get_attribute_string(TRUST_SUM) == (checksum or content_sum(path))


def shown_command(command, limit=600):
    """Commande lisible et entière dans la question : caractères de contrôle
    visibles, blancs resserrés, coupure signalée."""
    text = "".join(ch if ch.isprintable() else "\\x%02x" % ord(ch) if ord(ch) < 256 else "\\u%04x" % ord(ch)
                   for ch in " ".join(command.split()))
    if len(text) > limit:
        text = text[:limit] + "… " + _t("(commande coupée, {count} caractères au total)", count=len(text))
    return text


def file_entry(path):
    name = path.name
    entry = Entry("file:" + name, name, path=path)
    if path.is_dir():
        entry.kind = "folder"
        entry.icon_names = ["folder"]
        special = {"Documents": "folder-documents", "Téléchargements": "folder-download", "Downloads": "folder-download",
                   "Images": "folder-pictures", "Pictures": "folder-pictures", "Musique": "folder-music",
                   "Music": "folder-music", "Vidéos": "folder-videos", "Videos": "folder-videos"}
        if path.is_symlink() and path.name in special:
            entry.icon_names.insert(0, special[path.name])
        return entry
    if path.suffix == ".desktop":
        info = desktop_file_info(path)
        if info is not None:
            label, icon, kind, target = info
            entry.label = label
            entry.kind = "launcher"
            entry.desktop = kind
            entry.exec_line = target
            if icon:
                entry.icon_names = [icon]
            entry.icon_names.append("application-x-executable")
            return entry
    try:
        info = Gio.File.new_for_path(str(path)).query_info("standard::icon,standard::content-type",
                                                           Gio.FileQueryInfoFlags.NONE, None)
        icon = info.get_icon()
        if isinstance(icon, Gio.ThemedIcon):
            entry.icon_names = list(icon.get_names())
    except GLib.Error:
        pass
    entry.icon_names.append("text-x-generic")
    return entry


def gather(folder, icons, volume_monitor):
    """Toutes les icônes du bureau, dans l'ordre de Windows : système, puis fichiers."""
    entries = []
    if icons.get("trash"):
        full = trash_count() > 0
        entries.append(Entry("system:trash", _t("Corbeille"), kind="trash",
                             icon_names=["user-trash-full" if full else "user-trash", "user-trash"]))
    if icons.get("filesystem"):
        entries.append(Entry("system:computer", _t("Ce PC"), kind="computer", icon_names=["computer", "drive-harddisk"]))
    if icons.get("home"):
        entries.append(Entry("system:home", _t("Dossier personnel"), path=HOME, kind="folder", icon_names=["user-home", "folder"]))
    if icons.get("removable") and volume_monitor is not None:
        for mount in volume_monitor.get_mounts():
            if mount.is_shadowed():
                continue
            root = mount.get_root()
            icon = mount.get_icon()
            names = list(icon.get_names()) if isinstance(icon, Gio.ThemedIcon) else []
            entries.append(Entry("mount:" + (root.get_uri() or mount.get_name()), mount.get_name(),
                                 path=Path(root.get_path()) if root.get_path() else None, kind="mount",
                                 icon_names=names + ["drive-removable-media"], gfile=root, mount=mount))
    hidden = hidden_names(folder)
    try:
        children = sorted(folder.iterdir(), key=lambda p: p.name.casefold())
    except OSError:
        children = []
    for path in children[:2000]:
        if path.name.startswith(".") or path.name in hidden or path.name.endswith("~"):
            continue
        entries.append(file_entry(path))
    return entries


# ── Ouvrir, renommer, supprimer ─────────────────────────────────────────────

def spawn(argv, cwd=None):
    try:
        subprocess.Popen(argv, cwd=cwd or str(HOME), stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                         stderr=subprocess.DEVNULL, start_new_session=True)
        return True
    except OSError as error:
        print("bureau : lancement impossible", argv, error, file=sys.stderr)
        return False


def program(name, fallback=None):
    path = shutil.which(name)
    return [path] if path else (fallback or [])


def open_in_explorer(path):
    command = program("winlux-shell-app")
    if command:
        return spawn(command + ["explorer", str(path)])
    return spawn(["xdg-open", str(path)])


def open_file(path):
    command = program("winlux-open") or program("xdg-open")
    return spawn(command + [str(path)]) if command else False


def owner(parent):
    """Parent d'une boîte : pas la fenêtre du bureau, sous laquelle openbox
    garderait la boîte sans lui donner le clavier."""
    return None if isinstance(parent, DesktopWindow) else parent


def raised(dialog, title=None):
    """Boîte au centre, au premier plan, avec le clavier."""
    if title and not dialog.get_title():
        dialog.set_title(title)
    dialog.set_position(Gtk.WindowPosition.CENTER_ALWAYS)
    dialog.set_keep_above(True)
    dialog.connect("map", lambda d: d.present_with_time(Gtk.get_current_event_time() or Gdk.CURRENT_TIME))
    return dialog


def message(parent, text, kind=Gtk.MessageType.ERROR):
    dialog = Gtk.MessageDialog(transient_for=owner(parent), modal=True, message_type=kind,
                               buttons=Gtk.ButtonsType.NONE, text=text)
    dialog.add_button(_t("Fermer"), Gtk.ResponseType.CLOSE)
    raised(dialog, text.splitlines()[0][:80])
    dialog.run()
    dialog.destroy()


def confirm(parent, text, secondary=None, action=None, destructive=True):
    dialog = Gtk.MessageDialog(transient_for=owner(parent), modal=True, message_type=Gtk.MessageType.WARNING,
                               buttons=Gtk.ButtonsType.NONE, text=text)
    if secondary:
        dialog.format_secondary_text(secondary)
    dialog.add_button(_t("Annuler"), Gtk.ResponseType.CANCEL)
    button = dialog.add_button(action or _t("Supprimer"), Gtk.ResponseType.OK)
    if destructive:
        button.get_style_context().add_class("destructive-action")
    dialog.set_default_response(Gtk.ResponseType.CANCEL)
    raised(dialog, text.splitlines()[0][:80])
    answer = dialog.run()
    dialog.destroy()
    return answer == Gtk.ResponseType.OK


def human_size(size):
    units = {"fr": ("o", "Ko", "Mo", "Go", "To"), "de": ("B", "KB", "MB", "GB", "TB")}.get(LANG, ("B", "KB", "MB", "GB", "TB"))
    value = float(size)
    for unit in units:
        if value < 1024 or unit == units[-1]:
            text = f"{value:.0f}" if unit == units[0] else f"{value:.1f}"
            return (text.replace(".", ",") if LANG in ("fr", "es", "de") else text) + " " + unit
        value /= 1024
    return str(size)


# ── Fenêtre du bureau ───────────────────────────────────────────────────────

class DesktopWindow(Gtk.Window):
    def __init__(self, shell, monitor, primary):
        super().__init__(type=Gtk.WindowType.TOPLEVEL)
        self.shell, self.monitor, self.primary = shell, monitor, primary
        self.set_wmclass("winlux-desktop", "Winlux-desktop")
        self.set_title("winlux-desktop")
        self.set_type_hint(Gdk.WindowTypeHint.DESKTOP)
        self.set_decorated(False)
        self.set_skip_taskbar_hint(True)
        self.set_skip_pager_hint(True)
        self.set_keep_below(True)
        self.stick()
        self.set_app_paintable(True)
        self.set_can_focus(True)
        area = monitor.get_geometry()
        self.geometry = (area.x, area.y, area.width, area.height)
        self.move(area.x, area.y)
        self.set_default_size(area.width, area.height)
        self.set_size_request(area.width, area.height)
        self.wallpaper = None
        self.wallpaper_path = None
        self.color = None
        self.scaled = None
        self.entries = []
        self.selected = set()
        self.hover = None
        self.anchor = None
        self.band = None
        self.press = None
        self.dragging = False
        self.add_events(Gdk.EventMask.BUTTON_PRESS_MASK | Gdk.EventMask.BUTTON_RELEASE_MASK
                        | Gdk.EventMask.POINTER_MOTION_MASK | Gdk.EventMask.KEY_PRESS_MASK
                        | Gdk.EventMask.LEAVE_NOTIFY_MASK)
        self.connect("draw", self.on_draw)
        self.connect("button-press-event", self.on_press)
        self.connect("button-release-event", self.on_release)
        self.connect("motion-notify-event", self.on_motion)
        self.connect("leave-notify-event", self.on_leave)
        self.connect("key-press-event", self.on_key)
        targets = [Gtk.TargetEntry.new("text/uri-list", 0, 0)]
        self.drag_dest_set(Gtk.DestDefaults.ALL, targets, Gdk.DragAction.COPY | Gdk.DragAction.MOVE | Gdk.DragAction.LINK)
        self.connect("drag-data-received", self.on_drop)
        self.connect("drag-data-get", self.on_drag_get)
        self.connect("drag-motion", self.on_drag_motion)
        self.load_wallpaper()

    # Fond d'écran ─────────────────────────────────────────────────────────
    def output_name(self):
        return self.monitor.get_model() or ""

    def load_wallpaper(self):
        """Note le fond à dessiner ; il est décodé au premier dessin (zoomed)."""
        _x, _y, width, height = self.geometry
        path = wallpaper_for(self.shell.output_names.get(self.monitor, self.output_name()), height)
        fit = wallpaper_fit()
        color = wallpaper_color()
        try:
            key = (path, os.stat(path).st_mtime_ns, fit, color) if path else (None, 0, fit, color)
        except OSError:
            key = (path, 0, fit, color)
        if key == self.wallpaper_path:
            return
        self.wallpaper_path = key
        self.wallpaper = path
        self.fit = fit
        self.color = color
        self.scaled = None
        self.queue_draw()

    def zoomed(self, width, height):
        """Fond à la taille de l'écran, selon l'ajustement choisi (#1292) :
        « fill » remplit sans déformer et coupe au milieu, « fit » montre tout
        avec des bandes, « stretch » déforme, « tile » répète, « center » pose
        l'image à sa taille.

        L'image est décodée directement à sa taille d'affichage (un JPEG l'est
        par le décodeur lui-même, bien plus vite) et seule la copie à la
        taille de l'écran reste en mémoire : une image 4K gardée entière
        coûtait 25 à 33 Mo par écran, à chaque fond du diaporama (#1298)."""
        if self.wallpaper is None:
            return None
        if self.scaled is not None and self.scaled[0] == (width, height):
            return self.scaled[1]
        screen = None
        fit = getattr(self, "fit", "fill")
        try:
            _format, source_width, source_height = GdkPixbuf.Pixbuf.get_file_info(self.wallpaper)
            if _format is None or not source_width or not source_height:
                raise GLib.Error("format inconnu")
            dw, dh, x, y = fit_geometry(fit, source_width, source_height, width, height)
            if fit in ("tile", "center") and (dw, dh) != (source_width, source_height):
                fit = "fit"  # image géante : montrée entière (fit_geometry)
            if (dw, dh) == (source_width, source_height):
                image = GdkPixbuf.Pixbuf.new_from_file(self.wallpaper)
            else:
                image = GdkPixbuf.Pixbuf.new_from_file_at_scale(self.wallpaper, dw, dh, False)
            dw, dh = image.get_width(), image.get_height()
            if fit in ("fill", "stretch") and x <= 0 and y <= 0 and dw >= width - x and dh >= height - y:
                screen = image.new_subpixbuf(-x, -y, width, height).copy()
            else:
                screen = GdkPixbuf.Pixbuf.new(GdkPixbuf.Colorspace.RGB, False, 8, width, height)
                screen.fill(BACKDROP)
                if fit == "tile":
                    # Une rangée, puis la rangée recopiée vers le bas : au plus
                    # quelques milliers de copies, même pour une toute petite image.
                    for column in range(0, width, dw):
                        image.composite(screen, column, 0, min(dw, width - column), min(dh, height),
                                        column, 0, 1, 1, GdkPixbuf.InterpType.NEAREST, 255)
                    for row in range(dh, height, dh):
                        screen.copy_area(0, 0, width, min(dh, height - row), screen, 0, row)
                else:
                    left, top = max(0, x), max(0, y)
                    right, bottom = min(width, x + dw), min(height, y + dh)
                    if right > left and bottom > top:
                        image.composite(screen, left, top, right - left, bottom - top,
                                        x, y, 1, 1, GdkPixbuf.InterpType.NEAREST, 255)
            del image
            release_memory()
        except GLib.Error as error:
            print("bureau : fond illisible", self.wallpaper, error, file=sys.stderr)
        # Un fond illisible n'est pas redécodé à chaque dessin.
        self.scaled = ((width, height), screen)
        return screen

    # Grille ────────────────────────────────────────────────────────────────
    def work_area(self):
        x, y, width, height = self.geometry
        wx, wy, ww, wh = self.shell.workarea or (x, y, width, height)
        left, top = max(x, wx), max(y, wy)
        right, bottom = min(x + width, wx + ww), min(y + height, wy + wh)
        if right - left < CELL[0] or bottom - top < CELL[1]:
            return 0, 0, width, height
        return left - x, top - y, right - left, bottom - top

    def grid_size(self):
        _x, _y, width, height = self.work_area()
        return max(1, (width - 2 * MARGIN) // CELL[0]), max(1, (height - 2 * MARGIN) // CELL[1])

    def cell_rect(self, cell):
        x, y, _w, _h = self.work_area()
        column, row = cell
        return x + MARGIN + column * CELL[0], y + MARGIN + row * CELL[1], CELL[0], CELL[1]

    def cell_at(self, px, py):
        x, y, _w, _h = self.work_area()
        columns, rows = self.grid_size()
        column = int((px - x - MARGIN) // CELL[0])
        row = int((py - y - MARGIN) // CELL[1])
        return min(max(column, 0), columns - 1), min(max(row, 0), rows - 1)

    def place(self, entries, positions):
        """Une case par icône : la place gardée si elle est libre, sinon la
        première case libre, colonne après colonne, comme Windows."""
        columns, rows = self.grid_size()
        taken = {}
        waiting = []
        for entry in entries:
            cell = positions.get(entry.key)
            if (isinstance(cell, list) and len(cell) == 2 and all(isinstance(v, int) for v in cell)
                    and 0 <= cell[0] < columns and 0 <= cell[1] < rows and tuple(cell) not in taken):
                entry.cell = tuple(cell)
                taken[entry.cell] = entry
            else:
                waiting.append(entry)
        free = ((column, row) for column in range(columns) for row in range(rows) if (column, row) not in taken)
        for entry in waiting:
            entry.cell = next(free, (columns - 1, rows - 1))
            taken[entry.cell] = entry
        self.entries = entries

    def entry_at(self, px, py):
        for entry in self.entries:
            x, y, width, height = self.item_rect(entry)
            if x <= px < x + width and y <= py < y + height:
                return entry
        return None

    def item_rect(self, entry):
        x, y, width, height = self.cell_rect(entry.cell)
        return x + 4, y + 2, width - 8, height - 4

    # Peinture ──────────────────────────────────────────────────────────────
    def icon_for(self, entry):
        if entry.pixbuf is not None:
            return entry.pixbuf
        scale = self.get_scale_factor()
        size = ICON * scale
        pixbuf = None
        if entry.kind == "file" and entry.path is not None and entry.path.suffix.lower() in IMAGE_TYPES:
            thumb = image_thumbnail(entry.path)
            if thumb is not None:
                entry.preview = True
                # Aperçu aussi large que la case, à la hauteur d'une icône.
                ratio = min((CELL[0] - 14) * scale / thumb.get_width(), size / thumb.get_height(), 1.0 * scale)
                pixbuf = thumb.scale_simple(max(1, int(thumb.get_width() * ratio)),
                                            max(1, int(thumb.get_height() * ratio)), GdkPixbuf.InterpType.BILINEAR)
        if pixbuf is None and entry.kind == "file" and entry.path is not None and entry.path.suffix.lower() == ".exe":
            icon = program_icon(entry.path)
            if icon is not None:
                pixbuf = icon.scale_simple(size, size, GdkPixbuf.InterpType.BILINEAR)
        theme = Gtk.IconTheme.get_default()
        for name in entry.icon_names if pixbuf is None else ():
            try:
                if name.startswith("/"):
                    pixbuf = GdkPixbuf.Pixbuf.new_from_file_at_scale(name, size, size, True)
                else:
                    pixbuf = theme.load_icon(name, size, Gtk.IconLookupFlags.FORCE_SIZE)
            except GLib.Error:
                pixbuf = None
            if pixbuf is not None:
                break
        if pixbuf is None:
            try:
                pixbuf = theme.load_icon("text-x-generic", size, Gtk.IconLookupFlags.FORCE_SIZE)
            except GLib.Error:
                pixbuf = None
        entry.pixbuf = pixbuf
        return pixbuf

    def on_draw(self, _widget, cr):
        width, height = self.get_allocated_width(), self.get_allocated_height()
        # Couleur unie (#1293) : l'image n'est alors ni décodée ni gardée.
        color = getattr(self, "color", None)
        background = None if color else self.zoomed(width * self.get_scale_factor(), height * self.get_scale_factor())
        if color:
            cr.set_source_rgb(*color)
            cr.paint()
        elif background is not None:
            cr.save()
            cr.scale(1 / self.get_scale_factor(), 1 / self.get_scale_factor())
            Gdk.cairo_set_source_pixbuf(cr, background, 0, 0)
            cr.paint()
            cr.restore()
        else:
            cr.set_source_rgb(0.08, 0.07, 0.12)
            cr.paint()
        if not self.primary:
            return False
        accent = self.shell.accent
        for entry in self.entries:
            x, y, w, h = self.item_rect(entry)
            chosen = entry.key in self.selected
            if chosen or entry is self.hover:
                rounded(cr, x, y, w, h, 4)
                alpha = 0.38 if chosen else 0.18
                cr.set_source_rgba(accent[0], accent[1], accent[2], alpha) if chosen else cr.set_source_rgba(1, 1, 1, alpha)
                cr.fill_preserve()
                cr.set_source_rgba(1, 1, 1, 0.35 if chosen else 0.0)
                cr.set_line_width(1)
                cr.stroke()
            pixbuf = self.icon_for(entry)
            if pixbuf is not None:
                scale = self.get_scale_factor()
                pw, ph = pixbuf.get_width() / scale, pixbuf.get_height() / scale
                cr.save()
                cr.translate(x + (w - pw) / 2, y + 4 + (ICON - ph) / 2)
                cr.scale(1 / scale, 1 / scale)
                Gdk.cairo_set_source_pixbuf(cr, pixbuf, 0, 0)
                cr.paint()
                cr.restore()
            layout = self.create_pango_layout(entry.label)
            layout.set_width((w - 6) * Pango.SCALE)
            layout.set_alignment(Pango.Alignment.CENTER)
            layout.set_wrap(Pango.WrapMode.WORD_CHAR)
            layout.set_ellipsize(Pango.EllipsizeMode.END)
            layout.set_height(-1 if chosen else -2)  # deux lignes, tout le nom quand l'icône est choisie
            layout.set_font_description(Pango.FontDescription.from_string("Sans 10"))
            tx, ty = x + 3, y + ICON + 8
            cr.set_source_rgba(0, 0, 0, 0.75)
            for dx, dy in ((1, 1), (0, 1), (1, 0)):
                cr.move_to(tx + dx, ty + dy)
                PangoCairo.show_layout(cr, layout)
            cr.set_source_rgb(1, 1, 1)
            cr.move_to(tx, ty)
            PangoCairo.show_layout(cr, layout)
        if self.band is not None:
            x0, y0, x1, y1 = self.band
            cr.rectangle(min(x0, x1), min(y0, y1), abs(x1 - x0), abs(y1 - y0))
            cr.set_source_rgba(accent[0], accent[1], accent[2], 0.25)
            cr.fill_preserve()
            cr.set_source_rgba(accent[0], accent[1], accent[2], 0.9)
            cr.set_line_width(1)
            cr.stroke()
        return False

    # Souris ────────────────────────────────────────────────────────────────
    def on_press(self, _widget, event):
        if event.type != Gdk.EventType.BUTTON_PRESS:
            if event.type == Gdk.EventType._2BUTTON_PRESS and event.button == 1 and self.primary:
                entry = self.entry_at(event.x, event.y)
                # Pas de glisser après un double-clic, et l'ouverture (qui peut
                # poser une question) hors du traitement du clic.
                self.press = None
                if entry is not None:
                    GLib.idle_add(lambda: self.shell.open_entries([entry]) and False)
            return True
        self.present_focus(event.time)
        if not self.primary:
            if event.button == 3:
                self.shell.background_menu(self, event)
            return True
        entry = self.entry_at(event.x, event.y)
        control = event.state & Gdk.ModifierType.CONTROL_MASK
        shift = event.state & Gdk.ModifierType.SHIFT_MASK
        if event.button == 1:
            if entry is None:
                if not (control or shift):
                    self.selected.clear()
                self.band = (event.x, event.y, event.x, event.y)
                self.band_base = set(self.selected)
            elif shift and self.anchor is not None:
                self.select_range(self.anchor, entry, add=control)
            elif control:
                self.selected.symmetric_difference_update({entry.key})
                self.anchor = entry.key
            else:
                if entry.key not in self.selected:
                    self.selected = {entry.key}
                self.anchor = entry.key
                self.press = (event.x, event.y, entry, event)
            self.queue_draw()
        elif event.button == 3:
            if entry is None:
                self.selected.clear()
                self.queue_draw()
                self.shell.background_menu(self, event)
            else:
                if entry.key not in self.selected:
                    self.selected = {entry.key}
                    self.anchor = entry.key
                self.queue_draw()
                self.shell.item_menu(self, event, self.selection())
        return True

    def present_focus(self, stamp):
        """Clic sur le bureau : il prend le clavier (F2, Suppr, Ctrl+C…). Le
        gestionnaire de fenêtres ne donne pas toujours le clavier à une fenêtre
        « bureau » : il est pris directement, au moment du clic."""
        window = self.get_window()
        if window is None:
            return
        window.focus(stamp)
        try:
            from Xlib import X
            connection = self.shell.xlib()
            connection.set_input_focus(window.get_xid(), X.RevertToParent, stamp)
            connection.flush()
        except Exception:
            pass

    def on_release(self, _widget, event):
        if event.button == 1:
            if self.press is not None and not self.dragging:
                _x, _y, entry, _event = self.press
                control = event.state & (Gdk.ModifierType.CONTROL_MASK | Gdk.ModifierType.SHIFT_MASK)
                if not control:
                    self.selected = {entry.key}
                    self.queue_draw()
            self.press = None
            self.dragging = False
            if self.band is not None:
                self.band = None
                self.queue_draw()
        return True

    def on_motion(self, _widget, event):
        if not self.primary:
            return False
        if self.band is not None:
            x0, y0, _x1, _y1 = self.band
            self.band = (x0, y0, event.x, event.y)
            left, right = sorted((x0, event.x))
            top, bottom = sorted((y0, event.y))
            hit = set()
            for entry in self.entries:
                x, y, w, h = self.item_rect(entry)
                if x < right and x + w > left and y < bottom and y + h > top:
                    hit.add(entry.key)
            self.selected = self.band_base | hit
            self.queue_draw()
            return True
        if self.press is not None and not self.dragging:
            x0, y0, _entry, press_event = self.press
            if self.drag_check_threshold(int(x0), int(y0), int(event.x), int(event.y)):
                self.dragging = True
                self.drag_origin = (x0, y0)
                targets = Gtk.TargetList.new([Gtk.TargetEntry.new("text/uri-list", 0, 0)])
                self.drag_begin_with_coordinates(targets, Gdk.DragAction.MOVE | Gdk.DragAction.COPY | Gdk.DragAction.LINK,
                                                 1, event, int(x0), int(y0))
            return True
        entry = self.entry_at(event.x, event.y)
        if entry is not self.hover:
            self.hover = entry
            self.queue_draw()
        return False

    def on_leave(self, *_args):
        if self.hover is not None:
            self.hover = None
            self.queue_draw()
        return False

    def select_range(self, anchor_key, entry, add=False):
        order = sorted(self.entries, key=lambda item: (item.cell[0], item.cell[1]))
        keys = [item.key for item in order]
        if anchor_key not in keys:
            self.selected = {entry.key}
            return
        a, b = sorted((keys.index(anchor_key), keys.index(entry.key)))
        chosen = set(keys[a:b + 1])
        self.selected = (self.selected | chosen) if add else chosen

    def selection(self):
        return [entry for entry in self.entries if entry.key in self.selected]

    # Glisser-déposer ───────────────────────────────────────────────────────
    def on_drag_get(self, _widget, _context, data, _info, _time):
        uris = [entry.uri for entry in self.selection() if entry.uri]
        data.set_uris(uris)

    def on_drag_motion(self, _widget, context, x, y, stamp):
        return False

    def on_drop(self, _widget, context, x, y, data, _info, stamp):
        uris = [uri for uri in (data.get_uris() or []) if uri]
        source = Gtk.drag_get_source_widget(context)
        if source is self:
            # Icônes déplacées sur la grille : même décalage pour toutes.
            x0, y0 = getattr(self, "drag_origin", (x, y))
            self.shell.move_entries(self, self.selection(), self.cell_at(x0, y0), self.cell_at(x, y))
            Gtk.drag_finish(context, True, False, stamp)
            return
        target = self.entry_at(x, y)
        action = context.get_selected_action()
        if target is not None and target.kind == "trash":
            self.shell.trash_uris(uris)
        elif target is not None and target.kind == "folder" and target.path is not None:
            self.shell.receive(uris, target.path, action, None)
        else:
            self.shell.receive(uris, self.shell.folder, action, self.cell_at(x, y))
        Gtk.drag_finish(context, True, action == Gdk.DragAction.MOVE, stamp)

    # Clavier ───────────────────────────────────────────────────────────────
    def on_key(self, _widget, event):
        if not self.primary:
            return False
        key = Gdk.keyval_name(event.keyval) or ""
        control = event.state & Gdk.ModifierType.CONTROL_MASK
        shift = event.state & Gdk.ModifierType.SHIFT_MASK
        chosen = self.selection()
        if key in ("Return", "KP_Enter") and chosen:
            self.shell.open_entries(chosen)
        elif key == "Delete" and chosen:
            self.shell.delete_entries(self, chosen, permanently=bool(shift))
        elif key == "F2" and len(chosen) == 1:
            self.shell.rename(self, chosen[0])
        elif key == "F5":
            self.shell.refresh(force=True)
        elif control and key.lower() == "a":
            self.selected = {entry.key for entry in self.entries}
            self.queue_draw()
        elif control and key.lower() in ("c", "x") and chosen:
            self.shell.to_clipboard(chosen, cut=key.lower() == "x")
        elif control and key.lower() == "v":
            self.shell.paste()
        elif key in ("Left", "Right", "Up", "Down"):
            self.move_selection(key, extend=bool(shift))
        elif key == "Menu" and chosen:
            self.shell.item_menu(self, None, chosen)
        elif key == "Menu":
            self.shell.background_menu(self, None)
        else:
            return False
        return True

    def move_selection(self, key, extend=False):
        if not self.entries:
            return
        current = next((entry for entry in self.entries if entry.key == self.anchor), None)
        if current is None:
            current = min(self.entries, key=lambda entry: entry.cell)
        else:
            dx, dy = {"Left": (-1, 0), "Right": (1, 0), "Up": (0, -1), "Down": (0, 1)}[key]
            best = None
            for entry in self.entries:
                ex, ey = entry.cell[0] - current.cell[0], entry.cell[1] - current.cell[1]
                along = ex * dx + ey * dy
                if along <= 0:
                    continue
                distance = along * 10 + abs(ex * dy) + abs(ey * dx) * 1
                distance = along + 3 * (abs(ex) if dx == 0 else abs(ey))
                if best is None or distance < best[0]:
                    best = (distance, entry)
            if best is None:
                return
            current = best[1]
        if extend:
            self.selected.add(current.key)
        else:
            self.selected = {current.key}
        self.anchor = current.key
        self.queue_draw()


def rounded(cr, x, y, w, h, r):
    cr.new_sub_path()
    cr.arc(x + w - r, y + r, r, -math.pi / 2, 0)
    cr.arc(x + w - r, y + h - r, r, 0, math.pi / 2)
    cr.arc(x + r, y + h - r, r, math.pi / 2, math.pi)
    cr.arc(x + r, y + r, r, math.pi, 3 * math.pi / 2)
    cr.close_path()


# ── Le bureau ───────────────────────────────────────────────────────────────

class DesktopShell:
    def __init__(self):
        self.folder = desktop_folder()
        try:
            self.folder.mkdir(parents=True, exist_ok=True)
        except OSError:
            pass
        self.windows = []
        self.output_names = {}
        self.workarea = None
        self.accent = (0.42, 0.24, 0.94)
        self.pending = None
        self.pending_wallpaper = None
        self.signature = None
        self.volume_monitor = None
        try:
            self.volume_monitor = Gio.VolumeMonitor.get()
            for signal in ("mount-added", "mount-removed", "mount-changed"):
                self.volume_monitor.connect(signal, lambda *_args: self.schedule())
        except Exception:
            self.volume_monitor = None
        self.monitors = []
        self.watch(Gio.File.new_for_path(str(self.folder)), directory=True)
        for path in (STORE, XFCE_DESKTOP, CONFIG / "winlux/appearance.json"):
            self.watch(Gio.File.new_for_path(str(path)))
        # Le diaporama peut réécrire wallpaper.json toutes les 10 s (#1298) :
        # seul le fond est relu, sans reparcourir le Bureau ni ses icônes.
        self.watch(Gio.File.new_for_path(str(WALLPAPERS)), self.schedule_wallpaper)
        try:
            self.watch(Gio.File.new_for_uri("trash:///"), directory=True)
        except GLib.Error:
            pass
        self.watch(Gio.File.new_for_path(str(TRASH / "files")), directory=True)
        Gtk.IconTheme.get_default().connect("changed", lambda *_args: self.refresh(force=True))
        display = Gdk.Display.get_default()
        display.connect("monitor-added", lambda *_args: self.rebuild())
        display.connect("monitor-removed", lambda *_args: self.rebuild())
        screen = Gdk.Screen.get_default()
        screen.connect("size-changed", lambda *_args: self.rebuild())
        self.root_events()
        self.read_accent()
        self.menu_open = False
        self.rebuild()
        self.report_path = os.environ.get("WINLUX_DESKTOP_STATE")
        if self.report_path:
            GLib.timeout_add(250, self.report)

    def report(self):
        """État visible du bureau, pour les tests (WINLUX_DESKTOP_STATE)."""
        state = {"windows": [], "entries": [], "selected": [], "menu": self.menu_open, "workarea": self.workarea}
        for window in self.windows:
            frame = window.get_window()
            state["windows"].append({"primary": window.primary, "geometry": list(window.geometry),
                                     "origin": list(frame.get_root_origin()) if frame else None,
                                     "wallpaper": window.wallpaper})
            if window.primary:
                state["selected"] = sorted(window.selected)
                for entry in window.entries:
                    x, y, w, h = window.item_rect(entry)
                    gx, gy = window.geometry[:2]
                    state["entries"].append({"key": entry.key, "label": entry.label, "cell": list(entry.cell),
                                             "kind": entry.kind, "icon": entry.icon_names[:1], "preview": entry.preview,
                                             "center": [gx + x + w // 2, gy + y + 24]})
        temporary = self.report_path + ".tmp"
        try:
            with open(temporary, "w", encoding="utf-8") as stream:
                json.dump(state, stream)
            os.replace(temporary, self.report_path)
        except OSError:
            pass
        return True

    def watch(self, gfile, action=None, directory=False):
        try:
            monitor = (gfile.monitor_directory if directory else gfile.monitor_file)(Gio.FileMonitorFlags.WATCH_MOVES, None)
        except GLib.Error:
            return
        monitor.connect("changed", lambda *_args: (action or self.schedule)())
        self.monitors.append(monitor)

    def root_events(self):
        """Zone de travail (_NET_WORKAREA) : les icônes évitent la barre des tâches."""
        root = Gdk.get_default_root_window()
        root.set_events(root.get_events() | Gdk.EventMask.PROPERTY_CHANGE_MASK)
        self.read_workarea()
        try:
            gi.require_version("GdkX11", "3.0")
            from gi.repository import GdkX11  # noqa: F401
        except (ImportError, ValueError):
            pass
        GLib.timeout_add(1000, self.poll_workarea)

    def xlib(self):
        if getattr(self, "_x", None) is False:
            raise ImportError("python3-xlib absent")
        if getattr(self, "_x", None) is None:
            try:
                from Xlib import display as xdisplay
            except ImportError:
                # Absent une fois, absent pour la session : pas de recherche
                # du module à chaque lecture de la zone de travail.
                self._x = False
                raise
            self._x = xdisplay.Display()
        return self._x

    def gdk_workarea(self):
        """Zone de travail lue par GDK : python3-xlib n'est pas dans l'ISO,
        sans lui le bureau prenait tout l'écran et la barre en haut couvrait
        les icônes (#1355). GDK relit _NET_WORKAREA à chaque appel."""
        display = Gdk.Display.get_default()
        if display is None:
            return None
        monitor = display.get_primary_monitor() or display.get_monitor(0)
        if monitor is None:
            return None
        area = monitor.get_workarea()
        return area.x, area.y, area.width, area.height

    def read_workarea(self):
        try:
            self.xlib()
        except Exception:
            area = self.gdk_workarea()
        else:
            try:
                root = self._x.screen().root
                atom = self._x.intern_atom("_NET_WORKAREA")
                value = root.get_full_property(atom, 0)
                area = tuple(int(v) & 0xFFFFFFFF for v in value.value[:4]) if value is not None and len(value.value) >= 4 else None
            except Exception:
                area = self.gdk_workarea()
        changed = area != self.workarea
        self.workarea = area
        return changed

    def poll_workarea(self):
        # Une seule propriété lue par seconde : la barre change rarement de place.
        if self.read_workarea():
            self.refresh(force=True)
        return True

    def read_accent(self):
        try:
            accent = read_json(CONFIG / "winlux/appearance.json").get("accent", "#6a3df0")
            self.accent = tuple(int(accent[i:i + 2], 16) / 255 for i in (1, 3, 5))
        except (TypeError, ValueError, IndexError):
            self.accent = (0.42, 0.24, 0.94)

    def outputs(self):
        names = {}
        try:
            output = subprocess.run(["xrandr", "--query"], capture_output=True, text=True, timeout=5).stdout
        except (OSError, subprocess.SubprocessError):
            return names
        for line in output.splitlines():
            parts = line.split()
            if len(parts) > 2 and parts[1] == "connected":
                for part in parts[2:]:
                    if "+" in part and "x" in part:
                        size, _, rest = part.partition("+")
                        x, _, y = rest.partition("+")
                        names[(int(x), int(y))] = parts[0]
                        break
        return names

    def rebuild(self):
        for window in self.windows:
            window.destroy()
        self.windows = []
        display = Gdk.Display.get_default()
        primary = display.get_primary_monitor() or display.get_monitor(0)
        positions = self.outputs()
        for index in range(display.get_n_monitors()):
            monitor = display.get_monitor(index)
            area = monitor.get_geometry()
            self.output_names[monitor] = positions.get((area.x, area.y), monitor.get_model() or str(index))
            window = DesktopWindow(self, monitor, monitor == primary)
            self.windows.append(window)
            window.show_all()
        self.refresh(force=True)
        return False

    def primary_window(self):
        return next((window for window in self.windows if window.primary), None)

    def schedule_wallpaper(self):
        if self.pending_wallpaper:
            GLib.source_remove(self.pending_wallpaper)
        self.pending_wallpaper = GLib.timeout_add(100, self.refresh_wallpaper)

    def refresh_wallpaper(self):
        self.pending_wallpaper = None
        for window in self.windows:
            window.load_wallpaper()
        return False

    def schedule(self):
        if self.pending:
            GLib.source_remove(self.pending)
        self.pending = GLib.timeout_add(200, self.refresh)

    def refresh(self, force=False):
        self.pending = None
        self.read_accent()
        for window in self.windows:
            window.load_wallpaper()
        window = self.primary_window()
        if window is None:
            return False
        entries = gather(self.folder, system_icons(), self.volume_monitor)
        signature = [(entry.key, entry.label, tuple(entry.icon_names),
                      entry.path.stat().st_mtime if entry.path and entry.path.exists() and entry.kind == "file" else 0)
                     for entry in entries]
        positions = read_json(STORE).get("positions", {})
        signature.append(json.dumps(positions, sort_keys=True))
        if not force and signature == self.signature:
            return False
        self.signature = signature
        selected = window.selected
        window.place(entries, positions if isinstance(positions, dict) else {})
        window.selected = {key for key in selected if any(entry.key == key for entry in entries)}
        self.save_positions(window)
        window.queue_draw()
        return False

    def save_positions(self, window):
        data = read_json(STORE)
        positions = data.get("positions") if isinstance(data.get("positions"), dict) else {}
        current = {entry.key: list(entry.cell) for entry in window.entries}
        # Les places des fichiers absents restent : un fichier qui revient retrouve sa case.
        merged = {key: value for key, value in positions.items() if key not in current}
        merged.update(current)
        if merged != positions:
            data["positions"] = merged
            write_json(STORE, data)

    def move_entries(self, window, entries, origin, target):
        dx, dy = target[0] - origin[0], target[1] - origin[1]
        if (dx, dy) == (0, 0):
            return
        columns, rows = window.grid_size()
        moving = {entry.key for entry in entries}
        taken = {entry.cell: entry for entry in window.entries if entry.key not in moving}
        for entry in sorted(entries, key=lambda item: (item.cell[0] * dx + item.cell[1] * dy), reverse=True):
            cell = (min(max(entry.cell[0] + dx, 0), columns - 1), min(max(entry.cell[1] + dy, 0), rows - 1))
            if cell in taken:
                cell = next(((c, r) for c in range(columns) for r in range(rows) if (c, r) not in taken), entry.cell)
            entry.cell = cell
            taken[cell] = entry
        self.save_positions(window)
        window.queue_draw()

    # Actions ───────────────────────────────────────────────────────────────
    def open_entries(self, entries):
        for entry in entries[:16]:
            self.open_entry(entry)

    def open_entry(self, entry):
        if entry.kind == "trash":
            open_in_explorer(TRASH / "files")
        elif entry.kind == "computer":
            command = program("winlux-shell-app")
            spawn(command + ["explorer"]) if command else spawn(["xdg-open", "/"])
        elif entry.kind in ("folder", "mount") and entry.path is not None:
            open_in_explorer(entry.path)
        elif entry.kind == "launcher":
            self.launch(entry)
        elif entry.path is not None:
            open_file(entry.path)

    def launch(self, entry):
        """Lanceur du Bureau. Le fichier est lu une seule fois : ce qui est
        montré dans la question, ce qui est approuvé (somme) et ce qui est
        lancé viennent des mêmes octets."""
        window = self.primary_window()
        try:
            with open(entry.path, "rb") as stream:
                data = stream.read(LAUNCHER_MAX + 1)
        except OSError:
            return
        keyfile = load_keyfile(entry.path, data) if len(data) <= LAUNCHER_MAX else None
        parsed = desktop_file_info(entry.path, keyfile) if keyfile is not None else None
        if parsed is None:
            message(window, _t("Ce raccourci est illisible."))
            return
        label, _icon, kind, target = parsed
        checksum = hashlib.sha256(data).hexdigest()
        if not trusted(entry.path, checksum):
            if not confirm(window, _t("Ce raccourci n’est pas encore approuvé"),
                           _t("« {name} » ({file}) lance : {command}\nNe l’ouvrez que si vous savez d’où il vient.",
                              name=shown_command(label, 120), file=shown_command(entry.path.name, 120),
                              command=shown_command(target or "")),
                           action=_t("Approuver et ouvrir"), destructive=False):
                return
            try:
                entry.path.chmod(entry.path.stat().st_mode | 0o100)
                marked = Gio.File.new_for_path(str(entry.path))
                marked.set_attribute_string(TRUST_SUM, checksum, Gio.FileQueryInfoFlags.NONE, None)
                marked.set_attribute_string("metadata::trusted", "true", Gio.FileQueryInfoFlags.NONE, None)
            except (OSError, GLib.Error):
                pass
        if kind == "Link":
            if not target:
                return
            if target == "trash:///":
                open_in_explorer(TRASH / "files")
            elif target.startswith("file://"):
                open_in_explorer(unquote(urlparse(target).path))
            else:
                spawn(program("xdg-open") + [target])
            return
        try:
            info = Gio.DesktopAppInfo.new_from_keyfile(keyfile)
        except TypeError:
            info = None
        if info is None:
            message(window, _t("Ce raccourci est illisible."))
            return
        context = Gdk.Display.get_default().get_app_launch_context()
        try:
            info.launch([], context)
        except GLib.Error as error:
            print("bureau : lanceur refusé", entry.path, error, file=sys.stderr)

    def delete_entries(self, window, entries, permanently=False):
        files = [entry for entry in entries if entry.kind in ("file", "folder", "launcher") and entry.path is not None
                 and entry.key.startswith("file:")]
        removable = [entry for entry in entries if entry.key.startswith("system:") and entry.kind != "trash"]
        for entry in removable:
            self.hide_system_icon(entry)
        if not files:
            return
        if permanently:
            if not confirm(window, _t("Supprimer définitivement {count} élément(s) ?", count=len(files))):
                return
            for entry in files:
                try:
                    if entry.path.is_dir() and not entry.path.is_symlink():
                        shutil.rmtree(entry.path)
                    else:
                        entry.path.unlink()
                except OSError as error:
                    print("bureau : suppression impossible", entry.path, error, file=sys.stderr)
        else:
            for entry in files:
                try:
                    Gio.File.new_for_path(str(entry.path)).trash(None)
                except GLib.Error:
                    message(window, _t("Impossible de déplacer « {name} » dans la Corbeille.", name=entry.label))
        self.refresh(force=True)

    def trash_uris(self, uris):
        for uri in uris:
            gfile = Gio.File.new_for_uri(uri)
            if gfile.get_path() and Path(gfile.get_path()).resolve() == TRASH.resolve():
                continue
            try:
                gfile.trash(None)
            except GLib.Error as error:
                print("bureau : corbeille refusée", uri, error, file=sys.stderr)
        self.refresh(force=True)

    def hide_system_icon(self, entry):
        key = {"system:computer": "filesystem", "system:home": "home"}.get(entry.key)
        if key:
            data = read_json(STORE)
            data.setdefault("icons", {})[key] = False
            write_json(STORE, data)
            self.refresh(force=True)

    def empty_trash(self, window):
        count = trash_count()
        if count == 0:
            return
        if not confirm(window, _t("Vider la Corbeille ? {count} élément(s) seront supprimés définitivement.", count=count),
                       action=_t("Vider la Corbeille")):
            return
        for sub in ("files", "info"):
            folder = TRASH / sub
            try:
                children = list(folder.iterdir())
            except OSError:
                continue
            for child in children:
                try:
                    if child.is_dir() and not child.is_symlink():
                        shutil.rmtree(child)
                    else:
                        child.unlink()
                except OSError as error:
                    print("bureau : corbeille", child, error, file=sys.stderr)
        self.refresh(force=True)

    def rename(self, window, entry):
        if entry.path is None or not entry.key.startswith("file:"):
            return
        dialog = raised(Gtk.Dialog(title=_t("Renommer"), transient_for=owner(window), modal=True))
        dialog.set_keep_above(True)
        dialog.add_button(_t("Annuler"), Gtk.ResponseType.CANCEL)
        dialog.add_button(_t("Renommer"), Gtk.ResponseType.OK)
        dialog.set_default_response(Gtk.ResponseType.OK)
        box = dialog.get_content_area()
        box.set_spacing(8)
        box.set_border_width(12)
        box.add(Gtk.Label(label=_t("Nouveau nom :"), xalign=0))
        field = Gtk.Entry(text=entry.path.name, activates_default=True, width_chars=40)
        box.add(field)
        dialog.show_all()
        stem = len(entry.path.stem) if entry.path.is_file() and entry.path.suffix else len(entry.path.name)
        field.select_region(0, stem)  # nom sans l'extension, comme Windows
        while dialog.run() == Gtk.ResponseType.OK:
            name = field.get_text().strip()
            if not name or "/" in name or name in (".", ".."):
                message(dialog, _t("Un nom de fichier ne peut contenir ni « / » ni rester vide."))
                continue
            if name == entry.path.name:
                break
            target = entry.path.with_name(name)
            if target.exists():
                message(dialog, _t("Ce nom est déjà pris sur le Bureau."))
                continue
            try:
                entry.path.rename(target)
            except OSError as error:
                message(dialog, str(error))
                continue
            data = read_json(STORE)
            positions = data.get("positions", {})
            if isinstance(positions, dict) and entry.key in positions:
                positions["file:" + name] = positions.pop(entry.key)
                write_json(STORE, data)
            break
        dialog.destroy()
        self.refresh(force=True)

    def properties(self, window, entry):
        dialog = raised(Gtk.Dialog(title=_t("Propriétés") + " — " + entry.label, transient_for=owner(window)))
        dialog.set_keep_above(True)
        dialog.add_button(_t("Fermer"), Gtk.ResponseType.CLOSE)
        grid = Gtk.Grid(column_spacing=16, row_spacing=8, margin=16)
        pixbuf = window.icon_for(entry)
        header = Gtk.Box(spacing=12)
        if pixbuf is not None:
            header.add(Gtk.Image.new_from_pixbuf(pixbuf))
        title = Gtk.Label(xalign=0)
        title.set_markup(f"<b>{GLib.markup_escape_text(entry.label)}</b>")
        header.add(title)
        grid.attach(header, 0, 0, 2, 1)
        rows = []
        if entry.path is not None:
            path = entry.path
            if entry.kind == "folder":
                kind = _t("Dossier")
            elif entry.kind == "launcher":
                kind = _t("Raccourci")
            else:
                try:
                    info = Gio.File.new_for_path(str(path)).query_info("standard::content-type", Gio.FileQueryInfoFlags.NONE, None)
                    kind = Gio.content_type_get_description(info.get_content_type())
                except GLib.Error:
                    kind = path.suffix
            rows.append((_t("Type"), kind))
            rows.append((_t("Emplacement"), str(path.parent)))
            try:
                stat = path.stat()
                if path.is_dir():
                    rows.append((_t("Contenu"), _t("{count} élément(s)", count=sum(1 for _ in path.iterdir()))))
                else:
                    rows.append((_t("Taille"), human_size(stat.st_size)))
                rows.append((_t("Modifié le"), time.strftime("%d/%m/%Y %H:%M" if LANG != "en" else "%m/%d/%Y %I:%M %p",
                                                             time.localtime(stat.st_mtime))))
            except OSError:
                pass
        elif entry.kind == "trash":
            rows.append((_t("Contenu"), _t("{count} élément(s)", count=trash_count())))
        for index, (key, value) in enumerate(rows, start=1):
            label = Gtk.Label(label=key, xalign=0)
            label.get_style_context().add_class("dim-label")
            grid.attach(label, 0, index, 1, 1)
            text = Gtk.Label(label=value, xalign=0, selectable=True)
            text.set_line_wrap(True)
            text.set_max_width_chars(48)
            grid.attach(text, 1, index, 1, 1)
        dialog.get_content_area().add(grid)
        dialog.connect("response", lambda d, _r: d.destroy())
        dialog.show_all()

    def to_clipboard(self, entries, cut=False):
        """Fichiers copiés ou coupés : même format que l'Explorateur et les
        gestionnaires de fichiers (x-special/gnome-copied-files, uri-list)."""
        uris = [entry.uri for entry in entries if entry.path is not None and entry.uri]
        if not uris:
            return
        self.clipboard_data = (("cut" if cut else "copy") + "\n" + "\n".join(uris), uris)
        owner = self.clipboard_owner()
        clipboard = Gdk.SELECTION_CLIPBOARD
        Gtk.selection_clear_targets(owner, clipboard)
        for info, target in enumerate(("x-special/gnome-copied-files", "text/uri-list", "UTF8_STRING", "text/plain")):
            Gtk.selection_add_target(owner, clipboard, Gdk.Atom.intern(target, False), info)
        Gtk.selection_owner_set(owner, clipboard, Gtk.get_current_event_time() or Gdk.CURRENT_TIME)

    def clipboard_owner(self):
        if getattr(self, "_clipboard_owner", None) is None:
            owner = Gtk.Invisible()
            owner.connect("selection-get", self.on_selection_get)
            self._clipboard_owner = owner
        return self._clipboard_owner

    def on_selection_get(self, _widget, data, info, _time):
        gnome, uris = getattr(self, "clipboard_data", ("", []))
        if info == 0:
            data.set(Gdk.Atom.intern("x-special/gnome-copied-files", False), 8, gnome.encode())
        elif info == 1:
            data.set_uris(uris)
        else:
            data.set_text("\n".join(unquote(urlparse(uri).path) for uri in uris), -1)

    def paste(self):
        command = program("winlux-desktop-paste")
        if not command:
            script = Path(__file__).resolve().with_name("winlux-desktop-paste.py")
            command = [sys.executable, str(script)] if script.is_file() else []
        if command:
            spawn(command)

    def receive(self, uris, destination, action, cell):
        """Fichiers déposés : déplacés (même disque, glisser simple) ou copiés."""
        window = self.primary_window()
        placed = []
        for uri in uris[:500]:
            source = Gio.File.new_for_uri(uri)
            path = source.get_path()
            if path and Path(path).parent == Path(destination):
                continue
            name = source.get_basename() or "fichier"
            target = Path(destination) / name
            number = 2
            while target.exists():
                stem, suffix = (Path(name).stem, Path(name).suffix) if not Path(name).name.startswith(".") else (name, "")
                target = Path(destination) / f"{stem} ({number}){suffix}"
                number += 1
            destination_file = Gio.File.new_for_path(str(target))
            try:
                if action == Gdk.DragAction.MOVE:
                    source.move(destination_file, Gio.FileCopyFlags.NOFOLLOW_SYMLINKS, None, None, None)
                elif action == Gdk.DragAction.LINK and path:
                    os.symlink(path, target)
                elif path and Path(path).is_dir():
                    shutil.copytree(path, target, symlinks=True)
                else:
                    source.copy(destination_file, Gio.FileCopyFlags.NOFOLLOW_SYMLINKS, None, None, None)
                placed.append(target.name)
            except (GLib.Error, OSError) as error:
                print("bureau : dépôt refusé", uri, error, file=sys.stderr)
        if cell is not None and placed and window is not None and Path(destination) == self.folder:
            data = read_json(STORE)
            positions = data.setdefault("positions", {})
            columns, rows = window.grid_size()
            taken = {tuple(entry.cell) for entry in window.entries}
            column, row = cell
            for name in placed:
                while (column, row) in taken and column < columns:
                    row += 1
                    if row >= rows:
                        row, column = 0, column + 1
                positions["file:" + name] = [min(column, columns - 1), row]
                taken.add((column, row))
            write_json(STORE, data)
        self.refresh(force=True)

    # Menus ─────────────────────────────────────────────────────────────────
    def popup(self, menu, window, event):
        menu.attach_to_widget(window, None)
        menu.connect("deactivate", lambda *_args: setattr(self, "menu_open", False))
        self.menu_open = True
        menu.show_all()
        if event is not None:
            menu.popup_at_pointer(event)
        else:
            menu.popup_at_widget(window, Gdk.Gravity.CENTER, Gdk.Gravity.NORTH_WEST, None)

    def background_menu(self, window, event):
        """Menu du Bureau de Winlux : celui de Windows + F10 (winlux-run desktop-menu)."""
        command = program("winlux-run")
        if not command:
            script = Path(__file__).resolve().with_name("winlux-run.py")
            command = [sys.executable, str(script)] if script.is_file() else []
        try:
            xml = subprocess.run(command + ["desktop-menu"], capture_output=True, text=True, timeout=5).stdout
            root = ET.fromstring(xml)
        except (OSError, subprocess.SubprocessError, ET.ParseError, IndexError):
            return
        menu = Gtk.Menu()
        self.fill_menu(menu, root)
        self.popup(menu, window, event)

    def fill_menu(self, menu, node):
        for child in node:
            if child.tag == "separator":
                menu.append(Gtk.SeparatorMenuItem())
            elif child.tag == "item":
                item = Gtk.MenuItem(label=child.get("label", ""))
                command = child.findtext("action/command")
                action = child.find("action")
                if command:
                    item.connect("activate", lambda _item, c=command: spawn(shlex.split(c)))
                elif action is not None and action.get("name") == "ToggleShowDesktop":
                    item.connect("activate", lambda _item: spawn(program("xdotool") + ["key", "super+d"]))
                menu.append(item)
            elif child.tag == "menu":
                item = Gtk.MenuItem(label=child.get("label", ""))
                sub = Gtk.Menu()
                self.fill_menu(sub, child)
                item.set_submenu(sub)
                menu.append(item)

    def item_menu(self, window, event, entries):
        if not entries:
            return
        menu = Gtk.Menu()

        def add(label, callback, sensitive=True):
            item = Gtk.MenuItem(label=label)
            item.set_sensitive(sensitive)
            item.connect("activate", lambda *_args: callback())
            menu.append(item)
            return item
        first = entries[0]
        files = [entry for entry in entries if entry.key.startswith("file:")]
        add(_t("Ouvrir"), lambda: self.open_entries(entries))
        if len(entries) == 1 and first.kind == "file" and program("winlux-open-with"):
            add(_t("Ouvrir avec…"), lambda: spawn(program("winlux-open-with") + [str(first.path)]))
        if len(entries) == 1 and first.kind == "file" and first.path.name.lower().endswith(ARCHIVES) and program("winlux-shell-app"):
            add(_t("Extraire tout…"), lambda: spawn(program("winlux-shell-app") + ["explorer", "--extraire", str(first.path)]))
        # Programme inconnu (#3474) : profil jetable, sans réseau ni dossier personnel.
        if len(entries) == 1 and first.kind == "file" and first.path.suffix.lower() in SANDBOX_TYPES and program("winlux-sandbox"):
            add(_t("Ouvrir dans un bac à sable"), lambda: spawn(program("winlux-sandbox") + [str(first.path)]))
        if len(entries) == 1 and first.kind == "file" and first.path.suffix.lower() in IMAGE_TYPES and program("winlux-ocr"):
            add(_t("Copier le texte de l’image"), lambda: spawn(program("winlux-ocr") + [str(first.path)]))
        if first.kind == "trash":
            menu.append(Gtk.SeparatorMenuItem())
            add(_t("Vider la Corbeille"), lambda: self.empty_trash(window), sensitive=trash_count() > 0)
        if first.kind == "mount" and first.mount is not None and first.mount.can_eject():
            add(_t("Éjecter"), lambda: first.mount.eject_with_operation(Gio.MountUnmountFlags.NONE, None, None, None, None))
        if files:
            menu.append(Gtk.SeparatorMenuItem())
            add(_t("Couper"), lambda: self.to_clipboard(files, cut=True))
            add(_t("Copier"), lambda: self.to_clipboard(files))
            menu.append(Gtk.SeparatorMenuItem())
            add(_t("Supprimer"), lambda: self.delete_entries(window, files))
            if len(files) == 1:
                add(_t("Renommer"), lambda: self.rename(window, files[0]))
            elif program("winlux-rename"):
                add(_t("Renommer plusieurs fichiers…"), lambda: spawn(program("winlux-rename") + [str(e.path) for e in files]))
        elif first.key in ("system:computer", "system:home"):
            menu.append(Gtk.SeparatorMenuItem())
            add(_t("Retirer du Bureau"), lambda: self.hide_system_icon(first))
        if len(entries) == 1:
            menu.append(Gtk.SeparatorMenuItem())
            add(_t("Propriétés"), lambda: self.properties(window, first))
        self.popup(menu, window, event)

def claim_screen():
    """Un seul bureau par écran X : la sélection _WINLUX_DESKTOP_S<n>, tenue
    tant que le bureau tourne (sans bus D-Bus nécessaire)."""
    try:
        from Xlib import X, display as xdisplay
    except ImportError:
        return True, None
    connection = xdisplay.Display()
    atom = connection.intern_atom(f"_WINLUX_DESKTOP_S{connection.get_default_screen()}")
    if connection.get_selection_owner(atom) != X.NONE:
        connection.close()
        return False, None
    screen = connection.screen()
    holder = screen.root.create_window(-1, -1, 1, 1, 0, screen.root_depth)
    holder.set_selection_owner(atom, X.CurrentTime)
    connection.flush()
    return connection.get_selection_owner(atom) == holder, connection


def main(argv):
    if len(argv) > 1 and argv[1] in ("-h", "--help"):
        print(__doc__.strip())
        return 0
    if len(argv) > 1 and argv[1] == "--arrange":
        # Le bureau en cours suit desktop.json : places effacées = icônes rangées.
        data = read_json(STORE)
        data["positions"] = {}
        write_json(STORE, data)
        return 0
    if not Gtk.init_check(argv)[0]:
        print("winlux-desktop-shell : pas d'affichage", file=sys.stderr)
        return 1
    alone, claim = claim_screen()
    if not alone:
        print("winlux-desktop-shell : un bureau tourne déjà sur cet écran", file=sys.stderr)
        return 0
    shell = DesktopShell()
    shell.claim = claim
    Gtk.main()
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
