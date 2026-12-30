#!/usr/bin/python3
"""Capture d'écran (Impr. écran, Windows + Maj + S) pour la session native (#765).

Windows + Maj + S fige l'écran : on encadre une zone à la souris (Entrée prend
tout l'écran, Échap ou le clic droit annule). Impr. écran prend tout l'écran
tout de suite. Dans les deux cas l'image est copiée dans le presse-papiers,
enregistrée dans Images › Captures d'écran, et une notification le dit.

    winlux-snip              encadrer une zone (Windows + Maj + S)
    winlux-snip full         tout l'écran (Impr. écran, Windows + Impr. écran)
    winlux-snip window       la fenêtre active (Alt + Impr. écran, #1474)
    winlux-snip folder       dossier où vont les captures (tests)
    winlux-snip name         nom du prochain fichier (tests)

Le presse-papiers X11 appartient au programme qui l'a rempli : le processus
reste lancé, sans fenêtre, jusqu'à ce qu'un autre programme copie autre chose
(ou au plus 30 minutes), pour que Ctrl + V marche ensuite. Openbox le lance
sans l'attendre. WINLUX_SNIP_NO_WAIT=1 le fait sortir tout de suite (tests).
"""
import os
from pathlib import Path
import subprocess
import sys
import time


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
    "Capture d’écran": ("Screenshot", "Captura de pantalla", "Bildschirmfoto"),
    "Captures d’écran": ("Screenshots", "Capturas de pantalla", "Bildschirmfotos"),
    "Encadrez la zone à capturer · Entrée : tout l’écran · Échap : annuler": (
        "Draw a box around the area · Enter: whole screen · Esc: cancel",
        "Enmarque la zona · Intro: toda la pantalla · Esc: cancelar",
        "Bereich aufziehen · Eingabe: ganzer Bildschirm · Esc: abbrechen"),
    "Capture copiée dans le presse-papiers": (
        "Screenshot copied to the clipboard",
        "Captura copiada en el portapapeles",
        "Bildschirmfoto in die Zwischenablage kopiert"),
    "Enregistrée dans {folder}": ("Saved in {folder}", "Guardada en {folder}", "Gespeichert in {folder}"),
    "Capture impossible": ("Screenshot failed", "No se pudo hacer la captura", "Bildschirmfoto fehlgeschlagen"),
}


def _t(text):
    row = _TR.get(text)
    return row[_COL[_LANG]] if row and _LANG in _COL else text


# ── Fichiers ────────────────────────────────────────────────────────────────

def pictures_dir(home=None):
    """Dossier Images du compte (xdg-user-dirs), « Images » à défaut."""
    home = Path(home or Path.home())
    try:
        for line in (home / ".config/user-dirs.dirs").read_text(encoding="utf-8").splitlines():
            if line.startswith("XDG_PICTURES_DIR="):
                value = line.split("=", 1)[1].strip().strip('"').replace("$HOME", str(home))
                if value and Path(value) != home:
                    return Path(value)
    except OSError:
        pass
    return home / "Images"


def folder(home=None):
    return pictures_dir(home) / _t("Captures d’écran")


def file_name(when=None, existing=()):
    """« Capture d’écran 2026-12-20 221530.png » ; suffixe (2), (3)… si besoin."""
    stamp = time.strftime("%Y-%m-%d %H%M%S", time.localtime(when))
    base = f"{_t('Capture d’écran')} {stamp}"
    name, n = f"{base}.png", 2
    while name in existing:
        name, n = f"{base} ({n}).png", n + 1
    return name


# ── Écran ───────────────────────────────────────────────────────────────────

def _gtk():
    import gi
    gi.require_version("Gtk", "3.0")
    gi.require_version("Gdk", "3.0")
    from gi.repository import Gdk, GLib, Gtk
    return Gdk, GLib, Gtk


def screenshot():
    Gdk, _, _ = _gtk()
    root = Gdk.get_default_root_window()
    return Gdk.pixbuf_get_from_window(root, 0, 0, root.get_width(), root.get_height())


def active_window_box():
    """Cadre de la fenêtre active (bordures comprises), en pixels de l'écran,
    ou None s'il n'y en a pas (#1474)."""
    Gdk, _, _ = _gtk()
    screen = Gdk.Screen.get_default()
    window = screen.get_active_window() if screen is not None else None
    if window is None:
        return None
    frame = window.get_frame_extents()
    return frame.x, frame.y, frame.width, frame.height


def crop(shot, box):
    """Partie de la capture couverte par box, bornée à l'écran ; None si
    rien n'en reste."""
    x, y, width, height = box
    left, top = max(0, x), max(0, y)
    right, bottom = min(shot.get_width(), x + width), min(shot.get_height(), y + height)
    if right <= left or bottom <= top:
        return None
    return shot.new_subpixbuf(left, top, right - left, bottom - top)


def select_region(shot):
    """Écran figé, zone tracée à la souris ; renvoie un GdkPixbuf ou None."""
    Gdk, GLib, Gtk = _gtk()
    window = Gtk.Window(type=Gtk.WindowType.POPUP)
    window.set_title(_t("Capture d’écran"))
    window.move(0, 0)
    window.resize(shot.get_width(), shot.get_height())
    area = Gtk.DrawingArea()
    area.add_events(Gdk.EventMask.POINTER_MOTION_MASK | Gdk.EventMask.BUTTON_PRESS_MASK
                    | Gdk.EventMask.BUTTON_RELEASE_MASK)
    window.add(area)
    state = {"start": None, "end": None, "done": None}

    def rect():
        (x1, y1), (x2, y2) = state["start"], state["end"]
        return min(x1, x2), min(y1, y2), abs(x2 - x1), abs(y2 - y1)

    def draw(_, cr):
        Gdk.cairo_set_source_pixbuf(cr, shot, 0, 0)
        cr.paint()
        cr.set_source_rgba(0, 0, 0, 0.45)
        cr.rectangle(0, 0, shot.get_width(), shot.get_height())
        if state["start"] and state["end"]:
            x, y, w, h = rect()
            cr.rectangle(x, y + h, w, -h)      # sens inverse : la zone reste claire
        cr.fill()
        if state["start"] and state["end"]:
            x, y, w, h = rect()
            cr.set_source_rgb(0.51, 0.47, 0.72)
            cr.set_line_width(2)
            cr.rectangle(x, y, w, h)
            cr.stroke()
        else:
            label = _t("Encadrez la zone à capturer · Entrée : tout l’écran · Échap : annuler")
            cr.set_font_size(16)
            extents = cr.text_extents(label)
            x = (shot.get_width() - extents.width) / 2
            cr.set_source_rgba(0.13, 0.14, 0.19, 0.9)
            cr.rectangle(x - 14, 30, extents.width + 28, 36)
            cr.fill()
            cr.set_source_rgb(0.93, 0.93, 0.96)
            cr.move_to(x, 54)
            cr.show_text(label)

    def pressed(_, event):
        if event.button != 1:
            Gtk.main_quit()
            return
        state["start"] = state["end"] = (int(event.x), int(event.y))

    def moved(_, event):
        if state["start"]:
            state["end"] = (int(event.x), int(event.y))
            area.queue_draw()

    def released(_, event):
        if event.button != 1 or not state["start"]: return
        state["end"] = (int(event.x), int(event.y))
        x, y, w, h = rect()
        if w >= 4 and h >= 4:
            state["done"] = shot.new_subpixbuf(x, y, w, h).copy()
        Gtk.main_quit()

    def key(_, event):
        if event.keyval == Gdk.KEY_Escape:
            Gtk.main_quit()
        elif event.keyval in (Gdk.KEY_Return, Gdk.KEY_KP_Enter):
            state["done"] = shot
            Gtk.main_quit()
        return True

    area.connect("draw", draw)
    area.connect("button-press-event", pressed)
    area.connect("motion-notify-event", moved)
    area.connect("button-release-event", released)
    window.connect("key-press-event", key)
    window.show_all()
    gdk_window = window.get_window()
    gdk_window.set_cursor(Gdk.Cursor.new_from_name(window.get_display(), "crosshair"))
    seat = window.get_display().get_default_seat()
    tries = []

    def grab():
        ok = seat.grab(gdk_window, Gdk.SeatCapabilities.ALL, True, None, None, None, None) == Gdk.GrabStatus.SUCCESS
        tries.append(1)
        return not ok and len(tries) < 20
    if grab(): GLib.timeout_add(50, grab)
    Gtk.main()
    seat.ungrab()
    window.destroy()
    while Gtk.events_pending(): Gtk.main_iteration()
    return state["done"]


def save(pixbuf, home=None):
    target = folder(home)
    target.mkdir(parents=True, exist_ok=True)
    path = target / file_name(existing=set(os.listdir(target)))
    pixbuf.savev(str(path), "png", [], [])
    return path


def notify(title, body):
    """Notification par D-Bus (winlux-notifications), notify-send à défaut."""
    try:
        from gi.repository import Gio, GLib
        bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
        bus.call_sync("org.freedesktop.Notifications", "/org/freedesktop/Notifications",
                      "org.freedesktop.Notifications", "Notify",
                      GLib.Variant("(susssasa{sv}i)", (_t("Capture d’écran"), 0, "applets-screenshooter",
                                                        title, body, [], {}, -1)),
                      None, Gio.DBusCallFlags.NONE, 2000, None)
        return
    except Exception:  # pas de bus ni de serveur de notifications
        pass
    try:
        subprocess.Popen(["notify-send", title, body], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    except OSError:
        pass


def keep_clipboard(pixbuf, seconds=1800):
    """Copie l'image et garde le presse-papiers jusqu'à la copie suivante."""
    Gdk, GLib, Gtk = _gtk()
    clipboard = Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD)
    clipboard.set_image(pixbuf)
    clipboard.store()          # un gestionnaire de presse-papiers peut le reprendre
    if os.environ.get("WINLUX_SNIP_NO_WAIT") == "1":   # tests
        return
    state = {"owner": False}

    def changed(*_):
        # Le premier changement est le nôtre ; le suivant vient d'un autre programme.
        if state["owner"]:
            Gtk.main_quit()
        state["owner"] = True
    clipboard.connect("owner-change", changed)
    GLib.timeout_add_seconds(seconds, Gtk.main_quit)
    Gtk.main()


def main(argv):
    command = argv[1] if len(argv) > 1 else "region"
    if command == "folder":
        print(folder())
        return 0
    if command == "name":
        print(file_name())
        return 0
    if command not in ("region", "full", "window"):
        print(__doc__, file=sys.stderr)
        return 2
    shot = screenshot()
    if shot is None:
        notify(_t("Capture impossible"), "")
        return 1
    if command == "window":
        # Pas de fenêtre active (bureau seul) : tout l'écran.
        box = active_window_box()
        image = (crop(shot, box) if box else None) or shot
    else:
        image = shot if command == "full" else select_region(shot)
    if image is None:
        return 0
    try:
        path = save(image)
    except (OSError, Exception) as error:  # GLib.Error n'hérite pas d'OSError
        notify(_t("Capture impossible"), str(error))
        return 1
    notify(_t("Capture copiée dans le presse-papiers"), _t("Enregistrée dans {folder}").format(folder=path.parent))
    print(path)
    sys.stdout.flush()
    keep_clipboard(image)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
