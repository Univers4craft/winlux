#!/usr/bin/python3
"""Réglages XSETTINGS de la session (thème GTK, icônes, polices, échelle).

Remplace xfsettingsd et xfconf (canal xsettings) : les valeurs du compte sont
gardées dans ~/.config/winlux/xsettings.json, servies aux applications par
xsettingsd (fichier ~/.config/winlux/xsettingsd.conf, rechargé par SIGHUP) et
recopiées dans les ressources X (Xft.dpi, Xcursor.theme…) pour les
programmes qui ne lisent pas XSETTINGS (Openbox, Qt, fenêtres des .exe).

  winlux-xsettings get /Net/ThemeName        valeur, code 1 si absente
  winlux-xsettings set /Xft/DPI int 144      enregistre puis applique
  winlux-xsettings apply                     réécrit et recharge (session)
  winlux-xsettings keys                      répétition des touches et
                                             touches rémanentes/filtres

Au premier lancement, les valeurs d'un compte venu d'une version
précédente sont reprises de xfconf (xsettings.xml), sans le lancer.
"""
import ctypes
import ctypes.util
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import xml.etree.ElementTree as ET

HOME = Path(os.environ.get("HOME") or Path.home())
CONFIG = Path(os.environ.get("XDG_CONFIG_HOME") or HOME / ".config")
STORE = CONFIG / "winlux/xsettings.json"
SERVED = CONFIG / "winlux/xsettingsd.conf"
XFCONF = CONFIG / "xfce4/xfconf/xfce-perchannel-xml/xsettings.xml"
A11Y = HOME / ".local/share/winlux/accessibility.ini"
TYPES = ("string", "int", "bool")

# Valeurs servies tant que le compte n'a rien choisi : celles que la session
# recevait jusqu'ici. Le thème GTK et les icônes sont posés par la session.
DEFAULTS = {
    "Net/DoubleClickTime": ("int", 400),
    "Net/DoubleClickDistance": ("int", 5),
    "Net/DndDragThreshold": ("int", 8),
    "Net/CursorBlink": ("bool", True),
    "Net/CursorBlinkTime": ("int", 1200),
    "Net/SoundThemeName": ("string", "default"),
    "Net/EnableEventSounds": ("bool", False),
    "Net/EnableInputFeedbackSounds": ("bool", False),
    "Xft/DPI": ("int", 96),
    "Xft/Antialias": ("int", -1),
    "Xft/Hinting": ("int", -1),
    "Xft/HintStyle": ("string", "hintnone"),
    "Xft/RGBA": ("string", "none"),
    "Gtk/CanChangeAccels": ("bool", False),
    "Gtk/FontName": ("string", "Sans 10"),
    "Gtk/MonospaceFontName": ("string", "Monospace 10"),
    "Gtk/MenuImages": ("bool", True),
    "Gtk/ButtonImages": ("bool", True),
    "Gtk/MenuBarAccel": ("string", "F10"),
    "Gtk/CursorThemeName": ("string", ""),
    "Gtk/CursorThemeSize": ("int", 0),
    "Gtk/DecorationLayout": ("string", "menu:minimize,maximize,close"),
    "Gtk/DialogsUseHeader": ("bool", False),
    "Gtk/TitlebarMiddleClick": ("string", "lower"),
    "Gdk/WindowScalingFactor": ("int", 1),
}
# Répétition des touches que la session appliquait jusqu'ici (ms, par s).
KEY_REPEAT = (500, 20)


def key(prop):
    """« /Net/ThemeName » ou « Net/ThemeName » → « Net/ThemeName »."""
    name = prop.strip().strip("/")
    if not name or "/" not in name or any(part == "" for part in name.split("/")):
        raise ValueError(f"Propriété invalide : {prop}")
    if any(ch.isspace() or ch in '"\\' for ch in name):
        raise ValueError(f"Propriété invalide : {prop}")
    return name


def convert(kind, value):
    if kind == "int":
        return int(value)
    if kind == "bool":
        if isinstance(value, bool):
            return value
        text = str(value).strip().lower()
        if text in ("true", "1", "yes", "on"):
            return True
        if text in ("false", "0", "no", "off"):
            return False
        raise ValueError(f"Booléen invalide : {value}")
    if kind == "string":
        return str(value)
    raise ValueError(f"Type inconnu : {kind}")


def imported():
    """Valeurs d'un compte réglé avec xfconf (ancienne session)."""
    values = {}
    try:
        root = ET.parse(XFCONF).getroot()
    except (OSError, ET.ParseError):
        return values

    def walk(node, path):
        for child in node.findall("property"):
            name = child.get("name") or ""
            kind = child.get("type")
            full = f"{path}/{name}" if path else name
            if kind in TYPES and child.get("value") is not None:
                try:
                    values[key(full)] = [kind, convert(kind, child.get("value"))]
                except ValueError:
                    pass
            walk(child, full)

    walk(root, "")
    return values


def load():
    try:
        data = json.loads(STORE.read_text(encoding="utf-8"))
        if isinstance(data, dict):
            return {k: v for k, v in data.items()
                    if isinstance(v, list) and len(v) == 2 and v[0] in TYPES}
    except (OSError, ValueError):
        pass
    data = imported()
    save(data)
    return data


def save(data):
    STORE.parent.mkdir(parents=True, exist_ok=True)
    temporary = STORE.with_name(STORE.name + f".{os.getpid()}")
    temporary.write_text(json.dumps(data, indent=1, sort_keys=True) + "\n", encoding="utf-8")
    temporary.replace(STORE)


def effective(data):
    values = {k: [kind, value] for k, (kind, value) in DEFAULTS.items()}
    values.update(data)
    return values


def served_text(values):
    """Fichier de xsettingsd : entiers, chaînes entre guillemets."""
    lines = []
    for name in sorted(values):
        kind, value = values[name]
        if kind == "string":
            text = str(value).replace("\\", "\\\\").replace('"', '\\"').replace("\n", " ")
            lines.append(f'{name} "{text}"')
        elif kind == "bool":
            lines.append(f"{name} {1 if value else 0}")
        elif name == "Xft/DPI":
            # XSETTINGS transporte la densité en 1024e de point par pouce.
            if int(value) > 0:
                lines.append(f"{name} {int(value) * 1024}")
        elif name in ("Xft/Antialias", "Xft/Hinting") and int(value) < 0:
            continue  # -1 : laissé au choix de chaque application
        else:
            lines.append(f"{name} {int(value)}")
    return "\n".join(lines) + "\n"


def resources_text(values):
    """Ressources X équivalentes, pour les programmes sans XSETTINGS."""
    def get(name):
        return values.get(name, [None, None])[1]
    lines = []
    if isinstance(get("Xft/DPI"), int) and get("Xft/DPI") > 0:
        lines.append(f"Xft.dpi: {get('Xft/DPI')}")
    for name, resource in (("Xft/Antialias", "Xft.antialias"), ("Xft/Hinting", "Xft.hinting")):
        if isinstance(get(name), int) and get(name) >= 0:
            lines.append(f"{resource}: {get(name)}")
    for name, resource in (("Xft/HintStyle", "Xft.hintstyle"), ("Xft/RGBA", "Xft.rgba")):
        if get(name):
            lines.append(f"{resource}: {get(name)}")
    if get("Gtk/CursorThemeName"):
        lines.append(f"Xcursor.theme: {get('Gtk/CursorThemeName')}")
        lines.append("Xcursor.theme_core: true")
    if isinstance(get("Gtk/CursorThemeSize"), int) and get("Gtk/CursorThemeSize") > 0:
        lines.append(f"Xcursor.size: {get('Gtk/CursorThemeSize')}")
    return "\n".join(lines) + "\n"


def write_if_changed(path, text):
    try:
        if path.read_text(encoding="utf-8") == text:
            return False
    except OSError:
        pass
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_name(path.name + f".{os.getpid()}")
    temporary.write_text(text, encoding="utf-8")
    temporary.replace(path)
    return True


def daemons():
    """xsettingsd du compte et de cet affichage."""
    uid = os.getuid()
    display = os.environ.get("DISPLAY", "")
    found = []
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit():
            continue
        try:
            if entry.stat().st_uid != uid or (entry / "comm").read_text().strip() != "xsettingsd":
                continue
            environ = (entry / "environ").read_bytes().split(b"\0")
        except OSError:
            continue
        theirs = next((item[8:].decode(errors="replace") for item in environ if item.startswith(b"DISPLAY=")), "")
        if not display or theirs == display:
            found.append(int(entry.name))
    return found


def apply(data=None):
    values = effective(load() if data is None else data)
    write_if_changed(SERVED, served_text(values))
    if os.environ.get("DISPLAY"):
        try:
            subprocess.run(["xrdb", "-nocpp", "-merge"], input=resources_text(values), text=True,
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=5, check=False)
        except (OSError, subprocess.SubprocessError):
            pass
    for pid in daemons():
        try:
            os.kill(pid, signal.SIGHUP)
        except OSError:
            pass


def a11y():
    values = {}
    try:
        for line in A11Y.read_text(encoding="latin-1").splitlines():
            name, sep, value = line.partition("=")
            if sep and value.strip().isdigit():
                values[name.strip()] = int(value.strip())
    except OSError:
        pass
    return values


def xkb_controls(sticky, slow, bounce):
    """Touches rémanentes, lentes et à rebond (extension XKB)."""
    library = ctypes.util.find_library("X11")
    if not library or not os.environ.get("DISPLAY"):
        return False
    x11 = ctypes.CDLL(library)
    x11.XOpenDisplay.restype = ctypes.c_void_p
    x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
    x11.XkbChangeEnabledControls.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_uint, ctypes.c_uint]
    x11.XkbQueryExtension.argtypes = [ctypes.c_void_p] + [ctypes.POINTER(ctypes.c_int)] * 5
    x11.XSync.argtypes = [ctypes.c_void_p, ctypes.c_int]
    x11.XCloseDisplay.argtypes = [ctypes.c_void_p]
    display = x11.XOpenDisplay(None)
    if not display:
        return False
    try:
        # Xlib n'envoie les requêtes XKB qu'une fois l'extension initialisée.
        numbers = [ctypes.c_int() for _ in range(5)]
        if not x11.XkbQueryExtension(display, *[ctypes.byref(n) for n in numbers]):
            return False
        done = True
        # Une requête par commande, attendue par XSync : groupées, le
        # serveur pouvait ignorer les touches rémanentes.
        for mask, wanted in ((1 << 3, sticky), (1 << 1, slow), (1 << 2, bounce)):
            done = bool(x11.XkbChangeEnabledControls(display, 0x100, mask, mask if wanted else 0)) and done
            x11.XSync(display, 0)
        return done
    finally:
        x11.XCloseDisplay(display)


def keys():
    delay, rate = KEY_REPEAT
    try:
        subprocess.run(["xset", "r", "rate", str(delay), str(rate)], stdout=subprocess.DEVNULL,
                       stderr=subprocess.DEVNULL, timeout=5, check=False)
    except (OSError, subprocess.SubprocessError):
        pass
    values = a11y()
    xkb_controls(values.get("sticky", 0) == 1, values.get("filter", 0) == 1, values.get("filter", 0) == 1)


def show(kind, value):
    if kind == "bool":
        return "true" if value else "false"
    return str(value)


def main(argv):
    if len(argv) < 2:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    command = argv[1]
    try:
        if command == "get" and len(argv) == 3:
            values = effective(load())
            name = key(argv[2])
            if name not in values:
                return 1
            print(show(*values[name]))
            return 0
        if command == "set" and len(argv) == 5:
            name, kind = key(argv[2]), argv[3]
            value = convert(kind, argv[4])
            data = load()
            data[name] = [kind, value]
            save(data)
            apply(data)
            return 0
        if command == "apply" and len(argv) == 2:
            apply()
            return 0
        if command == "keys" and len(argv) == 2:
            keys()
            return 0
        if command == "served" and len(argv) == 2:
            sys.stdout.write(served_text(effective(load())))
            return 0
    except ValueError as error:
        print(error, file=sys.stderr)
        return 2
    print(__doc__.strip(), file=sys.stderr)
    return 2


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
