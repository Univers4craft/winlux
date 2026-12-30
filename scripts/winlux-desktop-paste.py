#!/usr/bin/python3
"""Bureau > clic droit > Coller : colle sur le Bureau les fichiers copiés ou
coupés dans l'Explorateur Winlux, Thunar ou une autre application.

Le presse-papiers X11 (« x-special/gnome-copied-files », puis
« text/uri-list ») est le même que celui des programmes Windows grâce au pont
`winlux --clipboard-bridge`. Couper = déplacer, comme sous Windows. La copie
est faite ici (Thunar n'est plus dans Winlux, #799) ; un nom déjà pris devient
« nom (2) », et une grosse copie est annoncée puis signalée finie.
"""
import os
import shutil
import subprocess
import sys
from pathlib import Path
from urllib.parse import unquote, urlparse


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
_TR = {
    "Rien à coller": ("Nothing to paste", "Nada que pegar", "Nichts einzufügen"),
    "Le presse-papiers ne contient aucun fichier. Copiez ou coupez d’abord un fichier dans l’Explorateur.": (
        "The clipboard holds no file. Copy or cut a file in File Explorer first.",
        "El portapapeles no contiene ningún archivo. Copie o corte primero un archivo en el Explorador.",
        "Die Zwischenablage enthält keine Datei. Kopieren oder schneiden Sie zuerst eine Datei im Explorer aus."),
    "Collage incomplet": ("Paste incomplete", "Pegado incompleto", "Einfügen unvollständig"),
    "Certains fichiers n’ont pas pu être collés sur le Bureau.": (
        "Some files couldn't be pasted on the Desktop.",
        "Algunos archivos no se pudieron pegar en el Escritorio.",
        "Einige Dateien konnten nicht auf dem Desktop eingefügt werden."),
    "Collage en cours": ("Pasting", "Pegando", "Wird eingefügt"),
    "Collage terminé": ("Paste finished", "Pegado terminado", "Einfügen abgeschlossen"),
    "{count} élément(s), {size} : la copie continue en arrière-plan.": (
        "{count} item(s), {size}: copying goes on in the background.",
        "{count} elemento(s), {size}: la copia continúa en segundo plano.",
        "{count} Element(e), {size}: Das Kopieren läuft im Hintergrund weiter."),
    "{count} élément(s) collé(s) sur le Bureau.": (
        "{count} item(s) pasted on the Desktop.",
        "{count} elemento(s) pegado(s) en el Escritorio.",
        "{count} Element(e) auf dem Desktop eingefügt."),
}


def _t(text):
    row = _TR.get(text)
    return row[_COL[_LANG]] if row and _LANG in _COL else text


def parse_clipboard(text):
    """(chemins, couper) d'un contenu gnome-copied-files ou uri-list."""
    lines = [line.strip() for line in text.replace("\r", "\n").split("\n")]
    lines = [line for line in lines if line and not line.startswith("#")]
    cut = False
    if lines and lines[0] in ("cut", "copy"):
        cut = lines.pop(0) == "cut"
    paths = []
    for line in lines:
        if line.startswith("file://"):
            parsed = urlparse(line)
            if parsed.netloc not in ("", "localhost"):
                continue
            paths.append(Path(unquote(parsed.path)))
        elif line.startswith("/"):
            paths.append(Path(line))
    return paths, cut


def read_clipboard():
    import gi
    gi.require_version("Gtk", "3.0")
    gi.require_version("Gdk", "3.0")
    from gi.repository import Gdk, Gtk
    clipboard = Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD)
    for target in ("x-special/gnome-copied-files", "text/uri-list"):
        data = clipboard.wait_for_contents(Gdk.Atom.intern(target, False))
        if data is None or data.get_length() <= 0:
            continue
        raw = data.get_data()
        text = raw.decode("utf-8", "replace") if isinstance(raw, (bytes, bytearray)) else str(raw)
        paths, cut = parse_clipboard(text)
        if paths:
            return paths, cut
    return [], False


def desktop_dir():
    try:
        from gi.repository import GLib
        special = GLib.get_user_special_dir(GLib.UserDirectory.DIRECTORY_DESKTOP)
        if special and special != str(Path.home()):
            return Path(special)
    except Exception:
        pass
    return Path.home() / "Bureau"


def unique_target(directory, name):
    target = directory / name
    if not target.exists() and not target.is_symlink():
        return target
    stem, suffix = (name, "") if name.startswith(".") or "." not in name else name.rsplit(".", 1)
    suffix = "." + suffix if suffix else ""
    n = 2
    while True:
        candidate = directory / f"{stem} ({n}){suffix}"
        if not candidate.exists() and not candidate.is_symlink():
            return candidate
        n += 1


def local_paste(paths, destination, cut):
    """Copie ou déplace sans Thunar ; un nom déjà pris devient « nom (2) »."""
    failed = 0
    for source in paths:
        try:
            if cut and source.parent.resolve() == destination.resolve():
                continue
            target = unique_target(destination, source.name)
            if cut:
                shutil.move(str(source), str(target))
            elif source.is_dir() and not source.is_symlink():
                if destination.resolve().is_relative_to(source.resolve()):
                    raise OSError("copie d’un dossier dans lui-même")
                shutil.copytree(source, target, symlinks=True)
            else:
                shutil.copy2(source, target, follow_symlinks=False)
        except (OSError, shutil.Error, ValueError):
            failed += 1
    return failed


LARGE = 200 * 1024 * 1024   # au-delà, la copie est annoncée


def total_size(paths, limit=LARGE * 50):
    """Taille à copier (arrêtée à `limit` : seule l'annonce en dépend)."""
    total = 0
    for path in paths:
        if path.is_symlink() or not path.is_dir():
            try:
                total += path.lstat().st_size
            except OSError:
                pass
            continue
        for folder, _dirs, files in os.walk(path):
            for name in files:
                try:
                    total += os.lstat(os.path.join(folder, name)).st_size
                except OSError:
                    pass
            if total > limit:
                return total
    return total


def human(size):
    for unit in ("o", "Ko", "Mo", "Go"):
        if size < 1024 or unit == "Go":
            return f"{size:.0f} {unit}" if unit == "o" else f"{size:.1f} {unit}".replace(".", ",")
        size /= 1024
    return str(size)


def notify(title, body):
    """Notification par D-Bus (winlux-notifications) : notify-send n'est pas
    dans l'image (#630) et reste seulement un repli."""
    try:
        from gi.repository import Gio, GLib
        bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
        bus.call_sync("org.freedesktop.Notifications", "/org/freedesktop/Notifications",
                      "org.freedesktop.Notifications", "Notify",
                      GLib.Variant("(susssasa{sv}i)", ("Winlux", 0, "edit-paste", title, body, [], {}, -1)),
                      None, Gio.DBusCallFlags.NONE, 2000, None)
        return True
    except Exception:  # pas de bus, pas de serveur, pas de PyGObject
        pass
    if shutil.which("notify-send"):
        try:
            subprocess.Popen(["notify-send", "-i", "edit-paste", title, body],
                             stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            return True
        except OSError:
            pass
    return False


def main(argv):
    destination = Path(argv[1]) if len(argv) > 1 else desktop_dir()
    destination.mkdir(parents=True, exist_ok=True)
    paths, cut = read_clipboard()
    paths = [p for p in paths if p.exists() or p.is_symlink()]
    if not paths:
        notify(_t("Rien à coller"), _t("Le presse-papiers ne contient aucun fichier. Copiez ou coupez d’abord un fichier dans l’Explorateur."))
        return 1
    if cut:
        # Couper puis coller au même endroit ne change rien.
        paths = [p for p in paths if p.parent.resolve() != destination.resolve()]
        if not paths:
            return 0
    large = not cut and total_size(paths) > LARGE
    if large:
        notify(_t("Collage en cours"), _t("{count} élément(s), {size} : la copie continue en arrière-plan.")
               .format(count=len(paths), size=human(total_size(paths))))
    if local_paste(paths, destination, cut):
        notify(_t("Collage incomplet"), _t("Certains fichiers n’ont pas pu être collés sur le Bureau."))
        return 1
    if large:
        notify(_t("Collage terminé"), _t("{count} élément(s) collé(s) sur le Bureau.").format(count=len(paths)))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
