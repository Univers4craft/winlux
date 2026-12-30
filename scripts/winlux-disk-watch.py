#!/usr/bin/env python3
"""winlux-disk-watch : prévient quand le disque est presque plein.

« winlux-disk-watch check » relève la place libre du disque système et du
dossier personnel (s'il est sur un autre disque). Sous le seuil de
winlux-report (moins de 2 Gio ou moins de 5 %), une notification par
disque, une seule fois ; elle revient quand la place est repassée au-dessus
du seuil (plus 512 Mio) puis redescendue, ou à la session suivante.
La session l'appelle chaque minute, seulement quand df voit un disque sous le seuil ou qu'un avis est
noté (winlux-user-session.sh).

Trouvé par l'épreuve en VM du 19/12/2026 : disque plein sans aucun
avertissement, et un fichier enregistré qui ressortait vide.
"""
import os
import shutil
import sys
from pathlib import Path

LOW_BYTES = 2 * 1024 ** 3
LOW_SHARE = 0.05
REARM_BYTES = 512 * 1024 ** 2


def _interface_lang():
    code = os.environ.get("WINLUX_LANG", "")
    if not code:
        try:
            for line in Path("/etc/winlux/locale.conf").read_text(encoding="utf-8").splitlines():
                if line.startswith("LANG="):
                    code = line[5:].strip()
        except OSError:
            pass
    if not code:
        code = os.environ.get("LANG", "fr")
    code = code[:2].lower()
    return code if code in ("fr", "en", "es", "de") else ("en" if code.isalpha() and code not in ("c", "po") else "fr")


_LANG = _interface_lang()
_COL = {"en": 0, "es": 1, "de": 2}
# Texte français -> (anglais, espagnol, allemand). Rédigé pour Winlux.
_TR = {
    "Disque presque plein": ("Disk almost full", "Disco casi lleno", "Datenträger fast voll"),
    "Il reste {free} sur {mount}. Supprimez ou déplacez des fichiers : "
    "un enregistrement peut échouer ou donner un fichier vide.": (
        "{free} left on {mount}. Delete or move some files: "
        "saving can fail or leave an empty file.",
        "Quedan {free} en {mount}. Borra o mueve archivos: "
        "al guardar, el archivo puede quedar vacío o no guardarse.",
        "Noch {free} frei auf {mount}. Löschen oder verschieben Sie Dateien: "
        "Speichern kann scheitern oder eine leere Datei ergeben."),
    "le disque système": ("the system disk", "el disco del sistema", "dem Systemdatenträger"),
    "le disque du dossier personnel": ("the home folder disk", "el disco de la carpeta personal",
                                       "dem Datenträger des persönlichen Ordners"),
}


def _t(text, **values):
    row = _TR.get(text)
    out = row[_COL[_LANG]] if row and _LANG in _COL else text
    return out.format(**values) if values else out


def human_size(value):
    units = ("o", "Ko", "Mo", "Go", "To") if _LANG == "fr" else ("B", "KB", "MB", "GB", "TB")
    for unit in units:
        if value < 1024 or unit == units[-1]:
            if unit == units[0]:
                return f"{int(value)} {unit}"
            text = f"{value:.1f}".removesuffix(".0")
            return f"{text.replace('.', ',') if _LANG != 'en' else text} {unit}"
        value /= 1024
    return str(value)


def low(usage, margin=0):
    return usage.free < LOW_BYTES + margin or usage.free < usage.total * LOW_SHARE + margin


def mounts(home):
    found = [(Path("/"), "le disque système")]
    try:
        if os.stat(home).st_dev != os.stat("/").st_dev:
            found.append((home, "le disque du dossier personnel"))
    except OSError:
        pass
    return found


def send(title, body):
    from gi.repository import Gio, GLib
    bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    bus.call_sync("org.freedesktop.Notifications", "/org/freedesktop/Notifications",
                  "org.freedesktop.Notifications", "Notify",
                  GLib.Variant("(susssasa{sv}i)", ("Winlux", 0, "drive-harddisk", title, body, [],
                                                    {"urgency": GLib.Variant("y", 2)}, 0)),
                  GLib.VariantType("(u)"), Gio.DBusCallFlags.NONE, 5000, None)


def check(home=None, state=None, usage_of=shutil.disk_usage, notify=send):
    """Notifie chaque disque passé sous le seuil ; renvoie les avis envoyés."""
    home = Path(home or Path.home())
    # État en mémoire (/run/user) : toujours inscriptible, même disque plein ;
    # un avis par disque et par session.
    state = Path(state or Path(os.environ.get("XDG_RUNTIME_DIR") or f"/tmp/winlux-{os.getuid()}") / "winlux-disk-low")
    try:
        warned = set(state.read_text(encoding="utf-8").split())
    except OSError:
        warned = set()
    sent = []
    keep = set()
    for mount, label in mounts(home):
        key = str(mount)
        try:
            usage = usage_of(mount)
        except OSError:
            continue
        if key in warned:
            # Réarmé seulement quand la place est nettement revenue.
            if low(usage, REARM_BYTES):
                keep.add(key)
            continue
        if low(usage):
            body = _t("Il reste {free} sur {mount}. Supprimez ou déplacez des fichiers : "
                      "un enregistrement peut échouer ou donner un fichier vide.",
                      free=human_size(usage.free), mount=_t(label))
            try:
                notify(_t("Disque presque plein"), body)
            except Exception as error:  # pas de session D-Bus : réessayé à la minute suivante
                print(f"Notification impossible : {error}", file=sys.stderr)
                continue
            sent.append(key)
            keep.add(key)
    if keep:
        state.parent.mkdir(parents=True, exist_ok=True)
        state.write_text("\n".join(sorted(keep)) + "\n", encoding="utf-8")
    else:
        state.unlink(missing_ok=True)
    return sent


if __name__ == "__main__":
    if sys.argv[1:] == ["check"]:
        check()
        raise SystemExit(0)
    print("Usage : winlux-disk-watch check", file=sys.stderr)
    raise SystemExit(2)
