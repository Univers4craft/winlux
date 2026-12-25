#!/usr/bin/python3
"""Menu contextuel Winlux (GTK), commun à Windows + X, au menu du bureau et à
tout composant qui veut un menu au style de la session (Forgejo #822, #824).

Les menus d'Openbox restaient sombres en thème clair, sans marge ni icône, et
coupaient l'accent des majuscules ; Openbox n'offre aucun réglage pour ça.

Usage :
    winlux-menu [--at pointer|X,Y] [--anchor top-left|bottom-left|bottom-center] [FICHIER.json]

La description du menu (JSON) est lue dans FICHIER, ou sur l'entrée standard :
    {"items": [
        {"label": "Terminal", "command": "winlux-terminal", "icon": "utilities-terminal"},
        {"separator": true},
        {"label": "Arrêter ou se déconnecter", "items": [ ... ]},
        {"label": "Bureau", "action": "show-desktop"},
        {"label": "Coller", "command": "…", "sensitive": false}
    ]}
Les libellés arrivent déjà traduits : ce composant n'a aucun texte à lui.

--at pointer (par défaut) ouvre le menu sous le pointeur ; --at X,Y l'ancre au
point X,Y de l'écran, selon --anchor (coin du menu posé sur ce point).
Un deuxième appel pendant qu'un menu est ouvert le referme (comme Windows + X).
"""
import json
import os
from pathlib import Path
import shlex
import signal
import subprocess
import sys
from string import Template

import gi
gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
from gi.repository import Gdk, GLib, Gtk  # noqa: E402

# Mêmes teintes que le menu Démarrer (contraste vérifié par test-shell-contrast).
PALETTES = {
    "dark": {"bg": "#242238", "fg": "#f7f5ff", "border": "#4f4570", "hover": "#433b60", "dim": "#bdb6da",
             "separator": "#3b3458"},
    "light": {"bg": "#f6f4fc", "fg": "#1f1b2e", "border": "#d3cbee", "hover": "#e4ddf7", "dim": "#5a5374",
              "separator": "#e0daf2"},
}
CSS = Template("""
  menu.winlux-menu, .winlux-menu.menu { background: $bg; border: 1px solid $border; border-radius: 8px; padding: 4px; }
  menu.winlux-menu menuitem { color: $fg; padding: 7px 18px 7px 10px; border-radius: 4px; min-width: 200px; min-height: 20px; }
  menu.winlux-menu menuitem label, menu.winlux-menu menuitem image { color: $fg; -gtk-icon-shadow: none; }
  menu.winlux-menu menuitem:hover { background: $hover; }
  menu.winlux-menu menuitem:disabled label { color: $dim; opacity: 0.6; }
  menu.winlux-menu menuitem arrow { color: $fg; min-width: 16px; min-height: 16px; }
  menu.winlux-menu separator { background: $separator; min-height: 1px; margin: 4px 6px; }
""")
ANCHORS = {"top-left": Gdk.Gravity.NORTH_WEST, "bottom-left": Gdk.Gravity.SOUTH_WEST,
           "bottom-center": Gdk.Gravity.SOUTH}


def dark_theme():
    """Thème sombre : même règle que le menu Démarrer."""
    forced = os.environ.get("GTK_THEME")
    if forced: return "dark" in forced.casefold()
    settings = Gtk.Settings.get_default()
    name = (settings.get_property("gtk-theme-name") or "").casefold()
    if name.startswith("winlux-"): return "-dark" in name
    return bool(settings.get_property("gtk-application-prefer-dark-theme")) or "dark" in name


def lock_path():
    """Fichier du menu ouvert, dans le dossier privé de la session seulement
    (pas de repli dans /tmp, lisible et piégeable par d'autres comptes)."""
    base = os.environ.get("XDG_RUNTIME_DIR")
    if not base: return None
    try:
        info = os.lstat(base)
    except OSError:
        return None
    if not os.path.isdir(base) or os.path.islink(base) or info.st_uid != os.getuid(): return None
    return Path(base) / "winlux-menu.pid"


def close_open_menu():
    """Un menu est déjà ouvert : le refermer et dire oui (bascule)."""
    lock = lock_path()
    if lock is None: return False
    try:
        pid = int(lock.read_text().strip())
        cmdline = Path(f"/proc/{pid}/cmdline").read_bytes()
    except (OSError, ValueError):
        return False
    if pid == os.getpid() or b"winlux-menu" not in cmdline: return False
    try:
        os.kill(pid, signal.SIGTERM)
    except OSError:
        return False
    return True


def run_command(command):
    try:
        subprocess.Popen(shlex.split(command), start_new_session=True,
                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    except (OSError, ValueError) as error:
        print(f"winlux-menu : {command} : {error}", file=sys.stderr)


def show_desktop():
    """Afficher le bureau (_NET_SHOWING_DESKTOP), comme Windows + D."""
    for command in (["wmctrl", "-k", "on"], ["xdotool", "key", "--clearmodifiers", "super+d"]):
        try:
            if subprocess.run(command, timeout=5, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 0:
                return
        except (OSError, subprocess.SubprocessError):
            continue


class Menu:
    def __init__(self, spec):
        self.chosen = None
        self.menu = self.build(spec.get("items", []))
        self.menu.connect("deactivate", self.on_deactivate)

    def build(self, items):
        menu = Gtk.Menu()
        menu.get_style_context().add_class("winlux-menu")
        menu.set_reserve_toggle_size(False)
        for entry in items:
            if entry.get("separator"):
                menu.append(Gtk.SeparatorMenuItem())
                continue
            item = Gtk.MenuItem()
            box = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=10)
            image = Gtk.Image.new_from_icon_name(entry.get("icon") or "", Gtk.IconSize.MENU)
            image.set_pixel_size(16)
            image.set_size_request(16, 16)
            box.pack_start(image, False, False, 0)
            label = Gtk.Label(label=str(entry.get("label", "")), xalign=0)
            box.pack_start(label, True, True, 0)
            item.add(box)
            item.set_sensitive(entry.get("sensitive", True) is not False)
            if isinstance(entry.get("items"), list):
                item.set_submenu(self.build(entry["items"]))
            else:
                item.connect("activate", self.on_activate, entry)
            menu.append(item)
        menu.show_all()
        return menu

    def on_activate(self, _item, entry):
        self.chosen = entry

    def on_deactivate(self, _menu):
        # « activate » de l'entrée arrive après « deactivate » : laisser GTK
        # finir avant d'agir et de quitter.
        GLib.timeout_add(50, self.finish)

    def finish(self):
        entry, self.chosen = self.chosen, None
        if entry:
            if entry.get("action") == "show-desktop": show_desktop()
            elif entry.get("command"): run_command(entry["command"])
        Gtk.main_quit()
        return False

    def popup(self, at, anchor):
        display = Gdk.Display.get_default()
        if at == "pointer":
            _, x, y = display.get_default_seat().get_pointer().get_position()
            gravity = Gdk.Gravity.NORTH_WEST
        else:
            x, y = at
            gravity = ANCHORS.get(anchor, Gdk.Gravity.NORTH_WEST)
        # Fenêtre d'ancrage d'un pixel : un Gtk.Menu a besoin d'une fenêtre.
        self.anchor = Gtk.Window(type=Gtk.WindowType.POPUP)
        self.anchor.set_default_size(1, 1)
        self.anchor.move(x, y)
        Gtk.Widget.set_opacity(self.anchor, 0)
        self.anchor.show()
        self.menu.attach_to_widget(self.anchor, None)
        rect = Gdk.Rectangle()
        rect.x, rect.y, rect.width, rect.height = 0, 0, 1, 1

        def pop(tries=[0]):
            self.menu.popup_at_rect(self.anchor.get_window(), rect, Gdk.Gravity.NORTH_WEST, gravity, None)
            if self.menu.get_visible(): return False
            tries[0] += 1
            if tries[0] > 20: Gtk.main_quit(); return False
            return True  # prise du clavier refusée (touche encore tenue) : réessayer
        GLib.timeout_add(30, pop)


def parse(argv):
    at, anchor, source = "pointer", "top-left", None
    args = list(argv)
    while args:
        arg = args.pop(0)
        if arg == "--at" and args:
            value = args.pop(0)
            if value != "pointer":
                x, y = value.split(",", 1)
                value = (int(x), int(y))
            at = value
        elif arg == "--anchor" and args:
            anchor = args.pop(0)
        elif arg in ("-h", "--help"):
            print(__doc__.strip()); raise SystemExit(0)
        else:
            source = arg
    return at, anchor, source


def main(argv):
    try:
        at, anchor, source = parse(argv[1:])
    except ValueError:
        print(__doc__.strip(), file=sys.stderr); return 2
    if close_open_menu(): return 0
    GLib.set_prgname("winlux-menu")
    try:
        spec = json.loads(Path(source).read_text(encoding="utf-8") if source else sys.stdin.read())
    except (OSError, ValueError) as error:
        print(f"winlux-menu : description illisible : {error}", file=sys.stderr); return 2
    palette = PALETTES["dark" if dark_theme() else "light"]
    provider = Gtk.CssProvider()
    provider.load_from_data(CSS.substitute(palette).encode())
    Gtk.StyleContext.add_provider_for_screen(Gdk.Screen.get_default(), provider,
                                             Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION + 1)
    lock = lock_path()
    if lock is not None:
        try:
            fd = os.open(lock, os.O_WRONLY | os.O_CREAT | os.O_TRUNC | os.O_NOFOLLOW, 0o600)
            with os.fdopen(fd, "w") as out: out.write(str(os.getpid()))
        except OSError:
            lock = None
    # Bascule : le deuxième appel envoie SIGTERM ; le minuteur rend la main à
    # Python pour que le gestionnaire s'exécute même pendant Gtk.main().
    signal.signal(signal.SIGTERM, lambda *_: GLib.idle_add(Gtk.main_quit))
    GLib.timeout_add(200, lambda: True)
    menu = Menu(spec)
    menu.popup(at, anchor)
    Gtk.main()
    try:
        if lock is not None and lock.read_text().strip() == str(os.getpid()): lock.unlink()
    except OSError:
        pass
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
