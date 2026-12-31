#!/usr/bin/python3
"""Barre des tâches de Winlux (#799), sans xfce4-panel.

Un seul programme dessine la barre dans toutes ses formes, d'après les
réglages du compte (Personnalisation > Barre des tâches) :

- taskbar.conf : STYLE (classic, floating, statusbar), SEARCH (box, icon,
  hidden), POSITION (bottom, top, left, right), AUTOHIDE et LABELS (off, on),
  ALIGN (center, left ; à défaut TASKBAR_ALIGN de /etc/winlux/preferences.conf) ;
- appearance.json : thème clair ou sombre, couleur d'accent, taille de la
  barre (panel-size : 32, 40, 48 ou 56).

Contenu, dans l'ordre : bouton Widgets (s'il est activé), Démarrer,
Rechercher, Vue des tâches, fenêtres ouvertes, bouton de l'assistant ; puis
zone de notification, clavier tactile, réseau/son/batterie, heure et cloche.
Les icônes d'état, la recherche et la cloche sont celles que calcule
winlux-tray, l'heure celle de winlux-clock : même apparence, mêmes textes.

La barre réserve sa place à l'écran (fenêtres agrandies au-dessus d'elle),
sauf masquée automatiquement. Un changement de réglage est appliqué à chaud.

  winlux-taskbar            lance la barre (une seule par écran X)
  winlux-taskbar --keep     la lance et la relance si elle s'arrête (session)
  winlux-taskbar --geometry écrit la place prévue de chaque fenêtre (tests)
"""
import importlib.machinery
import importlib.util
import json
import math
import os
from pathlib import Path
import re
import shlex
import subprocess
import sys
import time

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
gi.require_version("GdkPixbuf", "2.0")
from gi.repository import GLib, Gdk, GdkPixbuf, Gio, Gtk  # noqa: E402

HOME = Path(os.environ.get("HOME") or Path.home())
CONFIG = Path(os.environ.get("XDG_CONFIG_HOME") or HOME / ".config")
TASKBAR_CONF = CONFIG / "winlux/taskbar.conf"
APPEARANCE = CONFIG / "winlux/appearance.json"
WIDGETS = CONFIG / "winlux/widgets.json"
ASSISTANT = CONFIG / "winlux/assistant.conf"
PREFERENCES = Path(os.environ.get("WINLUX_CONTROL_ROOT", "") + "/etc/winlux/preferences.conf")
NATIVE = Path(os.environ.get("WINLUX_NATIVE_SHARE", "/usr/share/winlux/native"))
APPLICATIONS = Path(os.environ.get("WINLUX_APPLICATIONS", "/usr/share/applications"))

STYLES = ("classic", "floating", "statusbar")
SEARCHES = ("box", "icon", "hidden")
POSITIONS = ("bottom", "top", "left", "right")
SWITCHES = ("off", "on")
SIZES = (32, 40, 48, 56)
VERTICAL_WIDTH = 76        # barre à gauche ou à droite (#110)
STATUSBAR_HEIGHT = 40      # barre d'état du style « statusbar »
FLOAT_RADIUS = 6           # coins visibles des capsules flottantes (#889) ; 10 px faisait trop rond (#1053)
FLOAT_MARGIN = (1, 8, 4)   # vide transparent autour d'une capsule : haut, côtés, bas
FLOAT_PAD = 2              # fond de capsule au-dessus et au-dessous des boutons : sans lui,
                           # le logo et la zone de recherche touchaient le bord (#1464)
HIDDEN_EDGE = 2            # pixels laissés à l'écran par la barre masquée
HIDE_DELAY = 700           # ms entre la sortie du pointeur et le masquage


# ── Réglages ────────────────────────────────────────────────────────────────

def _lines(path):
    try:
        return path.read_text(encoding="utf-8").splitlines()
    except (OSError, UnicodeDecodeError):
        return []


def _value(lines, key):
    for line in lines:
        name, sep, value = line.partition("=")
        if sep and name.strip() == key:
            return value.strip()
    return None


def preferences():
    """Réglages de la barre du compte ; valeur inconnue = la première permise."""
    own = _lines(TASKBAR_CONF)
    values = {}
    for key, allowed in (("STYLE", STYLES), ("SEARCH", SEARCHES), ("POSITION", POSITIONS),
                         ("AUTOHIDE", SWITCHES), ("LABELS", SWITCHES)):
        value = _value(own, key)
        values[key] = value if value in allowed else allowed[0]
    align = _value(own, "ALIGN")
    if align not in ("center", "left"):
        align = _value(_lines(PREFERENCES), "TASKBAR_ALIGN")
    values["ALIGN"] = align if align in ("center", "left") else "center"
    try:
        appearance = json.loads(APPEARANCE.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        appearance = {}
    if not isinstance(appearance, dict):
        appearance = {}
    try:
        size = int(appearance.get("panel-size", 40))
    except (TypeError, ValueError):
        size = 40
    values["SIZE"] = size if size in SIZES else 40
    values["DARK"] = appearance.get("theme", "dark") != "light"
    accent = str(appearance.get("accent", "#6a3df0"))
    values["ACCENT"] = accent if re.fullmatch(r"#[0-9a-fA-F]{6}", accent) else "#6a3df0"
    # « Afficher la couleur d'accentuation sur Démarrer et la barre » (#1295).
    values["ACCENT_SURFACES"] = appearance.get("accent-surfaces") == "on"
    values["WIDGETS"] = widgets_button()
    values["ASSISTANT"] = assistant_launcher()
    return values


def widgets_button():
    try:
        return bool(json.loads(WIDGETS.read_text(encoding="utf-8")).get("button"))
    except (OSError, ValueError, AttributeError):
        return False


def assistant_launcher():
    """Lanceur de l'assistant IA quand il est épinglé à la barre (#286)."""
    lines = _lines(ASSISTANT)
    if not (_value(lines, "panel_button") or _value(lines, "panel_plugin")):
        return None
    for folder in (HOME / ".local/share/applications", APPLICATIONS):
        candidate = folder / "winlux-assistant.desktop"
        if candidate.is_file():
            return candidate
    return None


def layout(prefs):
    """Fenêtres de la barre : liste de (rôle, forme) ; forme = classic, capsule
    ou strip (barre d'état). Une barre verticale est toujours classique."""
    position, style = prefs["POSITION"], prefs["STYLE"]
    if position in ("left", "right") or style == "classic":
        return [("bar", "classic")]
    if style == "floating":
        return [("main", "capsule"), ("status", "capsule")]
    if position == "top":  # barre d'état en haut : le style revient au flottant
        return [("main", "capsule"), ("status", "capsule")]
    return [("main", "capsule"), ("status", "strip")]


def geometry(prefs, monitor, widths):
    """Place de chaque fenêtre : {rôle: (x, y, largeur, hauteur, bord)}.

    monitor = (x, y, largeur, hauteur) de l'écran principal ; widths = largeur
    naturelle des capsules (rôle → px). bord : côté de l'écran collé."""
    mx, my, mw, mh = monitor
    size, position = prefs["SIZE"], prefs["POSITION"]
    places = {}
    for role, shape in layout(prefs):
        if shape == "classic":
            if position in ("left", "right"):
                x = mx if position == "left" else mx + mw - VERTICAL_WIDTH
                places[role] = (x, my, VERTICAL_WIDTH, mh, position)
            else:
                y = my if position == "top" else my + mh - size
                places[role] = (mx, y, mw, size, position)
        elif shape == "strip":
            places[role] = (mx, my, mw, STATUSBAR_HEIGHT, "top")
        else:
            width = min(widths.get(role, 200), mw)
            edge = "top" if position == "top" else "bottom"
            y = my if edge == "top" else my + mh - size
            if role == "status":
                x = mx + mw - width
            elif prefs["ALIGN"] == "left":
                x = mx
            else:
                x = mx + (mw - width) // 2
            places[role] = (x, y, width, size, edge)
    return places


def struts(place, monitor, screen, autohide):
    """_NET_WM_STRUT_PARTIAL d'une fenêtre de la barre (12 valeurs)."""
    x, y, width, height, edge = place
    sw, sh = screen
    values = [0] * 12
    if autohide:
        return values
    if edge == "bottom":
        values[3] = sh - y
        values[10], values[11] = x, x + width - 1
    elif edge == "top":
        values[2] = y + height
        values[8], values[9] = x, x + width - 1
    elif edge == "left":
        values[0] = x + width
        values[4], values[5] = y, y + height - 1
    elif edge == "right":
        values[1] = sw - x
        values[6], values[7] = y, y + height - 1
    return values


# ── Couleurs ────────────────────────────────────────────────────────────────

def mix(color, other, amount):
    a = [int(color[i:i + 2], 16) for i in (1, 3, 5)]
    b = [int(other[i:i + 2], 16) for i in (1, 3, 5)]
    return "#" + "".join(f"{round(x + (y - x) * amount):02x}" for x, y in zip(a, b))


def luminance(color):
    """Luminance relative WCAG d'une couleur #rrggbb."""
    def channel(value):
        value /= 255
        return value / 12.92 if value <= 0.03928 else ((value + 0.055) / 1.055) ** 2.4
    r, g, b = (channel(int(color[i:i + 2], 16)) for i in (1, 3, 5))
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def accent_surface(accent, ceiling=0.06):
    """Teinte foncée de l'accent pour une surface (#1295) : assez sombre pour
    que le texte blanc dépasse 7:1, quelle que soit la couleur choisie."""
    amount = 0.5
    shade = mix(accent, "#000000", amount)
    while luminance(shade) > ceiling and amount < 0.95:
        amount += 0.05
        shade = mix(accent, "#000000", amount)
    return shade


def palette(dark, accent, surfaces=False):
    """Couleurs de la barre (#703) : sombre ou claire, repères à l'accent ;
    teinte foncée de l'accent quand il est demandé sur la barre (#1295)."""
    if surfaces:
        colors = dict(bar=accent_surface(accent), fg="#ffffff", hover="rgba(255,255,255,0.12)",
                      active="rgba(255,255,255,0.18)", dot="#d8d2e6", line="rgba(255,255,255,0.12)",
                      line_rgb=(1, 1, 1, 0.12))
        colors["mark"] = mix(accent, "#ffffff", 0.45)
        return colors
    if dark:
        colors = dict(bar="#1c1a26", fg="#f3f0fa", hover="rgba(255,255,255,0.08)",
                      active="rgba(255,255,255,0.12)", dot="#9a93ad", line="rgba(255,255,255,0.09)",
                      line_rgb=(1, 1, 1, 0.09))
        colors["mark"] = mix(accent, "#ffffff", 0.45)
    else:
        colors = dict(bar="#f3f0f9", fg="#1d1a24", hover="rgba(0,0,0,0.05)",
                      active="rgba(255,255,255,0.95)", dot="#8c8698", line="rgba(0,0,0,0.10)",
                      line_rgb=(0, 0, 0, 0.10))
        colors["mark"] = accent
    return colors


def margin(size):
    """Vide vertical autour des boutons : la surface de survol fait size - 2 × margin."""
    return 2 if size <= 32 else 4


def css(prefs):
    colors = palette(prefs["DARK"], prefs["ACCENT"], prefs.get("ACCENT_SURFACES", False))
    edge = margin(prefs["SIZE"])
    top, _side, bottom = FLOAT_MARGIN
    top, bottom = top + FLOAT_PAD, bottom + FLOAT_PAD
    capsule = (bottom, top) if prefs["POSITION"] == "top" else (top, bottom)
    return f"""
.winlux-taskbar {{ background: transparent; color: {colors['fg']}; }}
.winlux-taskbar label {{ color: {colors['fg']}; text-shadow: none; }}
.winlux-taskbar button {{ background: transparent; background-image: none; border: 0; border-radius: 6px;
  margin: {edge}px 1px; padding: 0 6px; box-shadow: none; text-shadow: none;
  min-width: 0; min-height: 0; }}
.winlux-taskbar.vertical button {{ margin: 1px {edge}px; padding: 4px 0; min-height: 44px; }}
.winlux-taskbar button:hover {{ background-color: {colors['hover']}; }}
.winlux-taskbar button:active, .winlux-taskbar button:checked {{ background-color: {colors['active']}; }}
.winlux-taskbar button.task {{ padding: 0 2px; margin: {edge}px 2px;
  background-image: linear-gradient({colors['dot']}, {colors['dot']}); background-size: 6px 3px;
  background-position: 50% 100%; background-repeat: no-repeat; }}
.winlux-taskbar.capsule button, .winlux-taskbar.capsule button.task {{ margin-top: {capsule[0]}px; margin-bottom: {capsule[1]}px; }}
.winlux-taskbar.vertical button.task {{ margin: 2px {edge}px; padding: 2px 0; min-height: 52px; }}
.winlux-taskbar button.task.labelled {{ padding: 0 8px 0 6px; }}
.winlux-taskbar button.task:checked {{ background-color: {colors['active']};
  background-image: linear-gradient({colors['mark']}, {colors['mark']}); background-size: 16px 3px; }}
.winlux-taskbar button.clock label {{ min-width: 80px; padding: 0 4px; }}
.winlux-taskbar.vertical button.clock label {{ min-width: 0; padding: 0; font-size: 90%; }}
.winlux-taskbar button.tray-arrow {{ padding: 0 2px; }}
"""


# ── Contenu calculé par winlux-tray et winlux-clock ─────────────────────────

def _tray_module():
    for candidate in (os.environ.get("WINLUX_TRAY_PROGRAM"), "/usr/lib/winlux/winlux-tray",
                      str(Path(__file__).resolve().with_name("winlux-tray.py"))):
        if candidate and Path(candidate).is_file():
            loader = importlib.machinery.SourceFileLoader("winlux_tray", candidate)
            spec = importlib.util.spec_from_loader("winlux_tray", loader)
            module = importlib.util.module_from_spec(spec)
            try:
                loader.exec_module(module)
                return module
            except Exception as error:  # barre sans icônes d'état plutôt que pas de barre
                print("winlux-tray illisible :", error, file=sys.stderr)
    return None


TRAY = _tray_module()


def genmon(text):
    """Sortie genmon → dict (img, txt, tool, click, txtclick)."""
    found = {}
    for tag in ("img", "txt", "tool", "click", "txtclick"):
        match = re.search(rf"<{tag}>(.*?)</{tag}>", text or "", re.S)
        if match:
            found[tag] = match.group(1)
    return found


def tray_render(kind):
    if TRAY is None:
        return {}
    try:
        return genmon(TRAY.render(kind) or "")
    except Exception as error:
        print(f"winlux-tray {kind} :", error, file=sys.stderr)
        return {}


def command_output(argv):
    try:
        return genmon(subprocess.run(argv, capture_output=True, text=True, timeout=10).stdout)
    except (OSError, subprocess.SubprocessError):
        return {}


def unescape(text):
    return (text or "").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", '"').replace("&#x27;", "'").replace("&amp;", "&")


def spawn(command):
    if not command:
        return
    try:
        argv = shlex.split(unescape(command))
        subprocess.Popen(argv, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                         start_new_session=True)
    except (OSError, ValueError) as error:
        print("lancement impossible :", command, error, file=sys.stderr)


def desktop_entry(path):
    """(Exec sans codes %, Icon, Name) d'un lanceur .desktop."""
    exec_line = icon = name = ""
    section = ""
    for line in _lines(Path(path)):
        if line.startswith("["):
            section = line.strip()
            continue
        if section != "[Desktop Entry]":
            continue
        key, _, value = line.partition("=")
        if key == "Exec" and not exec_line:
            exec_line = re.sub(r"\s*%[a-zA-Z]", "", value).strip()
        elif key == "Icon" and not icon:
            icon = value.strip()
        elif key == "Name" and not name:
            name = value.strip()
    return exec_line, icon, name


def load_icon(name, size):
    """Pixbuf d'une icône (chemin ou nom du thème) à size px de haut."""
    if not name:
        return None
    try:
        if name.startswith("/"):
            return GdkPixbuf.Pixbuf.new_from_file_at_scale(name, size, size, True)
        theme = Gtk.IconTheme.get_default()
        return theme.load_icon(name, size, Gtk.IconLookupFlags.FORCE_SIZE)
    except GLib.Error:
        return None


def natural_image(path):
    """Image d'un greffon à sa taille naturelle (comme genmon)."""
    try:
        return GdkPixbuf.Pixbuf.new_from_file(path)
    except GLib.Error:
        return None


# ── Éléments de la barre ────────────────────────────────────────────────────

class Item(Gtk.Button):
    """Bouton de la barre : image ou texte, infobulle, commande au clic."""

    fit_width = None   # barre verticale : image réduite à sa largeur
    fit_height = None  # capsule : image réduite à la hauteur des boutons

    def __init__(self, name):
        super().__init__()
        self.set_name(name)
        self.get_style_context().add_class(name)
        self.set_relief(Gtk.ReliefStyle.NONE)
        self.set_can_focus(False)
        self.command = None
        self.max_width = Item.fit_width
        self.max_height = Item.fit_height
        self.connect("clicked", lambda _button: spawn(self.command))

    def show_genmon(self, data):
        # Visibilité tenue ici (un greffon vide reste caché après show_all).
        self.set_no_show_all(True)
        child = self.get_child()
        if "img" in data:
            pixbuf = natural_image(data["img"])
            if pixbuf is None:
                self.hide()
                return
            if self.max_width and pixbuf.get_width() > self.max_width:
                height = max(1, round(pixbuf.get_height() * self.max_width / pixbuf.get_width()))
                pixbuf = pixbuf.scale_simple(self.max_width, height, GdkPixbuf.InterpType.BILINEAR)
            if self.max_height and pixbuf.get_height() > self.max_height:
                width = max(1, round(pixbuf.get_width() * self.max_height / pixbuf.get_height()))
                pixbuf = pixbuf.scale_simple(width, self.max_height, GdkPixbuf.InterpType.BILINEAR)
            if not isinstance(child, Gtk.Image):
                if child:
                    self.remove(child)
                child = Gtk.Image()
                self.add(child)
            child.set_from_pixbuf(pixbuf)
        elif data.get("txt"):
            if not isinstance(child, Gtk.Label):
                if child:
                    self.remove(child)
                child = Gtk.Label()
                child.set_justify(Gtk.Justification.CENTER)
                self.add(child)
            child.set_markup(data["txt"])
        else:
            self.hide()
            return
        tooltip = unescape(data.get("tool", ""))
        self.set_tooltip_text(tooltip or None)
        self.command = data.get("click") or data.get("txtclick")
        child.show()
        self.show()


class Launcher(Item):
    def __init__(self, name, desktop, size, fallback_icon=None):
        super().__init__(name)
        exec_line, icon, label = desktop_entry(desktop) if desktop else ("", "", "")
        self.command = exec_line
        pixbuf = load_icon(icon or fallback_icon, size) or load_icon(fallback_icon, size)
        self.add(Gtk.Image.new_from_pixbuf(pixbuf) if pixbuf else Gtk.Label(label=label or name))
        self.set_tooltip_text(label or None)


# ── Applications épinglées (#1336) ─────────────────────────────────────────

PINS_FILE = CONFIG / "winlux/taskbar-pins"

# Menu d'un bouton d'application : texte français, puis anglais, espagnol,
# allemand (même règle que BAR_MENU).
TASK_TEXTS = {
    "pin": ("Épingler à la barre des tâches", ("Pin to taskbar", "Anclar a la barra de tareas", "An Taskleiste anheften")),
    "unpin": ("Détacher de la barre des tâches", ("Unpin from taskbar", "Desanclar de la barra de tareas",
                                                   "Von Taskleiste lösen")),
    "close": ("Fermer la fenêtre", ("Close window", "Cerrar ventana", "Fenster schließen")),
    "close_all": ("Fermer toutes les fenêtres", ("Close all windows", "Cerrar todas las ventanas", "Alle Fenster schließen")),
}


def task_text(key):
    french, others = TASK_TEXTS[key]
    return bar_text(french, others)


def valid_pin(value):
    return bool(re.fullmatch(r"[A-Za-z0-9._+-]+\.desktop", value or ""))


def read_pins(path=None):
    """Lanceurs épinglés (identifiants .desktop), dans l'ordre, sans doublon."""
    try:
        lines = (path or PINS_FILE).read_text(encoding="utf-8").splitlines()
    except (OSError, UnicodeDecodeError):
        return []
    pins = []
    for line in lines:
        line = line.strip()
        if valid_pin(line) and line not in pins:
            pins.append(line)
    return pins


def write_pins(pins, path=None):
    path = path or PINS_FILE
    try:
        path.parent.mkdir(parents=True, exist_ok=True)
        temporary = path.with_name(path.name + ".tmp")
        temporary.write_text("".join(pin + "\n" for pin in pins if valid_pin(pin)), encoding="utf-8")
        os.replace(temporary, path)
    except OSError as error:
        print("épinglage non enregistré :", error, file=sys.stderr)


def task_order(pins, windows):
    """Ordre des boutons : chaque application épinglée à sa place (ses
    fenêtres ouvertes, sinon son lanceur), puis les autres fenêtres.
    windows : [(clé, identifiant .desktop ou None)] → [("pin", id) | ("window", clé)]."""
    order = []
    used = set()
    for pin in pins:
        mine = [key for key, app in windows if app == pin]
        if mine:
            order += [("window", key) for key in mine]
            used.update(mine)
        else:
            order.append(("pin", pin))
    order += [("window", key) for key, _app in windows if key not in used]
    return order


def task_menu(app_name, pinned, windows):
    """Entrées du menu d'un bouton : [(clé d'action, libellé)] ; None = séparateur."""
    items = []
    if app_name:
        items.append(("launch", app_name))
        items.append(("unpin" if pinned else "pin", task_text("unpin" if pinned else "pin")))
    if windows:
        items.append(None)
        items.append(("close", task_text("close" if windows == 1 else "close_all")))
    return items


def desktop_id_for(instance, group, entries):
    """Lanceur d'une fenêtre : StartupWMClass (instance, puis classe), sinon
    <nom>.desktop ; None pour une fenêtre sans lanceur connu."""
    names = [name for name in (instance, group) if name]
    declared = {}
    for entry in entries:
        value = getattr(entry, "get_startup_wm_class", lambda: None)()
        if value:
            declared.setdefault(value, entry.get_id())
    for name in names:
        if declared.get(name):
            return declared[name]
    ids = {entry.get_id() for entry in entries if entry.get_id()}
    for name in names:
        for candidate in (name + ".desktop", name.lower() + ".desktop"):
            if candidate in ids:
                return candidate
    return None


def start_launcher():
    """Lanceur de Démarrer : l'icône choisie dans Personnalisation, sinon celle de Winlux."""
    own = HOME / ".local/share/winlux/start/winlux-start.desktop"
    return own if own.is_file() else APPLICATIONS / "winlux-start.desktop"


class Tasks(Gtk.Box):
    """Boutons des fenêtres ouvertes (EWMH, par libwnck)."""

    def __init__(self, prefs, vertical, inner):
        super().__init__(orientation=Gtk.Orientation.VERTICAL if vertical else Gtk.Orientation.HORIZONTAL)
        self.prefs = prefs
        self.vertical = vertical
        self.inner = inner
        self.icon = max(16, inner - 4)
        self.buttons = {}
        self.apps = {}
        self.infos = {}
        self.entries = None
        self.entries_at = 0.0
        self.pins_monitor = None
        self.wnck = None
        self.handlers = []
        try:
            gi.require_version("Wnck", "3.0")
            from gi.repository import Wnck
            self.wnck = Wnck
        except (ImportError, ValueError):
            print("libwnck absente : pas de boutons de fenêtres", file=sys.stderr)
            return
        Wnck.set_client_type(Wnck.ClientType.PAGER)
        self.screen = Wnck.Screen.get_default()
        if self.screen is None:
            return
        self.screen.force_update()
        for signal in ("window-opened", "window-closed", "active-window-changed", "active-workspace-changed"):
            self.handlers.append(self.screen.connect(signal, lambda *_args: self.refresh()))
        self.connect("destroy", self.disconnect_all)
        # Épinglage fait ailleurs (menu Démarrer, autre barre) : relu ici.
        try:
            PINS_FILE.parent.mkdir(parents=True, exist_ok=True)
            self.pins_monitor = Gio.File.new_for_path(str(PINS_FILE)).monitor_file(Gio.FileMonitorFlags.NONE, None)
            self.pins_monitor.connect("changed", lambda *_args: GLib.idle_add(self.refresh) and None)
        except (OSError, GLib.Error):
            self.pins_monitor = None
        self.refresh()

    def disconnect_all(self, *_args):
        for handler in self.handlers:
            try:
                self.screen.disconnect(handler)
            except (TypeError, AttributeError):
                pass
        self.handlers = []
        for button in self.buttons.values():
            for window, handler in button.watching:
                try:
                    window.disconnect(handler)
                except TypeError:
                    pass

    def wanted(self):
        Wnck = self.wnck
        workspace = self.screen.get_active_workspace()
        found = []
        for window in self.screen.get_windows():
            if window.is_skip_tasklist():
                continue
            if window.get_window_type() not in (Wnck.WindowType.NORMAL, Wnck.WindowType.DIALOG,
                                                Wnck.WindowType.UTILITY):
                continue
            if workspace is not None and not window.is_pinned() and window.get_workspace() not in (None, workspace):
                continue
            found.append(window)
        return found

    def app_of(self, window):
        """Identifiant .desktop de l'application d'une fenêtre (mis en cache)."""
        xid = window.get_xid()
        if xid not in self.apps:
            # Liste des lanceurs relue au plus toutes les 30 s (logiciel
            # installé entre-temps), seulement pour une nouvelle fenêtre.
            if self.entries is None or time.monotonic() - self.entries_at > 30:
                self.entries = Gio.AppInfo.get_all()
                self.entries_at = time.monotonic()
            instance = getattr(window, "get_class_instance_name", lambda: None)()
            self.apps[xid] = desktop_id_for(instance, window.get_class_group_name(), self.entries)
        return self.apps[xid]

    def refresh(self):
        if self.wnck is None:
            return False
        windows = self.wanted()
        by_xid = {window.get_xid(): window for window in windows}
        self.apps = {xid: app for xid, app in self.apps.items() if xid in by_xid}
        pins = [pin for pin in read_pins() if self.pin_info(pin) is not None]
        order = task_order(pins, [(xid, self.app_of(window)) for xid, window in by_xid.items()])
        keys = [key if kind == "window" else "pin:" + key for kind, key in order]
        for key in list(self.buttons):
            if key not in keys:
                button = self.buttons.pop(key)
                for window, handler in button.watching:
                    try:
                        window.disconnect(handler)
                    except TypeError:
                        pass
                button.destroy()
        active = self.screen.get_active_window()
        for index, (kind, key) in enumerate(order):
            name = key if kind == "window" else "pin:" + key
            button = self.buttons.get(name)
            if button is None:
                button = self.make_button(by_xid[key]) if kind == "window" else self.make_pin(key)
                self.buttons[name] = button
                self.pack_start(button, False, False, 0)
            self.reorder_child(button, index)
            if kind == "window":
                self.update_button(button, by_xid[key], active)
        self.show_all()
        return False

    def pin_info(self, desktop_id):
        if desktop_id not in self.infos:
            try:
                self.infos[desktop_id] = Gio.DesktopAppInfo.new(desktop_id)
            except TypeError:
                self.infos[desktop_id] = None
        return self.infos[desktop_id]

    def make_pin(self, desktop_id):
        """Lanceur d'une application épinglée sans fenêtre ouverte."""
        info = self.pin_info(desktop_id)
        button = Gtk.Button()
        button.set_relief(Gtk.ReliefStyle.NONE)
        button.set_can_focus(False)
        for name in ("task", "pinned"):
            button.get_style_context().add_class(name)
        image = Gtk.Image()
        icon = info.get_icon()
        if icon is not None:
            image.set_from_gicon(icon, Gtk.IconSize.LARGE_TOOLBAR)
            image.set_pixel_size(self.icon)
        button.add(image)
        button.set_size_request(-1 if self.vertical else self.inner + 6, self.inner)
        button.set_tooltip_text(info.get_display_name() or None)
        button.window = None
        button.desktop_id = desktop_id
        button.watching = []
        button.connect("clicked", lambda *_args: self.launch(desktop_id))
        button.connect("button-press-event", self.on_press)
        return button

    def launch(self, desktop_id):
        info = self.pin_info(desktop_id)
        if info is None:
            return
        try:
            info.launch([], Gdk.Display.get_default().get_app_launch_context())
        except GLib.Error as error:
            print("lancement impossible :", desktop_id, error.message, file=sys.stderr)

    def toggle_pin(self, desktop_id):
        pins = read_pins()
        write_pins([pin for pin in pins if pin != desktop_id] if desktop_id in pins else pins + [desktop_id])
        GLib.idle_add(self.refresh)

    def show_menu(self, button, event):
        """Menu Winlux d'un bouton (#1336) : l'application (nouvelle fenêtre),
        épingler ou détacher, fermer ; plus le menu brut du gestionnaire."""
        window = button.window
        desktop_id = button.desktop_id if window is None else self.app_of(window)
        info = self.pin_info(desktop_id) if desktop_id else None
        same = [other for other in self.wanted() if desktop_id and self.app_of(other) == desktop_id] \
            if window is not None else []
        if window is not None and not same:
            same = [window]
        menu = Gtk.Menu()
        actions = {
            "launch": lambda: self.launch(desktop_id),
            "pin": lambda: self.toggle_pin(desktop_id),
            "unpin": lambda: self.toggle_pin(desktop_id),
            "close": lambda: [other.close(Gtk.get_current_event_time()) for other in same],
        }
        for entry in task_menu(info.get_display_name() if info else None, desktop_id in read_pins(), len(same)):
            if entry is None:
                menu.append(Gtk.SeparatorMenuItem())
                continue
            key, label = entry
            item = Gtk.MenuItem(label=label)
            item.connect("activate", lambda _item, run=actions[key]: run())
            menu.append(item)
        if not menu.get_children():
            return False
        menu.attach_to_widget(button, None)
        menu.show_all()
        menu.popup_at_widget(button, Gdk.Gravity.NORTH, Gdk.Gravity.SOUTH, event)
        button.menu = menu
        return True

    def make_button(self, window):
        button = Gtk.ToggleButton()
        button.set_relief(Gtk.ReliefStyle.NONE)
        button.set_can_focus(False)
        button.get_style_context().add_class("task")
        box = Gtk.Box(spacing=6)
        button.image = Gtk.Image()
        box.pack_start(button.image, True, True, 0)
        button.label = None
        if self.prefs["LABELS"] == "on" and not self.vertical:
            button.get_style_context().add_class("labelled")
            box.set_child_packing(button.image, False, False, 0, Gtk.PackType.START)
            button.label = Gtk.Label(xalign=0)
            button.label.set_ellipsize(3)  # Pango.EllipsizeMode.END
            button.label.set_max_width_chars(18)
            box.pack_start(button.label, True, True, 0)
        button.add(box)
        side = self.inner
        if self.vertical:
            button.set_size_request(-1, side)
        else:
            button.set_size_request(-1 if button.label else side + 6, side)
        button.window = window
        button.updating = False
        button.connect("button-press-event", self.on_press)
        button.connect("toggled", self.on_toggled)
        button.watching = [(window, window.connect(signal, lambda *_args: self.update_button(
            button, window, self.screen.get_active_window()))) for signal in ("name-changed", "icon-changed", "state-changed")]
        return button

    def launcher_pixbuf(self, desktop_id):
        """Icône du lanceur .desktop d'une application, à la taille des boutons."""
        info = self.pin_info(desktop_id) if desktop_id else None
        icon = info.get_icon() if info is not None else None
        if icon is None:
            return None
        found = Gtk.IconTheme.get_default().lookup_by_gicon(icon, self.icon, Gtk.IconLookupFlags.FORCE_SIZE)
        try:
            return found.load_icon() if found is not None else None
        except GLib.Error:
            return None

    def window_pixbuf(self, window):
        """Icône d'une fenêtre (#1326). Celle que la fenêtre publie, sauf si
        elle n'en a pas (icône de secours de libwnck : le « X » générique) ou
        si son lanceur demande la sienne (X-Winlux-TaskbarIcon=launcher, par
        exemple le Terminal, dont xterm ne publie qu'une icône X11)."""
        pixbuf = window.get_icon()
        fallback = getattr(window, "get_icon_is_fallback", lambda: False)()
        desktop_id = self.app_of(window)
        info = self.pin_info(desktop_id) if desktop_id else None
        wants_launcher = info is not None and info.get_string("X-Winlux-TaskbarIcon") == "launcher"
        if pixbuf is None or fallback or wants_launcher:
            own = self.launcher_pixbuf(desktop_id)
            if own is not None:
                return own
        return pixbuf

    def update_button(self, button, window, active):
        pixbuf = self.window_pixbuf(window)
        if pixbuf is not None and pixbuf.get_height() != self.icon:
            pixbuf = pixbuf.scale_simple(self.icon, self.icon, GdkPixbuf.InterpType.BILINEAR)
        button.image.set_from_pixbuf(pixbuf)
        title = window.get_name() or ""
        button.set_tooltip_text(title or None)
        if button.label is not None:
            button.label.set_text(title)
        button.updating = True
        button.set_active(active is not None and active.get_xid() == window.get_xid() and not window.is_minimized())
        button.updating = False

    def on_toggled(self, button):
        if button.updating:
            return
        window = button.window
        stamp = Gtk.get_current_event_time() or int(time.monotonic() * 1000) & 0xFFFFFFFF
        active = self.screen.get_active_window()
        if active is not None and active.get_xid() == window.get_xid() and not window.is_minimized():
            window.minimize()
        else:
            workspace = window.get_workspace()
            if workspace is not None and workspace != self.screen.get_active_workspace():
                workspace.activate(stamp)
            window.activate(stamp)
        GLib.idle_add(self.refresh)

    def on_press(self, button, event):
        if event.button == 3:
            return self.show_menu(button, event)
        if event.button == 2 and button.window is not None:
            button.window.close(Gtk.get_current_event_time())
            return True
        return False


class Clock(Item):
    """Heure et date de winlux-clock, recalculées au changement de minute
    (et au changement de langue ou de format), pas toutes les 2 s."""

    def __init__(self):
        super().__init__("clock")
        self.timer = None
        self.connect("destroy", lambda *_args: self.timer and GLib.source_remove(self.timer))
        self.refresh()

    def refresh(self):
        program = "/usr/bin/winlux-clock"
        if not Path(program).exists():
            program = str(Path(__file__).resolve().with_name("winlux-clock.sh"))
        self.show_genmon(command_output(["sh", program] if program.endswith(".sh") else [program]))
        if self.timer:
            GLib.source_remove(self.timer)
        delay = 60 - time.localtime().tm_sec + 0.2
        self.timer = GLib.timeout_add(int(delay * 1000), self.tick)
        return False

    def tick(self):
        self.timer = None
        self.refresh()
        return False


class Served(Item):
    """Greffon calculé par winlux-tray (status, search, notifications, osk)."""

    def __init__(self, kind, period, watch=None):
        super().__init__(kind)
        self.kind = kind
        self.period = period
        self.watch = watch
        self.last = None
        self.refresh(force=True)
        self.timer = GLib.timeout_add(period, self.refresh)
        self.connect("destroy", lambda *_args: GLib.source_remove(self.timer))

    def refresh(self, force=False):
        key = self.watch() if self.watch else None
        now = time.monotonic()
        # Sans signal de changement (pas de pactl ou de nmcli), recalcul toutes
        # les 10 s seulement : le calcul lance des programmes.
        stale = key is None and now - getattr(self, "rendered", 0) >= (10 if self.watch else self.period / 1000)
        if force or stale or (key is not None and key != self.last):
            self.last = key
            self.rendered = now
            data = tray_render(self.kind)
            if data:
                self.show_genmon(data)
            else:
                self.hide()
        return True


class Changes:
    """Changements qui touchent l'état réseau/son/batterie (sans relancer de programme)."""

    def __init__(self):
        self.audio = self.network = None
        if TRAY is not None and hasattr(TRAY, "_Lines"):
            try:
                self.audio = TRAY._Lines(["pactl", "subscribe"],
                                         lambda line: re.search(r" on (sink|server|card) ", line + " ") is not None)
                self.network = TRAY._Lines(["nmcli", "monitor"])
            except Exception:
                self.audio = self.network = None
        self.ticks = 0

    def status(self):
        self.ticks += 1
        if self.audio is None or self.network is None or TRAY is None:
            return None
        for watcher in (self.audio, self.network):
            try:
                watcher.poll()
            except Exception:
                return None
        if not (self.audio.ok and self.network.ok):
            return None
        # Recalcul de sûreté toutes les 60 s, comme le service résident.
        return self.audio.version, self.network.version, TRAY._status_signature(), self.ticks // 20

    def close(self):
        for watcher in (self.audio, self.network):
            if watcher is not None:
                try:
                    watcher.close()
                except Exception:
                    pass


class Notifications(Served):
    def __init__(self):
        state = Path(os.environ.get("XDG_STATE_HOME") or HOME / ".local/state") / "winlux/notifications-nouvelles"
        super().__init__("notifications", 1000, lambda: (_lines(state), self_lang()))


def self_lang():
    return os.environ.get("WINLUX_LANG", ""), tuple(_lines(Path("/etc/winlux/locale.conf")))


class Widgets(Item):
    def __init__(self):
        super().__init__("widgets")
        self.refresh()
        self.timer = GLib.timeout_add_seconds(600, self.refresh)
        self.connect("destroy", lambda *_args: GLib.source_remove(self.timer))

    def refresh(self):
        program = "/usr/bin/winlux-widgets"
        argv = [program, "--tray"] if Path(program).exists() else [sys.executable, str(Path(__file__).resolve().with_name("winlux-widgets.py")), "--tray"]
        self.show_genmon(command_output(argv))
        return True


# ── Zone de notification (XEmbed) ───────────────────────────────────────────

class Tray(Gtk.Box):
    """Gestionnaire _NET_SYSTEM_TRAY : les icônes des programmes Linux et des .exe.

    Les icônes rangées derrière la flèche (#927) se déplient dans la barre au
    clic sur la flèche, comme avant."""

    def __init__(self, prefs, vertical, size):
        super().__init__(orientation=Gtk.Orientation.VERTICAL if vertical else Gtk.Orientation.HORIZONTAL, spacing=2)
        self.size = size
        self.icons = {}
        self.xlib = None
        self.manager = None
        self.arrow = Gtk.ToggleButton()
        self.arrow.set_relief(Gtk.ReliefStyle.NONE)
        self.arrow.set_can_focus(False)
        self.arrow.get_style_context().add_class("tray-arrow")
        self.arrow.add(Gtk.Image.new_from_icon_name("pan-up-symbolic" if not vertical else "pan-start-symbolic",
                                                    Gtk.IconSize.MENU))
        self.arrow.connect("toggled", lambda *_args: self.arrange())
        # Une seule boîte : déplacer un Gtk.Socket d'une boîte à l'autre
        # couperait l'incrustation XEmbed ; les icônes rangées sont seulement
        # masquées, et réapparaissent au clic sur la flèche.
        self.box = Gtk.Box(orientation=self.get_orientation(), spacing=2)
        self.pack_start(self.arrow, False, False, 0)
        self.pack_start(self.box, False, False, 0)
        self.set_no_show_all(True)
        self.arrow.set_no_show_all(True)
        self.box.show()
        self.connect("destroy", self.stop)
        if os.environ.get("WINLUX_TASKBAR_TRAY", "1") != "0":
            GLib.idle_add(self.start)

    def hidden_names(self):
        if TRAY is not None and hasattr(TRAY, "overflow_list"):
            try:
                return {item["name"] for item in TRAY.overflow_list() if item.get("hidden")}
            except Exception:
                return set()
        return set()

    def start(self):
        try:
            from Xlib import X, Xatom, display, protocol
        except ImportError:
            print("python3-xlib absent : pas de zone de notification", file=sys.stderr)
            return False
        self.X, self.Xatom, self.protocol = X, Xatom, protocol
        try:
            self.xlib = display.Display()
        except Exception as error:
            print("zone de notification :", error, file=sys.stderr)
            return False
        screen = self.xlib.screen()
        number = self.xlib.get_default_screen()
        self.selection = self.xlib.intern_atom(f"_NET_SYSTEM_TRAY_S{number}")
        if self.xlib.get_selection_owner(self.selection) != X.NONE:
            print("une autre zone de notification est déjà active", file=sys.stderr)
            return False
        self.opcode = self.xlib.intern_atom("_NET_SYSTEM_TRAY_OPCODE")
        self.manager = screen.root.create_window(-1, -1, 1, 1, 0, screen.root_depth,
                                                 event_mask=X.PropertyChangeMask | X.StructureNotifyMask)
        self.manager.change_property(self.xlib.intern_atom("_NET_SYSTEM_TRAY_ORIENTATION"), Xatom.CARDINAL, 32,
                                     [1 if self.get_orientation() == Gtk.Orientation.VERTICAL else 0])
        # Les icônes doivent être créées avec le visuel de la barre (32 bits,
        # transparent) : un fond « parent-relative » d'une autre profondeur est
        # refusé par X, et l'icône repartait puis revenait sans fin.
        visual = self.rgba_visual(screen)
        if visual:
            self.manager.change_property(self.xlib.intern_atom("_NET_SYSTEM_TRAY_VISUAL"), Xatom.VISUALID, 32, [visual])
        self.manager.set_selection_owner(self.selection, X.CurrentTime)
        self.xlib.flush()
        if self.xlib.get_selection_owner(self.selection) != self.manager:
            return False
        event = protocol.event.ClientMessage(window=screen.root, client_type=self.xlib.intern_atom("MANAGER"),
                                             data=(32, [X.CurrentTime, self.selection, self.manager.id, 0, 0]))
        screen.root.send_event(event, event_mask=X.StructureNotifyMask)
        self.xlib.flush()
        self.watch = GLib.io_add_watch(self.xlib.fileno(), GLib.IO_IN, self.on_x)
        return False

    def rgba_visual(self, screen):
        toplevel = self.get_toplevel()
        visual = toplevel.get_visual() if toplevel is not None else None
        if visual is None or visual.get_depth() != 32:
            return None
        for depth in screen.allowed_depths:
            if depth.depth == 32:
                for candidate in depth.visuals:
                    if candidate.visual_class == self.X.TrueColor:
                        return candidate.visual_id
        return None

    def on_x(self, *_args):
        X = self.X
        if self.xlib is None:
            self.watch = None
            return False
        while self.xlib.pending_events():
            event = self.xlib.next_event()
            if event.type == X.ClientMessage and event.client_type == self.opcode:
                data = event.data[1]
                if data[1] == 0:  # SYSTEM_TRAY_REQUEST_DOCK
                    GLib.idle_add(self.dock, int(data[2]))
            elif event.type == X.SelectionClear:
                self.watch = None
                return False
        return True

    def window_name(self, xid):
        try:
            window = self.xlib.create_resource_object("window", xid)
            klass = window.get_wm_class()
            return (klass[0] if klass else "") or (window.get_wm_name() or "")
        except Exception:
            return ""

    def dock(self, xid):
        if xid in self.icons:
            return False
        socket = Gtk.Socket()
        socket.set_size_request(self.size, self.size)
        socket.connect("plug-removed", lambda *_args: self.undock(xid) or False)
        socket.name = self.window_name(xid)
        if TRAY is not None and hasattr(TRAY, "overflow_seen") and socket.name:
            try:
                TRAY.overflow_seen(socket.name, "legacy")
            except Exception:
                pass
        self.icons[xid] = socket
        socket.set_no_show_all(True)
        self.box.pack_end(socket, False, False, 0)
        # Le Gtk.Socket doit être réalisé, dans une barre affichée, avant
        # d'accueillir l'icône ; sinon elle repart aussitôt (et revient, en boucle).
        self.show()
        socket.show()
        socket.realize()
        try:
            socket.add_id(xid)
        except Exception as error:
            print("icône refusée :", error, file=sys.stderr)
            self.undock(xid)
            return False
        self.arrange()
        return False

    def undock(self, xid):
        socket = self.icons.pop(xid, None)
        if socket is not None:
            socket.destroy()
        self.arrange()

    def arrange(self):
        # Jamais montrées ni proposées (#1158) : nm-applet double l'icône
        # réseau de Winlux et ne reste lancé que pour les mots de passe Wi-Fi.
        skip = set(getattr(TRAY, "OVERFLOW_SKIP", ())) if TRAY is not None else set()
        hidden = self.hidden_names()
        icons = [socket for socket in self.icons.values() if socket.name not in skip]
        for socket in self.icons.values():
            if socket.name in skip:
                socket.set_visible(False)
        has_hidden = any(socket.name in hidden for socket in icons)
        unfolded = has_hidden and self.arrow.get_active()
        for socket in icons:
            socket.set_visible(socket.name not in hidden or unfolded)
        self.arrow.set_visible(has_hidden)
        if has_hidden:
            self.arrow.show_all()
        self.set_visible(bool(icons))

    def shown(self):
        return sum(1 for socket in self.icons.values() if socket.get_visible())

    def stop(self, *_args):
        if getattr(self, "watch", None):
            GLib.source_remove(self.watch)
            self.watch = None
        if self.xlib is not None:
            try:
                if self.manager is not None:
                    self.manager.destroy()
                self.xlib.flush()
                self.xlib.close()
            except Exception:
                pass
            self.xlib = None


# ── Fenêtres de la barre ────────────────────────────────────────────────────

# Clic droit sur le fond de la barre (#1449) : Gestionnaire de tâches et
# réglages de la barre (page Fond d'écran et couleurs, section Barre des
# tâches). Texte français, puis anglais, espagnol, allemand.
BAR_MENU = (("Gestionnaire de tâches", ("Task Manager", "Administrador de tareas", "Task-Manager"),
             "/usr/bin/winlux-shell-app taskmgr"),
            ("Paramètres de la barre des tâches", ("Taskbar settings", "Configuración de la barra de tareas",
                                                    "Taskleisteneinstellungen"), "/usr/bin/winlux-settings 21"))


def bar_text(french, others):
    column = {"en": 0, "es": 1, "de": 2}.get(getattr(TRAY, "_LANG", ""))
    return french if column is None else others[column]


class BarWindow(Gtk.Window):
    def __init__(self, bar, role, shape, prefs):
        super().__init__(type=Gtk.WindowType.TOPLEVEL)
        self.bar, self.role, self.shape, self.prefs = bar, role, shape, prefs
        self.set_wmclass("winlux-taskbar", "Winlux-taskbar")
        self.set_title("winlux-taskbar")
        self.set_type_hint(Gdk.WindowTypeHint.DOCK)
        self.set_decorated(False)
        self.set_resizable(False)
        self.set_skip_taskbar_hint(True)
        self.set_skip_pager_hint(True)
        self.set_keep_above(True)
        self.set_accept_focus(False)
        self.stick()
        self.get_style_context().add_class("winlux-taskbar")
        screen = self.get_screen()
        visual = screen.get_rgba_visual()
        self.rgba = visual is not None and screen.is_composited()
        if visual is not None:
            self.set_visual(visual)
        self.set_app_paintable(True)
        self.connect("draw", self.on_draw)
        # Compositeur lancé ou arrêté après la barre : transparence ou
        # découpe de la fenêtre suivant le cas (#873).
        screen.connect("composited-changed", self.on_composited)
        self.connect("size-allocate", lambda *_args: self.update_shape())
        self.connect("realize", lambda *_args: self.update_shape())
        self.place = None
        self.hidden = False
        self.hide_timer = None
        self.add_events(Gdk.EventMask.ENTER_NOTIFY_MASK | Gdk.EventMask.LEAVE_NOTIFY_MASK | Gdk.EventMask.BUTTON_PRESS_MASK)
        self.connect("button-press-event", self.on_bar_press)
        self.connect("enter-notify-event", self.on_enter)
        self.connect("leave-notify-event", self.on_leave)
        self.connect("realize", lambda *_args: self.apply_struts())
        self.vertical = prefs["POSITION"] in ("left", "right") and shape == "classic"
        if self.vertical:
            self.get_style_context().add_class("vertical")
        self.content = Gtk.Box(orientation=Gtk.Orientation.VERTICAL if self.vertical else Gtk.Orientation.HORIZONTAL)
        top, side, bottom = FLOAT_MARGIN
        height = STATUSBAR_HEIGHT if shape == "strip" else prefs["SIZE"]
        # Hauteur utile des boutons : la capsule laisse un vide transparent
        # au-dessus et au-dessous (marges des boutons, comme avant).
        self.inner = height - 2 * margin(height)
        if shape == "capsule":
            self.get_style_context().add_class("capsule")
            self.inner = height - top - bottom - 2 * FLOAT_PAD
            self.content.set_margin_start(side + 2)
            self.content.set_margin_end(side + 2)
        self.add(self.content)

    def on_bar_press(self, _widget, event):
        # Le fond seulement : un bouton de fenêtre garde son propre menu.
        if event.button != 3 or Gtk.get_event_widget(event) not in (self, self.content):
            return False
        menu = Gtk.Menu()
        for french, others, command in BAR_MENU:
            item = Gtk.MenuItem(label=bar_text(french, others))
            item.connect("activate", lambda _item, command=command: spawn(command))
            menu.append(item)
        menu.show_all()
        menu.attach_to_widget(self, None)
        menu.popup_at_pointer(event)
        self.bar_menu = menu  # gardé jusqu'au prochain clic, sinon le ramasse-miettes le ferme
        return True

    def capsule_box(self, width, height):
        """Rectangle (x, y, w, h) et rayon de la capsule dans la fenêtre."""
        top, side, bottom = FLOAT_MARGIN
        if self.prefs["POSITION"] == "top":
            top, bottom = bottom, top
        x, y, w, h = side, top, width - 2 * side, height - top - bottom
        return x, y, w, h, min(FLOAT_RADIUS, h / 2)

    def on_composited(self, screen):
        self.rgba = screen.get_rgba_visual() is not None and screen.is_composited()
        self.update_shape()
        self.queue_draw()

    def update_shape(self):
        """Sans compositeur, pas de transparence : la fenêtre est découpée à la
        forme de la capsule (forme X), le bureau se voit autour et dans les
        coins arrondis au lieu d'un rectangle noir (#873)."""
        if self.get_window() is None:
            return
        try:
            import cairo
        except ImportError:
            return
        if self.shape != "capsule" or self.rgba:
            self.shape_combine_region(None)
            return
        width, height = self.get_allocated_width(), self.get_allocated_height()
        x, y, w, h, radius = self.capsule_box(width, height)
        if w <= 0 or h <= 0:
            return
        rows = []
        for row in range(int(h)):
            # Retrait de la ligne dans les coins arrondis (cercle de rayon radius).
            dy = max(radius - row - 0.5, row + 0.5 - (h - radius), 0)
            inset = radius - math.sqrt(max(radius * radius - dy * dy, 0)) if dy else 0
            inset = int(round(inset))
            rows.append(cairo.RectangleInt(int(x) + inset, int(y) + row, max(int(w) - 2 * inset, 0), 1))
        self.shape_combine_region(cairo.Region(rows))

    # Peinture : fond plein (classique, barre d'état) ou capsule arrondie.
    def on_draw(self, _widget, cr):
        colors = palette(self.prefs["DARK"], self.prefs["ACCENT"], self.prefs.get("ACCENT_SURFACES", False))
        width, height = self.get_allocated_width(), self.get_allocated_height()
        bar = [int(colors["bar"][i:i + 2], 16) / 255 for i in (1, 3, 5)]
        line = colors["line_rgb"]
        cr.set_operator(0)  # CLEAR
        cr.paint()
        cr.set_operator(2)  # OVER
        if self.shape != "capsule":
            cr.set_source_rgb(*bar)
            cr.paint()
            cr.set_source_rgba(*line)
            edge = self.place[4] if self.place else "bottom"
            if self.shape == "strip":
                cr.rectangle(0, height - 1, width, 1)
            elif edge == "bottom":
                cr.rectangle(0, 0, width, 1)
            elif edge == "top":
                cr.rectangle(0, height - 1, width, 1)
            elif edge == "left":
                cr.rectangle(width - 1, 0, 1, height)
            else:
                cr.rectangle(0, 0, 1, height)
            cr.fill()
            return False
        # Sans compositeur, la fenêtre est découpée à la capsule (update_shape).
        x, y, w, h, radius = self.capsule_box(width, height)
        cr.new_sub_path()
        cr.arc(x + w - radius, y + radius, radius, -math.pi / 2, 0)
        cr.arc(x + w - radius, y + h - radius, radius, 0, math.pi / 2)
        cr.arc(x + radius, y + h - radius, radius, math.pi / 2, math.pi)
        cr.arc(x + radius, y + radius, radius, math.pi, 3 * math.pi / 2)
        cr.close_path()
        cr.set_source_rgb(*bar)
        cr.fill_preserve()
        cr.set_source_rgba(*line)
        cr.set_line_width(1)
        cr.stroke()
        return False

    def natural_width(self):
        _minimum, natural = self.content.get_preferred_width()
        top, side, bottom = FLOAT_MARGIN
        return natural + 2 * (side + 2)

    def put(self, place):
        self.place = place
        x, y, width, height, _edge = place
        self.set_size_request(width, height)
        self.resize(width, height)
        self.move(x, y)
        self.apply_struts()
        if self.hidden:
            self.hidden = False
            self.slide(True)

    def apply_struts(self):
        window = self.get_window()
        if window is None or self.place is None:
            return
        autohide = self.bar.autohide_role(self.role)
        values = struts(self.place, self.bar.monitor, self.bar.screen_size(), autohide)
        try:
            from Xlib import Xatom
        except ImportError:
            return
        try:
            connection = self.bar.xlib()
            target = connection.create_resource_object("window", window.get_xid())
            target.change_property(connection.intern_atom("_NET_WM_STRUT_PARTIAL"), Xatom.CARDINAL, 32, values)
            target.change_property(connection.intern_atom("_NET_WM_STRUT"), Xatom.CARDINAL, 32, values[:4])
            connection.flush()
        except Exception as error:
            print("réservation d'écran impossible :", error, file=sys.stderr)

    # Masquage automatique : la fenêtre glisse hors de l'écran, HIDDEN_EDGE
    # pixels restent pour la rappeler au passage du pointeur.
    def slide(self, visible):
        if self.place is None:
            return
        x, y, width, height, edge = self.place
        if not visible:
            if edge == "bottom":
                y += height - HIDDEN_EDGE
            elif edge == "top":
                y -= height - HIDDEN_EDGE
            elif edge == "left":
                x -= width - HIDDEN_EDGE
            else:
                x += width - HIDDEN_EDGE
        self.move(x, y)
        self.hidden = not visible

    def on_enter(self, *_args):
        if self.hide_timer:
            GLib.source_remove(self.hide_timer)
            self.hide_timer = None
        if self.hidden:
            self.slide(True)
        return False

    def on_leave(self, _widget, event):
        if not self.bar.autohide_role(self.role):
            return False
        if event.detail == Gdk.NotifyType.INFERIOR:
            return False
        if self.hide_timer:
            GLib.source_remove(self.hide_timer)
        self.hide_timer = GLib.timeout_add(HIDE_DELAY, self.hide_now)
        return False

    def hide_now(self):
        self.hide_timer = None
        pointer = self.get_display().get_default_seat().get_pointer()
        _screen, px, py = pointer.get_position()
        x, y, width, height, _edge = self.place
        if x <= px < x + width and y <= py < y + height:
            return False
        self.slide(False)
        return False


class Taskbar:
    def __init__(self):
        self.windows = []
        self._xlib = None
        self.changes = Changes()
        self.css = Gtk.CssProvider()
        Gtk.StyleContext.add_provider_for_screen(Gdk.Screen.get_default(), self.css,
                                                 Gtk.STYLE_PROVIDER_PRIORITY_USER + 10)
        self.monitors = []
        for path in (TASKBAR_CONF, APPEARANCE, WIDGETS, ASSISTANT, PREFERENCES, Path("/etc/winlux/locale.conf"),
                     CONFIG / "winlux/tray-overflow.json", CONFIG / "gtk-3.0/settings.ini"):
            monitor = Gio.File.new_for_path(str(path)).monitor_file(Gio.FileMonitorFlags.NONE, None)
            monitor.connect("changed", self.on_file)
            self.monitors.append(monitor)
        screen = Gdk.Screen.get_default()
        screen.connect("monitors-changed", lambda *_args: self.rebuild())
        screen.connect("size-changed", lambda *_args: self.rebuild())
        settings = Gtk.Settings.get_default()
        settings.connect("notify::gtk-theme-name", lambda *_args: self.on_theme())
        self.pending = None
        self.signature = None
        self.rebuild()
        self.report_path = os.environ.get("WINLUX_TASKBAR_STATE")
        if self.report_path:
            GLib.timeout_add(300, self.report)

    def report(self):
        """État visible de la barre, pour les tests (WINLUX_TASKBAR_STATE)."""
        state = {"prefs": {key: value for key, value in self.prefs.items() if key != "ASSISTANT"},
                 "windows": [], "tasks": [], "items": [], "tray": 0}

        def origin(widget):
            window = widget.get_window()
            if window is None or not widget.get_mapped():
                return None
            _ok, x, y = window.get_origin()
            area = widget.get_allocation()
            return [x + area.x, y + area.y, area.width, area.height] if widget.get_has_window() is False else [x, y, area.width, area.height]

        def walk(widget):
            if isinstance(widget, Tasks):
                for button in widget.get_children():
                    state["tasks"].append({"title": button.window.get_name(), "active": button.get_active(),
                                           "box": origin(button), "label": button.label is not None})
                return
            if isinstance(widget, Tray):
                state["tray"] += len(widget.icons)
                state["tray_arrow"] = widget.arrow.get_visible()
                state["tray_shown"] = widget.shown()
                return
            if isinstance(widget, Item) and widget.get_visible():
                state["items"].append({"name": widget.get_name(), "box": origin(widget)})
            if isinstance(widget, Gtk.Container):
                for child in widget.get_children():
                    walk(child)

        for window in self.windows:
            frame = window.get_window()
            position = list(frame.get_root_origin()) if frame is not None else None
            try:
                xid = frame.get_xid() if frame is not None else None
            except AttributeError:
                xid = None
            state["windows"].append({"role": window.role, "shape": window.shape, "place": window.place, "xid": xid,
                                     "hidden": window.hidden, "origin": position,
                                     "size": [window.get_allocated_width(), window.get_allocated_height()]})
            walk(window)
        temporary = self.report_path + ".tmp"
        try:
            with open(temporary, "w", encoding="utf-8") as stream:
                json.dump(state, stream)
            os.replace(temporary, self.report_path)
        except OSError:
            pass
        return True

    def xlib(self):
        if self._xlib is None:
            from Xlib import display
            self._xlib = display.Display()
        return self._xlib

    def screen_size(self):
        screen = Gdk.Screen.get_default()
        return screen.get_width(), screen.get_height()

    def autohide_role(self, role):
        if self.prefs["AUTOHIDE"] != "on":
            return False
        # Barre d'état en haut : seul le dock se cache.
        return not (self.prefs["STYLE"] == "statusbar" and role == "status" and self.prefs["POSITION"] == "bottom")

    def on_theme(self):
        if TRAY is not None and hasattr(TRAY, "refresh_settings"):
            try:
                TRAY.refresh_settings()
            except Exception:
                pass
        self.schedule()

    def on_file(self, *_args):
        self.schedule()

    def schedule(self):
        if self.pending:
            GLib.source_remove(self.pending)
        self.pending = GLib.timeout_add(150, self.reload)

    def reload(self):
        self.pending = None
        if TRAY is not None and hasattr(TRAY, "refresh_settings"):
            try:
                TRAY.refresh_settings()
            except Exception:
                pass
        prefs = preferences()
        if prefs != self.prefs:
            self.rebuild()
            return False
        # Langue, format de l'heure, thème : contenu recalculé sur place.
        def again(widget):
            if isinstance(widget, Served):
                widget.refresh(force=True)
            elif isinstance(widget, Clock):
                widget.refresh()
            elif isinstance(widget, Tray):
                widget.arrange()
            elif isinstance(widget, Gtk.Container):
                widget.foreach(again)
        for window in self.windows:
            window.foreach(again)
        return False

    def primary(self):
        display = Gdk.Display.get_default()
        monitor = display.get_primary_monitor() or display.get_monitor(0)
        area = monitor.get_geometry()
        return area.x, area.y, area.width, area.height

    def rebuild(self):
        self.prefs = preferences()
        self.css.load_from_data(css(self.prefs).encode())
        self.monitor = self.primary()
        for window in self.windows:
            window.destroy()
        self.windows = []
        for role, shape in layout(self.prefs):
            window = BarWindow(self, role, shape, self.prefs)
            self.fill(window)
            self.windows.append(window)
        for window in self.windows:
            window.content.show_all()
        self.position()
        for window in self.windows:
            window.show()
        GLib.timeout_add(300, self.position)
        if self.prefs["AUTOHIDE"] == "on":
            GLib.timeout_add(1500, self.hide_all)
        return False

    def hide_all(self):
        for window in self.windows:
            if self.autohide_role(window.role):
                window.hide_now()
        return False

    def position(self):
        widths = {window.role: window.natural_width() for window in self.windows}
        places = geometry(self.prefs, self.monitor, widths)
        for window in self.windows:
            window.put(places[window.role])
        return False

    def fill(self, window):
        prefs = self.prefs
        size = prefs["SIZE"]
        vertical = window.vertical
        inner = window.inner
        launcher_icon = max(16, inner if window.shape != "capsule" else inner - 2)

        def main_group():
            box = Gtk.Box(orientation=window.content.get_orientation())
            box.pack_start(Launcher("start", start_launcher(), launcher_icon, str(NATIVE / "start.svg")), False, False, 0)
            if prefs["SEARCH"] != "hidden":
                box.pack_start(Served("search", 3000, lambda: (prefs["SEARCH"], self.monitor)), False, False, 0)
            box.pack_start(Launcher("taskview", APPLICATIONS / "winlux-taskview.desktop", launcher_icon - 4,
                                    str(NATIVE / "taskview.svg")), False, False, 0)
            box.pack_start(Tasks(prefs, vertical, inner), False, False, 0)
            return box

        def status_group(with_extras):
            box = Gtk.Box(orientation=window.content.get_orientation())
            if with_extras:
                if prefs["WIDGETS"] and prefs["ALIGN"] == "left":
                    box.pack_start(Widgets(), False, False, 0)
                if prefs["ASSISTANT"]:
                    box.pack_start(Launcher("assistant", prefs["ASSISTANT"], launcher_icon - 8), False, False, 0)
            box.pack_start(Tray(prefs, vertical, 16 if size <= 32 else 20), False, False, 0)
            box.pack_start(Served("osk", 5000), False, False, 0)
            box.pack_start(Served("status", 1500, self.changes.status), False, False, 0)
            box.pack_start(Clock(), False, False, 0)
            box.pack_start(Notifications(), False, False, 0)
            return box

        Item.fit_width = VERTICAL_WIDTH - 2 * margin(size) - 2 if vertical else None
        Item.fit_height = inner
        content = window.content
        if window.role == "bar":
            main = main_group()
            if prefs["ALIGN"] == "center":
                if prefs["WIDGETS"]:
                    content.pack_start(Widgets(), False, False, 0)
                content.set_center_widget(main)
            else:
                content.pack_start(main, False, False, 0)
            content.pack_end(status_group(True), False, False, 0)
        elif window.role == "main":
            if prefs["WIDGETS"]:
                content.pack_start(Widgets(), False, False, 0)
            content.pack_start(main_group(), False, False, 0)
            if prefs["ASSISTANT"]:
                content.pack_start(Launcher("assistant", prefs["ASSISTANT"], launcher_icon - 8), False, False, 0)
        else:
            content.pack_end(status_group(False), False, False, 0)
        # Une capsule suit la largeur de son contenu (fenêtres ouvertes ou fermées).
        if window.shape == "capsule":
            content.connect("size-allocate", lambda *_args: self.relayout())

    def relayout(self):
        if getattr(self, "relayout_pending", None):
            return
        self.relayout_pending = GLib.idle_add(self.do_relayout)

    def do_relayout(self):
        self.relayout_pending = None
        widths = {window.role: window.natural_width() for window in self.windows}
        places = geometry(self.prefs, self.monitor, widths)
        for window in self.windows:
            if window.place != places[window.role]:
                window.put(places[window.role])
        return False


def claim_screen():
    """Une seule barre par écran X : la sélection _WINLUX_TASKBAR_S<n>, tenue
    tant que la barre tourne (relance, double lancement de la session)."""
    try:
        from Xlib import X, display as xdisplay
    except ImportError:
        return True, None
    connection = xdisplay.Display()
    atom = connection.intern_atom(f"_WINLUX_TASKBAR_S{connection.get_default_screen()}")
    if connection.get_selection_owner(atom) != X.NONE:
        connection.close()
        return False, None
    screen = connection.screen()
    holder = screen.root.create_window(-1, -1, 1, 1, 0, screen.root_depth)
    holder.set_selection_owner(atom, X.CurrentTime)
    connection.flush()
    return connection.get_selection_owner(atom) == holder, connection


KEEP_CRASHES = 5        # arrêts anormaux tolérés…
KEEP_WINDOW = 120       # …en deux minutes, puis la relance cesse


def keep(argv):
    """Relance la barre quand elle s'arrête anormalement (plantage, signal) ;
    une sortie normale (0, ou une autre barre déjà là) termine la garde.
    SIGTERM arrête la barre avec la garde (fin de session)."""
    import signal
    child = None

    def stop(number, _frame):
        if child is not None and child.poll() is None:
            child.terminate()
        raise SystemExit(0)

    signal.signal(signal.SIGTERM, stop)
    signal.signal(signal.SIGHUP, stop)
    crashes = []
    while True:
        # Lancée par son chemin : le processus garde le nom winlux-taskbar.
        program = os.path.abspath(argv[0])
        child = subprocess.Popen([program] if os.access(program, os.X_OK) else [sys.executable, program])
        code = child.wait()
        if code == 0:
            return 0
        now = time.monotonic()
        crashes = [moment for moment in crashes if now - moment < KEEP_WINDOW] + [now]
        print(f"winlux-taskbar : arrêt ({code}), relance", file=sys.stderr, flush=True)
        if len(crashes) > KEEP_CRASHES:
            print("winlux-taskbar : trop d'arrêts, relance abandonnée", file=sys.stderr)
            return 1
        time.sleep(min(2 ** (len(crashes) - 1), 10) * 0.5)


def main(argv):
    if len(argv) > 1 and argv[1] == "--keep":
        return keep(argv)
    if len(argv) > 1 and argv[1] == "--geometry":
        prefs = preferences()
        monitor = tuple(int(v) for v in argv[2].split(",")) if len(argv) > 2 else (0, 0, 1920, 1080)
        print(json.dumps(geometry(prefs, monitor, {"main": 600, "status": 260})))
        return 0
    if len(argv) > 1 and argv[1] in ("-h", "--help"):
        print(__doc__.strip())
        return 0
    if not Gtk.init_check(argv)[0]:
        print("winlux-taskbar : pas d'affichage", file=sys.stderr)
        return 1
    alone, claim = claim_screen()
    if not alone:
        print("winlux-taskbar : une barre tourne déjà sur cet écran", file=sys.stderr)
        return 0
    bar = Taskbar()
    bar.claim = claim
    Gtk.main()
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
