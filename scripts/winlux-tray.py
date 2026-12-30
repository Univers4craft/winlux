#!/usr/bin/python3
"""Real device state for the native panel; never invent battery/network levels."""
from pathlib import Path
import html
import json
import re
import subprocess
import sys
import os
import time


# ── Langue de l'interface (Paramètres > Langue) : fr, en, es ou de ──────────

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
    'Alimentation secteur — aucune batterie exposée par la machine': ('Plugged in — this computer reports no battery', 'Conectado a la corriente — el equipo no informa de ninguna batería', 'Netzbetrieb — der Computer meldet keinen Akku'),
    'Audio indisponible': ('Audio unavailable', 'Audio no disponible', 'Audio nicht verfügbar'),
    'Son coupé': ('Sound muted', 'Sonido silenciado', 'Ton aus'),
    'Wi-Fi : ': ('Wi-Fi: ', 'Wi-Fi: ', 'WLAN: '),
    'Ethernet : ': ('Ethernet: ', 'Ethernet: ', 'Ethernet: '),
    'Réseau déconnecté': ('Network disconnected', 'Red desconectada', 'Netzwerk getrennt'),
    'VPN : {name}': ('VPN: {name}', 'VPN: {name}', 'VPN: {name}'),
    'Point d’accès sans fil mobile activé': ('Mobile hotspot on', 'Zona con cobertura inalámbrica móvil activada', 'Mobiler Hotspot ein'),
    'Centre de notifications': ('Notification center', 'Centro de notificaciones', 'Benachrichtigungscenter'),
    '1 nouvelle notification': ('1 new notification', '1 notificación nueva', '1 neue Benachrichtigung'),
    '{count} nouvelles notifications': ('{count} new notifications', '{count} notificaciones nuevas', '{count} neue Benachrichtigungen'),
    'Batterie : {level} %': ('Battery: {level}%', 'Batería: {level} %', 'Akku: {level} %'),
    'Batterie : {level} % — en charge': ('Battery: {level}% — charging', 'Batería: {level} % — cargando', 'Akku: {level} % — wird geladen'),
    'Batterie : {level} % — chargée': ('Battery: {level}% — fully charged', 'Batería: {level} % — cargada', 'Akku: {level} % — vollständig geladen'),
    'Batterie : {level} % — branchée, pas en charge': ('Battery: {level}% — plugged in, not charging', 'Batería: {level} % — conectada, sin cargar', 'Akku: {level} % — angeschlossen, wird nicht geladen'),
}


def _t(text):
    """Texte dans la langue de l'interface (le français sert de clé)."""
    row = _TR.get(text)
    return row[_COL[_LANG]] if row and _LANG in _COL else text


# Icônes cachées derrière la flèche de la zone de notification : la barre
# retient chaque icône vue (known-legacy-items pour XEmbed, known-items pour
# StatusNotifier) et masque celles de hidden-*, dans tray-overflow.json,
# appliqué sans relancer la barre.
#   winlux-tray overflow list            → JSON [{name, hidden, kind}]
#   winlux-tray overflow hide|show NOM
OVERFLOW_KINDS = (("legacy", "known-legacy-items", "hidden-legacy-items"), ("sni", "known-items", "hidden-items"))
# Toujours cachées, jamais proposées : nm-applet double l'icône réseau de
# Winlux ; winlux-notify-icon.py était le nom commun des icônes .exe d'avant.
OVERFLOW_SKIP = {"nm-applet", "winlux-notify-icon.py", "winlux-notify-icon"}


def overflow_store():
    """Liste des icônes vues et cachées de la barre de Winlux (#799)."""
    return Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config") / "winlux/tray-overflow.json"


def _overflow_file():
    try:
        data = json.loads(overflow_store().read_text(encoding="utf-8"))
        return data if isinstance(data, dict) else {}
    except (OSError, ValueError):
        return {}


def _overflow_write(prop, values):
    data = _overflow_file()
    data[prop] = list(values)
    path = overflow_store()
    try:
        path.parent.mkdir(parents=True, exist_ok=True)
        temporary = path.with_name(path.name + f".{os.getpid()}")
        temporary.write_text(json.dumps(data, ensure_ascii=False), encoding="utf-8")
        temporary.replace(path)
    except OSError:
        pass


def _overflow_values(prop):
    return [value for value in _overflow_file().get(prop, []) if isinstance(value, str)]


def overflow_seen(name, kind="legacy"):
    """Icône vue par winlux-taskbar : proposée ensuite dans Personnalisation."""
    known = dict((entry[0], entry[1]) for entry in OVERFLOW_KINDS)[kind]
    values = [value for value in _overflow_file().get(known, []) if isinstance(value, str)]
    if name and name not in values:
        _overflow_write(known, values + [name])


def overflow_list():
    items = []
    for kind_name, known, hidden in OVERFLOW_KINDS:
        hidden_names = set(_overflow_values(hidden))
        for name in _overflow_values(known):
            if name not in OVERFLOW_SKIP and all(item["name"] != name for item in items):
                items.append({"name": name, "hidden": name in hidden_names, "kind": kind_name})
    return items


def overflow_set(name, hide):
    changed = False
    for kind_name, known, hidden in OVERFLOW_KINDS:
        if name not in _overflow_values(known):
            continue
        values = [value for value in _overflow_values(hidden) if value != name] + ([name] if hide else [])
        _overflow_write(hidden, values)
        changed = True
    return changed


def tray_directory():
    """Icônes de la barre : un dossier par compte. /run/winlux est collant et
    /run/winlux/tray appartenait au premier compte (0755) : un second compte
    ne pouvait y écrire ni contrepoids ni icône (PermissionError)."""
    if os.environ.get("WINLUX_TRAY_DIR"):
        candidates = [Path(os.environ["WINLUX_TRAY_DIR"])]
    elif os.getuid() == 0:
        candidates = [Path("/run/winlux/tray")]
    else:
        candidates = [Path(f"/run/winlux/tray-{os.getuid()}")]
    candidates.append(Path(os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache") / "winlux/tray")
    for candidate in candidates:
        try:
            candidate.mkdir(parents=True, exist_ok=True)
            if os.access(candidate, os.W_OK):
                return candidate
        except OSError:
            continue
    return candidates[-1]


directory = tray_directory()


def taskbar_preferences():
    """Réglages de la barre du compte (Personnalisation) : STYLE (classic,
    floating ou statusbar), SEARCH et POSITION (bottom, top, left ou right, #110)."""
    path = Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config") / "winlux/taskbar.conf"
    values = {"STYLE": "classic", "SEARCH": "box", "POSITION": "bottom"}
    try:
        for line in path.read_text(encoding="utf-8").splitlines():
            key, _, value = line.partition("=")
            if key in values and value.strip():
                values[key] = value.strip()
    except (OSError, UnicodeDecodeError):
        pass
    return values


def taskbar_alignment():
    """Alignement choisi : celui du compte (ALIGN de taskbar.conf, #32), puis
    celui du système (TASKBAR_ALIGN), à défaut au milieu."""
    own = Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config") / "winlux/taskbar.conf"
    try:
        for line in own.read_text(encoding="utf-8").splitlines():
            if line.startswith("ALIGN=") and line[6:].strip() in ("left", "center"):
                return line[6:].strip()
    except (OSError, UnicodeDecodeError):
        pass
    path = Path(os.environ.get("WINLUX_CONTROL_ROOT", "") + "/etc/winlux/preferences.conf")
    try:
        for line in path.read_text(encoding="utf-8").splitlines():
            if line.startswith("TASKBAR_ALIGN=") and line[14:].strip() in ("left", "center"):
                return line[14:].strip()
    except (OSError, UnicodeDecodeError):
        pass
    return "center"


def panel_dark():
    """La barre suit le thème GTK du compte (thème clair = barre claire)."""
    forced = os.environ.get("WINLUX_PANEL_THEME")
    if forced in ("dark", "light"):
        return forced == "dark"
    settings = Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config") / "gtk-3.0/settings.ini"
    name, prefer = "", ""
    try:
        for line in settings.read_text(encoding="utf-8").splitlines():
            key, _, value = line.partition("=")
            key, value = key.strip(), value.strip()
            if key == "gtk-theme-name": name = value.casefold()
            elif key == "gtk-application-prefer-dark-theme": prefer = value
    except (OSError, UnicodeDecodeError):
        return True
    if name.startswith("winlux-"):
        return "-dark" in name  # thème du compte écrit par winlux-personalize
    if "dark" in name or "inverse" in name or prefer in ("1", "true"):
        return True
    return not name  # pas encore de thème : barre sombre livrée


def refresh_settings():
    """Langue et thème relus : la barre, qui garde ce module chargé, suit leurs changements."""
    global _LANG, DARK, color, mode
    _LANG = _interface_lang()
    DARK = panel_dark()
    color = "#e7ddf5" if DARK else "#2a2633"
    mode = "d" if DARK else "l"


refresh_settings()


def system_batteries(supplies):
    """Fichiers « capacity » des batteries de la machine, quel que soit leur
    nom (BAT0, CMB0, axp288_fuel_gauge…) ; jamais celle d'une souris, d'une
    manette ou d'un casque sans fil (scope Device)."""
    found = []
    try:
        entries = sorted(Path(supplies).iterdir())
    except OSError:
        return found
    for entry in entries:
        try:
            if (entry / "type").read_text().strip() != "Battery":
                continue
        except OSError:
            # Sans fichier « type » (arbre incomplet), seul le nom renseigne.
            if not entry.name.startswith("BAT"):
                continue
        try:
            if (entry / "scope").read_text().strip() == "Device":
                continue
        except OSError:
            pass
        if (entry / "capacity").is_file():
            found.append(entry / "capacity")
    return found


def battery_part():
    supplies = Path(os.environ.get("WINLUX_POWER_SUPPLY", "/sys/class/power_supply"))
    batteries = system_batteries(supplies)
    level = None
    if batteries:
        # Une batterie absente ou en défaut expose parfois un fichier vide ou illisible.
        try:
            level = max(0, min(100, int(batteries[0].read_text().strip())))
            status = (batteries[0].parent / "status").read_text().strip()
        except (OSError, ValueError):
            level = None
    if level is None:
        body = f'<path d="M8 3v5m8-5v5M6 8h12v4a6 6 0 0 1-6 6v4m0-4a6 6 0 0 1-6-6V8" fill="none" stroke="{color}" stroke-width="1.8"/>'
        return body, _t("Alimentation secteur — aucune batterie exposée par la machine"), "power-ac", False
    body = f'<rect x="3" y="7" width="18" height="11" rx="2" fill="none" stroke="{color}" stroke-width="1.5"/><path d="M22 10v5" stroke="{color}" stroke-width="2"/><rect x="5" y="9" width="{14 * level / 100:.1f}" height="7" fill="{color}"/>'
    # Certains contrôleurs annoncent « Not charging » ou « Unknown » sur
    # secteur (seuil de charge, batterie pleine) : l'adaptateur fait foi.
    def _online(adapter):
        try:
            return ((adapter / "type").read_text().strip() in ("Mains", "USB", "USB_C", "USB_PD")
                    and (adapter / "online").read_text().strip() == "1")
        except OSError:
            return False
    plugged = status in ("Charging", "Full") or any(_online(path) for path in supplies.iterdir() if path / "capacity" not in batteries)
    if plugged:
        outline = "#1e1b26" if DARK else "#f6f4fa"
        body += f'<path d="M13.5 5 8 13h4l-1.5 7L16 12h-4z" fill="{color}" stroke="{outline}" stroke-width="1" stroke-linejoin="round"/>'
    if status == "Charging":
        state = "Batterie : {level} % — en charge"
    elif plugged and (status == "Full" or level >= 99):
        state = "Batterie : {level} % — chargée"
    elif plugged:
        state = "Batterie : {level} % — branchée, pas en charge"
    else:
        state = "Batterie : {level} %"
    return body, _t(state).format(level=level), (f"battery-{level}-ac" if plugged else f"battery-{level}"), True


def audio_part():
    # Même détection que le panneau Son : PipeWire/PulseAudio (hors puits
    # factice « auto_null »), puis wpctl, puis ALSA.
    def run(args):
        try:
            result = subprocess.run(args, capture_output=True, text=True, timeout=2)
            return result.stdout if result.returncode == 0 else ""
        except (OSError, subprocess.SubprocessError): return ""
    level, muted = None, False
    default = run(["pactl", "get-default-sink"]).strip()
    if default and default != "auto_null":
        try:
            for sink in json.loads(run(["pactl", "-f", "json", "list", "sinks"]) or "[]"):
                if sink.get("name") == default:
                    level = max([int(str(c.get("value_percent", "0")).rstrip("%")) for c in sink.get("volume", {}).values()] or [0])
                    muted = bool(sink.get("mute"))
        except (ValueError, TypeError, AttributeError): pass
    if level is None:
        found = re.search(r"Volume:\s*([0-9.]+)", run(["wpctl", "get-volume", "@DEFAULT_AUDIO_SINK@"]))
        if found: level, muted = round(float(found[1]) * 100), "MUTED" in found.string
    if level is None:
        output = run(["amixer", "get", "Master"])
        values = re.findall(r"\[(\d+)%\]", output)
        if values: level, muted = int(values[-1]), "[off]" in output
    wave = 0 if level is None or muted or level == 0 else 1 if level < 40 else 2 if level < 75 else 3
    body = f'<path d="M3 9h4l5-5v16l-5-5H3z" fill="{color}"/>'
    if not wave: body += f'<path d="m16 9 6 6m0-6-6 6" stroke="{color}" stroke-width="1.7"/>'
    for n in range(wave): body += f'<path d="M{15 + n * 3} {9 - n * 2}q{3 + n} {3 + n * 2} 0 {6 + n * 4}" fill="none" stroke="{color}" stroke-width="1.4"/>'
    tooltip = _t("Audio indisponible") if level is None else _t("Son coupé") if muted else f"Volume : {level}%"
    return body, tooltip, f"audio-{wave}"


# Profil du point d'accès sans fil mobile (winlux-hotspot, même UUID).
HOTSPOT_UUID = "6a3df0b6-9cff-4e1a-9a5e-77696e6c7578"


def tunnels():
    """(noms des VPN actifs, point d'accès actif) d'après NetworkManager (lecture permise au compte)."""
    try:
        output = subprocess.run(["nmcli", "-t", "-f", "TYPE,UUID,NAME", "connection", "show", "--active"],
                                capture_output=True, text=True, timeout=2,
                                env=dict(os.environ, LC_ALL="C")).stdout
    except (OSError, subprocess.SubprocessError):
        return [], False
    vpns, hotspot = [], False
    for line in output.splitlines():
        kind, _, rest = line.partition(":")
        ident, _, name = rest.partition(":")
        if kind in ("vpn", "wireguard"):
            vpns.append(name.replace("\\:", ":"))
        elif ident == HOTSPOT_UUID:
            hotspot = True
    return vpns, hotspot


def wifi_name(interface):
    """Nom du réseau Wi-Fi de l'interface : « Wi-Fi : wlo1 » ne disait rien (#914).

    nmcli donne le nom de la connexion active ; sans NetworkManager, iw donne
    le SSID. À défaut, le nom de l'interface reste affiché."""
    def nmcli(out):
        return out.strip()

    def iw(out):
        return next((line.split(":", 1)[1].strip() for line in out.splitlines()
                     if line.strip().startswith("SSID:")), "")

    for command, pick in ((["nmcli", "-t", "-g", "GENERAL.CONNECTION", "device", "show", interface], nmcli),
                          (["iw", "dev", interface, "link"], iw)):
        try:
            name = pick(subprocess.run(command, capture_output=True, text=True, timeout=2).stdout)
        except (OSError, subprocess.SubprocessError):
            continue
        if name and name != "--":
            return name
    return interface


def network_part():
    try:
        routes = subprocess.check_output(["ip", "-4", "route", "show", "default"], text=True, timeout=2).splitlines()
        fields = routes[0].split() if routes else []
        interface = fields[fields.index("dev") + 1] if "dev" in fields else ""
    except (OSError, subprocess.SubprocessError, IndexError): interface = ""
    active = [Path("/sys/class/net") / interface] if interface and "/" not in interface else []
    wireless = bool(active and (active[0] / "wireless").exists())
    if wireless:
        body = f'<path d="M2 9q10-10 20 0M5 13q7-7 14 0M9 17q3-3 6 0" fill="none" stroke="{color}" stroke-width="2"/><circle cx="12" cy="21" r="1.3" fill="{color}"/>'
    else:
        body = f'<rect x="3" y="4" width="18" height="12" rx="2" fill="none" stroke="{color}" stroke-width="1.6"/><path d="M12 16v5m-5 0h10" stroke="{color}" stroke-width="1.6"/>'
    if not active: body += '<path d="m4 4 16 16" stroke="#cf8ea9" stroke-width="2"/>'
    names = [wifi_name(path.name) if wireless else path.name for path in active]
    tooltip = (_t("Wi-Fi : ") if wireless else _t("Ethernet : ")) + ", ".join(names) if active else _t("Réseau déconnecté")
    # VPN actif : petit bouclier sur l'icône réseau, comme Windows 11 ; point
    # d'accès sans fil mobile : ondes en coin et une ligne de l'infobulle.
    vpns, hotspot = tunnels()
    accent = "#b69cff" if DARK else "#6a3df0"
    if vpns:
        body += (f'<path d="M17.5 12.5l4.5 1.6v3.3c0 2.8-2 4.6-4.5 5.6-2.5-1-4.5-2.8-4.5-5.6v-3.3z" fill="{accent}" '
                 f'stroke="{color}" stroke-width="0.8"/>')
        tooltip += "\n" + "\n".join(_t("VPN : {name}").format(name=name) for name in vpns)
    if hotspot:
        body += (f'<circle cx="4" cy="20" r="1.4" fill="{accent}"/><path d="M1.2 16.6q2.8-2.4 5.6 0" fill="none" '
                 f'stroke="{accent}" stroke-width="1.3"/>')
        tooltip += "\n" + _t("Point d’accès sans fil mobile activé")
    return body, tooltip, f"network-{int(bool(active))}-{int(wireless)}-{int(bool(vpns))}{int(hotspot)}"


def notification_count():
    """Notifications nouvelles, pas encore vues (pastille sur la cloche, #3057).

    Comme Windows 11, la pastille compte ce qui est arrivé depuis la dernière
    ouverture du centre ; les notifications déjà vues restent dans le centre
    sans la rallumer. Le démon tient ce compte dans un petit fichier : la
    barre ne relit plus tout l'historique toutes les deux secondes."""
    state = Path(os.environ.get("XDG_STATE_HOME") or Path.home() / ".local/state") / "winlux/notifications-nouvelles"
    try:
        value = state.read_text(encoding="ascii").strip()
        return int(value) if value.isdigit() else 0
    except (OSError, ValueError):
        return 0


def svg_file(identity, width, height, body):
    icon = directory / f"{identity}-{mode}.svg"
    if not icon.exists():
        temporary = icon.with_name(icon.name + f".{os.getpid()}")
        temporary.write_text(f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}">{body}</svg>')
        temporary.replace(icon)
    return icon


def screen_width():
    try:
        output = subprocess.run(["xdpyinfo"], capture_output=True, text=True, timeout=2).stdout
        found = re.search(r"dimensions:\s+(\d+)x", output)
        return int(found[1]) if found else 1920
    except (OSError, subprocess.SubprocessError):
        return 1920


# Réseau, son et batterie ouvrent les Réglages rapides, comme Windows 11 (le
# mélangeur et le panneau Alimentation s'ouvrent depuis ce panneau) ; la cloche
# ouvre les notifications.
QUICK = "/usr/bin/winlux-popup quick"

_OSK = []


def _osk_module():
    """Module du clavier tactile, chargé une seule fois (script voisin, sinon
    /usr/bin/winlux-osk) ; None s'il manque ou ne se charge pas."""
    if not _OSK:
        module = None
        for path in (Path(__file__).resolve().with_name("winlux-osk.py"), Path("/usr/bin/winlux-osk")):
            if path.is_file():
                try:
                    import importlib.machinery
                    import importlib.util
                    loader = importlib.machinery.SourceFileLoader("winlux_osk_tray", str(path))
                    spec = importlib.util.spec_from_loader("winlux_osk_tray", loader)
                    module = importlib.util.module_from_spec(spec)
                    loader.exec_module(module)
                except Exception:
                    module = None
                break
        _OSK.append(module)
    return _OSK[0]


def render(kind, parent=None):
    """Ligne genmon d'un greffon (<img>, <tool>, <click>) ; None si inconnu."""
    if kind == "battery":
        body, tooltip, identity, _ = battery_part()
    elif kind == "audio":
        body, tooltip, identity = audio_part()
    elif kind == "network":
        body, tooltip, identity = network_part()
    elif kind == "status":
        # Un seul bouton pour réseau, son et batterie (#703), comme Windows 11 :
        # une cible de clic large au lieu de trois petites icônes séparées. Sans
        # batterie (PC de bureau), rien n'est affiché à sa place.
        parts = [network_part(), audio_part()]
        battery = battery_part()
        if battery[3]:
            parts.append(battery[:3])
        body = "".join(f'<g transform="translate({index * 30} 0)">{part[0]}</g>' for index, part in enumerate(parts))
        icon = svg_file("status-" + "-".join(part[2] for part in parts), 30 * len(parts) - 6, 24, body)
        tooltip = "\n".join(part[1] for part in parts)
        return f"<img>{icon}</img><tool>{html.escape(tooltip)}</tool><click>{QUICK}</click>"
    elif kind == "search":
        # Recherche de la barre (#703) : zone « Rechercher » ou simple loupe
        # (Personnalisation > Barre des tâches). Masquée, le greffon n'est plus
        # dans la barre (winlux-control align-*). Une seule image, donc un seul
        # bouton : tout le cadre est cliquable. Loupe seule sous 1500 px.
        # Coins de 6 px comme les boutons de la barre, pas une pilule (#1463) ;
        # le nom de l'image a changé pour qu'un cache de l'ancienne ne reste pas.
        label = {"en": "Search", "es": "Buscar", "de": "Suchen"}.get(_LANG, "Rechercher")
        accent = "#b69cff" if DARK else "#6a3df0"
        glass = (f'<circle cx="10" cy="10" r="5.6" fill="none" stroke="{color}" stroke-width="1.7"/>'
                 f'<path d="M14.2 14.2 19 19" stroke="{accent}" stroke-width="2" stroke-linecap="round"/>')
        # Barre verticale (#110) : la zone ne tient pas dans sa largeur, loupe seule.
        taskbar = taskbar_preferences()
        if taskbar["SEARCH"] == "icon" or taskbar["POSITION"] in ("left", "right") or screen_width() < 1500:
            icon = svg_file("search-icon", 24, 24, glass)
        else:
            fill, stroke, text = ("#ffffff14", "#ffffff1f", "#c9c2da") if DARK else ("#ffffffd9", "#0000001a", "#5d566c")
            width = 196
            body = (f'<rect x="0.5" y="0.5" width="{width - 1}" height="31" rx="6" fill="{fill}" stroke="{stroke}"/>'
                    f'<g transform="translate(10 4)">{glass}</g>'
                    f'<text x="38" y="20.5" font-family="Inter, Noto Sans, DejaVu Sans, sans-serif" font-size="13" fill="{text}">{html.escape(label)}</text>')
            icon = svg_file(f"search-field-{_LANG}", width, 32, body)
        return f"<img>{icon}</img><tool>{html.escape(label)} (Windows + S)</tool><click>/usr/bin/winlux-start-menu</click>"
    elif kind == "osk":
        # Icône du clavier tactile : calculée dans la barre, qui garde ce module
        # chargé, et non par un Python neuf toutes les 5 s (#3419).
        module = _osk_module()
        if module is None:
            return "<txt></txt><tool></tool>"
        module._LANG = _LANG  # langue relue par refresh_settings()
        return module.tray_output()
    elif kind == "notifications":
        count = notification_count()
        body = f'<path d="M5 17h14l-2-4V9a5 5 0 0 0-10 0v4zm5 3h4" fill="none" stroke="{color}" stroke-width="2"/>'
        tooltip = _t("Centre de notifications")
        if count:
            tooltip += "\n" + (_t("1 nouvelle notification") if count == 1
                               else _t("{count} nouvelles notifications").format(count=count))
            # Pastille du nombre de notifications, comme Windows 11 (#703).
            badge = "9+" if count > 9 else str(count)
            accent, on_accent = ("#b69cff", "#1c1a26") if DARK else ("#6a3df0", "#ffffff")
            body = (f'<g transform="translate(0 4)">{body}</g><rect x="{11 if len(badge) == 1 else 7}" y="0" width="{13 if len(badge) == 1 else 17}" height="13" rx="6.5" fill="{accent}"/>'
                    f'<text x="{17.5 if len(badge) == 1 else 15.5}" y="10" text-anchor="middle" font-family="Inter, Noto Sans, DejaVu Sans, sans-serif" font-size="9.5" font-weight="700" fill="{on_accent}">{badge}</text>')
            icon = svg_file(f"notifications-{badge}", 26, 28, body)
        else:
            icon = svg_file("notifications", 24, 24, body)
        return f"<img>{icon}</img><tool>{html.escape(tooltip)}</tool><click>/usr/bin/winlux-popup notifications</click>"
    else:
        return None
    return f"<img>{svg_file(identity, 24, 24, body)}</img><tool>{html.escape(tooltip)}</tool><click>{QUICK}</click>"


class _Lines:
    """Programme résident qui écrit une ligne par changement (pactl subscribe,
    nmcli monitor) : son compteur avance à chaque ligne lue, sans attente."""

    def __init__(self, args, keep=lambda line: True):
        self.version, self.keep, self.process, self.buffer = 0, keep, None, b""
        try:
            self.process = subprocess.Popen(args, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                            stdin=subprocess.DEVNULL, env=dict(os.environ, LC_ALL="C"))
            os.set_blocking(self.process.stdout.fileno(), False)
        except (OSError, ValueError):
            self.process = None

    @property
    def ok(self):
        return self.process is not None and self.process.poll() is None

    def poll(self):
        if self.process is None:
            return
        while True:
            try:
                chunk = os.read(self.process.stdout.fileno(), 65536)
            except BlockingIOError:
                break
            except OSError:
                chunk = b""
            if not chunk:
                break
            self.buffer += chunk
        *lines, self.buffer = self.buffer.split(b"\n")
        if any(self.keep(line.decode(errors="replace")) for line in lines):
            self.version += 1

    def close(self):
        if self.ok:
            self.process.terminate()
            try:
                self.process.wait(timeout=2)
            except subprocess.TimeoutExpired:
                self.process.kill()


def _default_interface():
    """Interface de la route IPv4 par défaut, lue dans /proc (sans lancer ip)."""
    try:
        for line in Path("/proc/net/route").read_text().splitlines()[1:]:
            fields = line.split()
            if len(fields) > 7 and fields[1] == "00000000" and fields[7] == "00000000" and int(fields[3], 16) & 1:
                return fields[0]
    except (OSError, ValueError):
        return None
    return ""


def _read(path):
    try:
        return Path(path).read_text().strip()
    except OSError:
        return ""


def _status_signature():
    """Ce que montre le bouton réseau/son/batterie et qui se lit sans programme."""
    interface = _default_interface()
    net = (interface, _read(f"/sys/class/net/{interface}/operstate") if interface else "",
           _read(f"/sys/class/net/{interface}/carrier") if interface else "")
    supplies = Path(os.environ.get("WINLUX_POWER_SUPPLY", "/sys/class/power_supply"))
    power = []
    try:
        for supply in sorted(supplies.iterdir()):
            power.append((supply.name, _read(supply / "capacity"), _read(supply / "status"), _read(supply / "online")))
    except OSError:
        pass
    return net, tuple(power)


def overflow(argv):
    """winlux-tray overflow list|hide NOM|show NOM (zone de notification, #927)."""
    action = argv[2] if len(argv) > 2 else "list"
    if action == "list":
        print(json.dumps(overflow_list(), ensure_ascii=False))
        return 0
    if action in ("hide", "show") and len(argv) == 4 and argv[3] not in OVERFLOW_SKIP:
        return 0 if overflow_set(argv[3], action == "hide") else 1
    return 2


def main(argv):
    if len(argv) >= 2 and argv[1] == "overflow":
        return overflow(argv)
    if len(argv) != 2:
        print("usage : winlux-tray status|search|notifications|osk|battery|audio|network|overflow", file=sys.stderr)
        return 2
    line = render(argv[1])
    if line is None:
        return 2
    print(line)
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
