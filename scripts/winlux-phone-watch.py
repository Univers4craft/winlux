#!/usr/bin/env python3
"""winlux-phone-watch : téléphone ou appareil photo branché en USB (#1309).

Un téléphone Android en mode « Transfert de fichiers » (MTP) ou un appareil
photo (PTP) n'est pas un disque : le noyau ne lui donne aucun périphérique
de bloc, et `winlux --volumes` ne le voit pas. GVFS le voit (volume
`mtp://…`), mais rien ne l'ouvrait : ni notification, ni rien dans
l'Explorateur, ni lettre de lecteur pour les programmes .exe.

Ce service de session (lancé par winlux-user-session et winlux-native-session)
ouvre l'appareil dès qu'il apparaît (Gio.Volume.mount), puis :
- lui donne une lettre de lecteur, par le relais root (`winlux-root phone
  add`, dossier FUSE de GVFS sous /run/user/<uid>/gvfs/) ou directement en
  root (session live) ; l'Explorateur le montre sous « Ce PC » ;
- prévient par une notification : « <nom> est connecté (E:) ».
Débranché, sa lettre est rendue. Un appareil verrouillé (écran du téléphone)
refuse l'ouverture : le service réessaie quelques fois et le dit.
"""
import os
import subprocess
import sys
from pathlib import Path

SCHEMES = ("mtp", "gphoto2")
RETRIES = 6          # téléphone verrouillé : « Autoriser l'accès » à accepter
RETRY_SECONDS = 5


def _interface_lang():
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


_LANG = _interface_lang()
_COL = {"en": 0, "es": 1, "de": 2}
# Texte français -> (anglais, espagnol, allemand). Rédigé pour Winlux.
_TR = {
    "{name} est connecté ({letter})": ("{name} is connected ({letter})",
                                         "{name} está conectado ({letter})",
                                         "{name} ist verbunden ({letter})"),
    "{name} est connecté": ("{name} is connected", "{name} está conectado", "{name} ist verbunden"),
    "Ouvrez Ce PC dans l’Explorateur de fichiers pour copier vos photos et vos fichiers.": (
        "Open This PC in File Explorer to copy your photos and files.",
        "Abra Este equipo en el Explorador de archivos para copiar sus fotos y archivos.",
        "Öffnen Sie „Dieser PC“ im Datei-Explorer, um Fotos und Dateien zu kopieren."),
    "Déverrouillez le téléphone et autorisez l’accès aux fichiers, puis débranchez-le et rebranchez-le.": (
        "Unlock the phone and allow access to its files, then unplug it and plug it in again.",
        "Desbloquee el teléfono y permita el acceso a los archivos; luego desconéctelo y vuelva a conectarlo.",
        "Entsperren Sie das Telefon und erlauben Sie den Zugriff auf Dateien, dann trennen und neu verbinden."),
    "{name} ne s’ouvre pas": ("{name} does not open", "{name} no se abre", "{name} lässt sich nicht öffnen"),
    "Téléphone": ("Phone", "Teléfono", "Telefon"),
}


def _t(text, **values):
    row = _TR.get(text)
    out = row[_COL[_LANG]] if row and _LANG in _COL else text
    return out.format(**values) if values else out


def is_device(uri):
    """Vrai pour la racine d'un téléphone ou d'un appareil photo."""
    return isinstance(uri, str) and uri.split(":", 1)[0] in SCHEMES


def register(path, label, run=subprocess.run, uid=None):
    """Lettre de lecteur (« E: ») de l'appareil ouvert dans `path`, ou ""."""
    uid = os.geteuid() if uid is None else uid
    if uid == 0:
        command = [os.environ.get("WINLUX_BIN", "/usr/bin/winlux"), "--volumes", "phone-add", path, label]
    else:
        command = ["winlux-root", "phone", "add", path, label]
    try:
        done = run(command, capture_output=True, text=True, timeout=30)
    except (OSError, subprocess.SubprocessError) as error:
        print(f"winlux-phone-watch : {error}", file=sys.stderr)
        return ""
    if done.returncode:
        print(f"winlux-phone-watch : {(done.stderr or '').strip()}", file=sys.stderr)
        return ""
    return done.stdout.strip()


def unregister(path, run=subprocess.run, uid=None):
    uid = os.geteuid() if uid is None else uid
    if uid == 0:
        command = [os.environ.get("WINLUX_BIN", "/usr/bin/winlux"), "--volumes", "phone-remove", path]
    else:
        command = ["winlux-root", "phone", "remove", path]
    try:
        run(command, capture_output=True, text=True, timeout=30)
    except (OSError, subprocess.SubprocessError):
        pass


def send(title, body, icon="phone"):
    from gi.repository import Gio, GLib
    try:
        bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
        bus.call_sync("org.freedesktop.Notifications", "/org/freedesktop/Notifications",
                      "org.freedesktop.Notifications", "Notify",
                      GLib.Variant("(susssasa{sv}i)", ("Winlux", 0, icon, title, body, [], {}, -1)),
                      GLib.VariantType("(u)"), Gio.DBusCallFlags.NONE, 5000, None)
    except GLib.Error as error:
        print(f"winlux-phone-watch : notification non envoyée ({error.message})", file=sys.stderr)


class Watch:
    def __init__(self, monitor, notify=send, run=subprocess.run, later=None):
        self.monitor, self.notify, self.run = monitor, notify, run
        self.later = later
        self.tries = {}
        self.points = {}   # URI de la racine → dossier enregistré
        monitor.connect("volume-added", lambda _m, volume: self.volume_added(volume))
        monitor.connect("mount-added", lambda _m, mount: self.mount_added(mount))
        monitor.connect("mount-removed", lambda _m, mount: self.mount_removed(mount))
        for mount in monitor.get_mounts():
            self.mount_added(mount, quiet=True)
        for volume in monitor.get_volumes():
            if volume.get_mount() is None:
                self.volume_added(volume)

    @staticmethod
    def root_uri(volume):
        root = volume.get_activation_root()
        return root.get_uri() if root is not None else ""

    def volume_added(self, volume):
        if not is_device(self.root_uri(volume)) or not volume.can_mount():
            return
        self.tries[self.root_uri(volume)] = 0
        self.mount(volume)

    def mount(self, volume):
        from gi.repository import Gio
        volume.mount(Gio.MountMountFlags.NONE, None, None, self.mounted, None)

    def mounted(self, volume, result, _data):
        from gi.repository import GLib
        try:
            volume.mount_finish(result)
        except GLib.Error as error:
            uri = self.root_uri(volume)
            self.tries[uri] = self.tries.get(uri, 0) + 1
            name = volume.get_name() or _t("Téléphone")
            if self.tries[uri] < RETRIES and self.later is not None:
                # Téléphone verrouillé : il demande « Autoriser l'accès ».
                self.later(RETRY_SECONDS, lambda: self.mount(volume))
            else:
                print(f"winlux-phone-watch : {name} : {error.message}", file=sys.stderr)
                self.notify(_t("{name} ne s’ouvre pas", name=name),
                            _t("Déverrouillez le téléphone et autorisez l’accès aux fichiers, "
                               "puis débranchez-le et rebranchez-le."))

    def mount_added(self, mount, quiet=False):
        root = mount.get_root()
        uri = root.get_uri() if root is not None else ""
        if not is_device(uri) or uri in self.points:
            return
        name = mount.get_name() or _t("Téléphone")
        path = root.get_path()  # dossier FUSE de GVFS (gvfsd-fuse)
        letter = register(path, name, run=self.run) if path else ""
        self.points[uri] = path or ""
        if not quiet:
            title = _t("{name} est connecté ({letter})", name=name, letter=letter) if letter \
                else _t("{name} est connecté", name=name)
            self.notify(title, _t("Ouvrez Ce PC dans l’Explorateur de fichiers pour copier vos photos et vos fichiers."))

    def mount_removed(self, mount):
        root = mount.get_root()
        uri = root.get_uri() if root is not None else ""
        path = self.points.pop(uri, None)
        if path:
            unregister(path, run=self.run)


def main(argv):
    import gi
    gi.require_version("Gio", "2.0")
    from gi.repository import Gio, GLib
    if "--help" in argv:
        print(__doc__.strip())
        return 0

    def later(seconds, action):
        GLib.timeout_add_seconds(seconds, lambda: action() and False)

    Watch(Gio.VolumeMonitor.get(), later=later)
    GLib.MainLoop().run()
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
