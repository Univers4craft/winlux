#!/usr/bin/python3
"""Panneaux volants de la barre des tâches, façon Windows 11.

    winlux-popup volume          son : sortie, volume, mélangeur par application
    winlux-popup power           alimentation : batterie, mode, redémarrer/éteindre
    winlux-popup calendar        notifications et calendrier (clic sur l'horloge)
    winlux-popup notifications   même panneau (cloche, Win+N)
    winlux-popup quick           réglages rapides (Win+A, icônes réseau, son et
                                 batterie) : tuiles Wi-Fi, Bluetooth, mode avion,
                                 économiseur, éclairage nocturne, accessibilité,
                                 curseurs de luminosité et de volume

Une seule instance par panneau : un second clic sur l'icône le referme. Le
panneau est ancré au coin de la barre (en bas à droite, ou en haut si la barre
est en haut), aux coins arrondis, et se ferme au clic extérieur ou sur Échap.
"""
from pathlib import Path
import calendar
import datetime
import json
import math
import os
import re
import shutil
from string import Template
import subprocess
import sys
import threading
import time
import gi
gi.require_version("Gtk","3.0")
gi.require_version("Gdk","3.0")
from gi.repository import Gtk,Gdk,Gio,GLib
try:
    import cairo  # python3-gi-cairo : coins arrondis sans compositeur
except ImportError:
    cairo = None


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
    'Réglages rapides': ('Quick settings', 'Configuración rápida', 'Schnelleinstellungen'),
    'Wi-Fi': ('Wi-Fi', 'Wi-Fi', 'WLAN'),
    'Ethernet': ('Ethernet', 'Ethernet', 'Ethernet'),
    'Ethernet virtuel': ('Virtual Ethernet', 'Ethernet virtual', 'Virtuelles Ethernet'),
    'Non connecté': ('Not connected', 'No conectado', 'Nicht verbunden'),
    'Bluetooth': ('Bluetooth', 'Bluetooth', 'Bluetooth'),
    'Mode avion': ('Airplane mode', 'Modo avión', 'Flugzeugmodus'),
    'Économiseur de batterie': ('Battery saver', 'Ahorro de batería', 'Energiesparmodus'),
    'Éclairage nocturne': ('Night light', 'Luz nocturna', 'Nachtmodus'),
    'Accessibilité': ('Accessibility', 'Accesibilidad', 'Barrierefreiheit'),
    'Luminosité': ('Brightness', 'Brillo', 'Helligkeit'),
    'Luminosité de l’écran, en pourcentage': ('Screen brightness, as a percentage', 'Brillo de la pantalla, en porcentaje', 'Bildschirmhelligkeit in Prozent'),
    'Réseaux Wi-Fi disponibles': ('Available Wi-Fi networks', 'Redes Wi-Fi disponibles', 'Verfügbare WLAN-Netzwerke'),
    'Périphériques Bluetooth': ('Bluetooth devices', 'Dispositivos Bluetooth', 'Bluetooth-Geräte'),
    'VPN': ('VPN', 'VPN', 'VPN'),
    'Point d’accès mobile': ('Mobile hotspot', 'Zona con cobertura móvil', 'Mobiler Hotspot'),
    'Connexions VPN': ('VPN connections', 'Conexiones VPN', 'VPN-Verbindungen'),
    'Réglages du point d’accès mobile': ('Mobile hotspot settings', 'Configuración de la zona con cobertura móvil', 'Einstellungen für mobilen Hotspot'),
    'Tous les paramètres': ('All settings', 'Toda la configuración', 'Alle Einstellungen'),
    'Options d’alimentation et de batterie': ('Power and battery options', 'Opciones de energía y batería', 'Energie- und Akkuoptionen'),
    '{level} %': ('{level}%', '{level} %', '{level} %'),
    'Application': ('Application', 'Aplicación', 'Anwendung'),
    'Volume Winlux': ('Winlux volume', 'Volumen de Winlux', 'Winlux-Lautstärke'),
    'Alimentation Winlux': ('Winlux power', 'Energía de Winlux', 'Winlux-Energie'),
    'Réduire le calendrier': ('Collapse calendar', 'Contraer el calendario', 'Kalender einklappen'),
    'Afficher le calendrier': ('Show calendar', 'Mostrar el calendario', 'Kalender anzeigen'),
    'Notifications et calendrier': ('Notifications and calendar', 'Notificaciones y calendario', 'Benachrichtigungen und Kalender'),
    'Volume de sortie': ('Output volume', 'Volumen de salida', 'Ausgabelautstärke'),
    'Volume de sortie, en pourcentage': ('Output volume, as a percentage', 'Volumen de salida, en porcentaje', 'Ausgabelautstärke in Prozent'),
    'Muet / rétablir': ('Mute / unmute', 'Silenciar / restablecer', 'Stumm / Ton an'),
    'Redémarrer': ('Restart', 'Reiniciar', 'Neu starten'),
    'Éteindre': ('Shut down', 'Apagar', 'Herunterfahren'),
    'Paramètres du son': ('Sound settings', 'Configuración de sonido', 'Soundeinstellungen'),
    'Options d’alimentation': ('Power options', 'Opciones de energía', 'Energieoptionen'),
    'Éteindre l’ordinateur ?': ('Shut down the computer?', '¿Apagar el equipo?', 'Computer herunterfahren?'),
    'Redémarrer l’ordinateur ?': ('Restart the computer?', '¿Reiniciar el equipo?', 'Computer neu starten?'),
    'Enregistrez vos documents avant de continuer.': ('Save your documents before continuing.', 'Guarde sus documentos antes de continuar.', 'Speichern Sie Ihre Dokumente, bevor Sie fortfahren.'),
    'Mélangeur de volume': ('Volume mixer', 'Mezclador de volumen', 'Lautstärkemixer'),
    'Aucune sortie audio détectée': ('No audio output found', 'No se detectó ninguna salida de audio', 'Keine Audioausgabe gefunden'),
    'Branchez un casque ou des haut-parleurs, puis rouvrez ce panneau.': ('Plug in headphones or speakers, then open this panel again.', 'Conecte auriculares o altavoces y vuelva a abrir este panel.', 'Schließen Sie Kopfhörer oder Lautsprecher an und öffnen Sie dieses Feld erneut.'),
    'Sortie : ': ('Output: ', 'Salida: ', 'Ausgabe: '),
    'Sortie audio': ('Audio output', 'Salida de audio', 'Audioausgabe'),
    'Volume de {name}': ('{name} volume', 'Volumen de {name}', 'Lautstärke von {name}'),
    'Couper le son de {name}': ('Mute {name}', 'Silenciar {name}', '{name} stummschalten'),
    'Batterie · {level} %': ('Battery · {level}%', 'Batería · {level} %', 'Akku · {level} %'),
    'État de batterie indisponible': ('Battery status unavailable', 'Estado de la batería no disponible', 'Akkustatus nicht verfügbar'),
    'Alimentation secteur': ('Plugged in', 'Conectado a la corriente', 'Netzbetrieb'),
    'Aucune batterie exposée par cet ordinateur': ('This computer reports no battery', 'Este equipo no informa de ninguna batería', 'Dieser Computer meldet keinen Akku'),
    'En charge': ('Charging', 'Cargando', 'Wird geladen'),
    'Sur batterie': ('On battery', 'Con batería', 'Akkubetrieb'),
    'Chargée': ('Fully charged', 'Cargada', 'Vollständig geladen'),
    'Branchée, pas en charge': ('Plugged in, not charging', 'Conectada, sin cargar', 'Angeschlossen, wird nicht geladen'),
    'Mode d’alimentation': ('Power mode', 'Modo de energía', 'Energiemodus'),
    'Économie': ('Saver', 'Ahorro', 'Sparen'),
    'Normal': ('Normal', 'Normal', 'Normal'),
    'Turbo': ('Turbo', 'Turbo', 'Turbo'),
    'Autonomie maximale, processeur ralenti': ('Longest battery life, slower processor', 'Máxima autonomía, procesador más lento', 'Längste Akkulaufzeit, langsamerer Prozessor'),
    'Équilibre entre performances et consommation': ('Balance between performance and power use', 'Equilibrio entre rendimiento y consumo', 'Gleichgewicht zwischen Leistung und Verbrauch'),
    'Performances maximales, consommation plus élevée': ('Best performance, higher power use', 'Máximo rendimiento, mayor consumo', 'Höchste Leistung, höherer Verbrauch'),
    'Mode non appliqué : droits insuffisants ou service arrêté': ('Mode not applied: missing rights or service stopped', 'Modo no aplicado: permisos insuficientes o servicio detenido', 'Modus nicht angewendet: fehlende Rechte oder Dienst gestoppt'),
    'Notifications': ('Notifications', 'Notificaciones', 'Benachrichtigungen'),
    'Tout effacer': ('Clear all', 'Borrar todo', 'Alle löschen'),
    'Ne pas déranger': ('Do not disturb', 'No molestar', 'Nicht stören'),
    'Aucune nouvelle notification': ('No new notifications', 'No hay notificaciones nuevas', 'Keine neuen Benachrichtigungen'),
    'Ignorer': ('Dismiss', 'Descartar', 'Schließen'),
    'Mois précédent': ('Previous month', 'Mes anterior', 'Vorheriger Monat'),
    'Mois suivant': ('Next month', 'Mes siguiente', 'Nächster Monat'),
    'Revenir à aujourd’hui': ('Back to today', 'Volver a hoy', 'Zurück zu heute'),
}


def _t(text):
    """Texte dans la langue de l'interface (le français sert de clé)."""
    row = _TR.get(text)
    return row[_COL[_LANG]] if row and _LANG in _COL else text


MONTHS = {
    "fr": "janvier février mars avril mai juin juillet août septembre octobre novembre décembre",
    "en": "January February March April May June July August September October November December",
    "es": "enero febrero marzo abril mayo junio julio agosto septiembre octubre noviembre diciembre",
    "de": "Januar Februar März April Mai Juni Juli August September Oktober November Dezember",
}
DAYS = {  # lundi d'abord
    "fr": "lundi mardi mercredi jeudi vendredi samedi dimanche",
    "en": "Monday Tuesday Wednesday Thursday Friday Saturday Sunday",
    "es": "lunes martes miércoles jueves viernes sábado domingo",
    "de": "Montag Dienstag Mittwoch Donnerstag Freitag Samstag Sonntag",
}
SHORT_DAYS = {"fr": "lu ma me je ve sa di", "en": "Mo Tu We Th Fr Sa Su",
              "es": "lu ma mi ju vi sá do", "de": "Mo Di Mi Do Fr Sa So"}
FIRST_WEEKDAY = 6 if _LANG == "en" else 0  # dimanche aux États-Unis, lundi ailleurs


def today():
    """Date du jour ; WINLUX_TODAY=AAAA-MM-JJ la fige (captures reproductibles)."""
    fixed = os.environ.get("WINLUX_TODAY", "")
    try:
        return time.strptime(fixed, "%Y-%m-%d") if fixed else time.localtime()
    except ValueError:
        return time.localtime()


def month_title(year, month):
    name = MONTHS[_LANG].split()[month - 1]
    return f"{name} {year}" if _LANG != "es" else f"{name} de {year}"


def long_date(day):
    weekday = DAYS[_LANG].split()[day.tm_wday]
    month = MONTHS[_LANG].split()[day.tm_mon - 1]
    return {"en": f"{weekday}, {month} {day.tm_mday}", "es": f"{weekday}, {day.tm_mday} de {month}",
            "de": f"{weekday}, {day.tm_mday}. {month}"}.get(_LANG, f"{weekday} {day.tm_mday} {month}")


# ── Son : sortie par défaut et flux des applications ────────────────────────

def _run(args, timeout=2):
    # pactl en locale C : en français son JSON écrit « 0,00 » (JSON invalide).
    env = dict(os.environ, LC_ALL="C", LANG="C") if args and args[0] == "pactl" else None
    try:
        result = subprocess.run(args, capture_output=True, text=True, timeout=timeout, env=env)
        return result.stdout if result.returncode == 0 else None
    except (OSError, subprocess.SubprocessError):
        return None


def _percent(volume):
    levels = []
    for channel in (volume or {}).values():
        try: levels.append(int(str(channel.get("value_percent", "0")).strip().rstrip("%")))
        except (ValueError, AttributeError): pass
    return max(levels or [0])


def device_label(device):
    """Nom lisible d'une sortie pactl. Sur certains PC (SOF), PulseAudio donne
    la description « (null) » : le vrai nom est alors dans les propriétés."""
    properties = device.get("properties") or {}
    for value in (device.get("description"), properties.get("device.description"), properties.get("node.description"),
                  properties.get("node.nick"), properties.get("alsa.card_name")):
        if isinstance(value, str) and value.strip() and value.strip().lower() not in ("(null)", "null"):
            return value.strip()
    return ""


def distinct_labels(devices, label=None):
    """Noms affichés d'une liste de sorties ou d'entrées : deux cartes PCI
    s'appellent toutes deux « Audio interne » chez WirePlumber (#3484). Un nom
    en double reçoit le nom de sa carte, puis un numéro s'il le faut."""
    label = label or device_label
    names = [label(d) for d in devices]
    original = list(names)
    for i, device in enumerate(devices):
        if original.count(original[i]) < 2 or not names[i]:
            continue
        props = device.get("properties") or {}
        for key in ("alsa.card_name", "device.product.name", "alsa.long_card_name"):
            extra = str(props.get(key) or "").strip()
            if extra and extra.lower() not in names[i].lower():
                names[i] = f"{names[i]} ({extra})"
                break
    seen = {}
    for i, name in enumerate(names):
        seen[name] = seen.get(name, 0) + 1
        if seen[name] > 1:
            names[i] = f"{name} {seen[name]}"
    return names


def audio():
    """(moteur, volume, muet, nom de la sortie) ; moteur None sans sortie réelle.

    PipeWire/PulseAudio d'abord (la sortie « auto_null » est le puits factice
    créé quand aucune carte n'existe : ce n'est pas une sortie), puis ALSA."""
    if shutil.which("pactl"):
        default = (_run(["pactl", "get-default-sink"]) or "").strip()
        sinks = _run(["pactl", "-f", "json", "list", "sinks"])
        if default and default != "auto_null" and sinks:
            try:
                listed = json.loads(sinks)
                for sink, name in zip(listed, distinct_labels(listed)):
                    if sink.get("name") == default:
                        return ("pactl", min(100, _percent(sink.get("volume"))), bool(sink.get("mute")),
                                name or default)
            except (ValueError, TypeError, AttributeError):
                pass
    if shutil.which("wpctl"):
        output = _run(["wpctl", "get-volume", "@DEFAULT_AUDIO_SINK@"])
        found = re.search(r"Volume:\s*([0-9.]+)", output or "")
        if found:
            inspect = _run(["wpctl", "inspect", "@DEFAULT_AUDIO_SINK@"]) or ""
            name = re.search(r'node\.description = "([^"]*)"', inspect)
            return ("wpctl", min(100, round(float(found[1]) * 100)), "MUTED" in output,
                    name[1] if name and name[1].lower() not in ("(null)", "null") else _t("Sortie audio"))
    if shutil.which("amixer"):
        output = _run(["amixer", "get", "Master"])
        found = re.findall(r"\[(\d+)%\]", output or "")
        if found:
            card = ""
            try:
                first = Path("/proc/asound/cards").read_text(errors="replace").splitlines()[0]
                card = first.split(" - ", 1)[1].strip() if " - " in first else ""
            except (OSError, IndexError):
                pass
            return ("amixer", int(found[-1]), "[off]" in output, card or _t("Sortie audio"))
    return (None, 0, False, "")


def app_streams():
    """Applications qui émettent du son en ce moment (programmes .exe compris :
    Winlux nomme chaque flux d'après son exécutable). Les flux en pause
    (« corked ») n'ont pas de barre, comme dans Windows 11."""
    if not shutil.which("pactl"):
        return []
    output = _run(["pactl", "-f", "json", "list", "sink-inputs"])
    streams = []
    try:
        for entry in json.loads(output or "[]"):
            if entry.get("corked"):
                continue
            props = entry.get("properties", {})
            if props.get("media.role") == "event":
                continue  # sons système brefs
            name = (props.get("application.name") or props.get("application.process.binary")
                    or props.get("media.name") or _t("Application"))
            icon = props.get("application.icon_name") or ""
            streams.append((int(entry["index"]), name, icon, min(100, _percent(entry.get("volume"))), bool(entry.get("mute"))))
    except (ValueError, KeyError, TypeError, AttributeError):
        return []
    return streams


def volume_icon(level, muted):
    if muted or level == 0: return "audio-volume-muted-symbolic"
    return "audio-volume-low-symbolic" if level < 34 else "audio-volume-medium-symbolic" if level < 67 else "audio-volume-high-symbolic"


def power_modes():
    """Module winlux-power-modes installé à côté (ou dans le dépôt)."""
    from importlib.machinery import SourceFileLoader
    import importlib.util
    here = Path(__file__).resolve()
    for candidate in (here.with_name("winlux-power-modes.py"), here.with_name("winlux-power-modes")):
        if candidate.is_file():
            loader = SourceFileLoader("winlux_power_modes", str(candidate))
            spec = importlib.util.spec_from_loader("winlux_power_modes", loader)
            module = importlib.util.module_from_spec(spec)
            loader.exec_module(module)
            return module
    return None


def side_module(name):
    """winlux-vpn / winlux-hotspot installé à côté (ou dans le dépôt), None sinon."""
    from importlib.machinery import SourceFileLoader
    import importlib.util
    here = Path(__file__).resolve()
    for candidate in (here.with_name(name + ".py"), here.with_name(name)):
        if candidate.is_file():
            try:
                loader = SourceFileLoader(name.replace("-", "_") + "_quick", str(candidate))
                spec = importlib.util.spec_from_loader(loader.name, loader)
                module = importlib.util.module_from_spec(spec)
                loader.exec_module(module)
                return module
            except Exception:
                return None
    return None


def side_tool(name):
    """Commande de winlux-vpn / winlux-hotspot (qui se relaie lui-même vers root)."""
    if shutil.which(name): return [shutil.which(name)]
    return [sys.executable, "-B", str(Path(__file__).resolve().with_name(name + ".py"))]


def side_available(name):
    module = side_module(name)
    try: return bool(module and module.available())
    except Exception: return False


# Profil du point d'accès sans fil mobile (winlux-hotspot, même UUID).
HOTSPOT_UUID = "6a3df0b6-9cff-4e1a-9a5e-77696e6c7578"


# ── Réglages rapides : matériel présent et état réel ────────────────────────

# WINLUX_SYS_ROOT remplace « / » pour lire /sys et /proc (tests).
SYS_ROOT = Path(os.environ.get("WINLUX_SYS_ROOT", "/"))
AIRPLANE = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config")) / "winlux/airplane-mode"


def _present(relative, pattern="*"):
    try:
        return any((SYS_ROOT / relative).glob(pattern))
    except OSError:
        return False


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


def quick_hardware():
    """Tuiles et curseurs à proposer : jamais grisés, cachés sans matériel."""
    return {"wifi": _present("sys/class/ieee80211") or _present("sys/class/net", "*/wireless"),
            "bluetooth": _present("sys/class/bluetooth") and bool(shutil.which("bluetoothctl")),
            # Luminosité : rétroéclairage, écran DDC/CI ou rampes gamma ;
            # winlux-brightness dit lequel (method=none : curseur caché).
            "backlight": brightness_tool() is not None,
            "battery": bool(system_batteries(SYS_ROOT / "sys/class/power_supply")),
            # VPN et point d'accès mobile (#660) : seulement s'ils marchent ici.
            "vpn": side_available("winlux-vpn"),
            "hotspot": side_available("winlux-hotspot")}


def virtual_machine():
    """Machine virtuelle : drapeau « hypervisor » du processeur."""
    try:
        with open(SYS_ROOT / "proc/cpuinfo", encoding="utf-8", errors="replace") as cpuinfo:
            for line in cpuinfo:
                if line.startswith("flags"):
                    return "hypervisor" in line.split()
    except OSError:
        pass
    return False


def battery_level():
    for capacity in system_batteries(SYS_ROOT / "sys/class/power_supply"):
        try:
            level = max(0, min(100, int(capacity.read_text().strip())))
            status = (capacity.parent / "status").read_text().strip()
            return level, status
        except (OSError, ValueError):
            continue
    return None


def battery_icon(level, status):
    if status == "Charging": return "battery-good-charging-symbolic" if level >= 30 else "battery-low-charging-symbolic"
    return "battery-full-symbolic" if level >= 90 else "battery-good-symbolic" if level >= 50 else \
        "battery-low-symbolic" if level >= 20 else "battery-caution-symbolic"


def brightness_tool():
    """winlux-brightness installé, ou le script du dépôt à côté de celui-ci."""
    if shutil.which("winlux-brightness"): return ["winlux-brightness"]
    script = Path(__file__).resolve().with_name("winlux-brightness.py")
    return [sys.executable, str(script)] if script.is_file() else None


def brightness():
    """Luminosité en %, None sans aucun contrôle (le curseur se cache)."""
    tool = brightness_tool()
    output = _run(tool + ["get"], timeout=10) if tool else ""
    try:
        state = json.loads((output or "").strip().splitlines()[-1])
    except (IndexError, ValueError):
        return None
    if state.get("method") in (None, "none") or state.get("percent") is None: return None
    return max(0, min(100, int(state["percent"])))


def quick_state(hardware, modes_module=None):
    """État lu sur la machine (appelé hors de la boucle GTK : commandes lentes)."""
    state = {"airplane": AIRPLANE.exists()}
    if hardware["wifi"] and shutil.which("nmcli"):
        state["wifi_on"] = (_run(["nmcli", "-t", "-f", "WIFI", "radio"]) or "").strip() == "enabled"
        for line in (_run(["nmcli", "-t", "-f", "TYPE,UUID,NAME", "connection", "show", "--active"]) or "").splitlines():
            kind, _, rest = line.partition(":")
            ident, _, name = rest.partition(":")
            if kind != "802-11-wireless" or not name:
                continue
            # Le point d'accès partagé par une carte (mode « ap ») n'est pas le
            # réseau auquel le PC est connecté (#3489).
            if ident == HOTSPOT_UUID or \
                    (_run(["nmcli", "-g", "802-11-wireless.mode", "connection", "show", "uuid", ident]) or "").strip() == "ap":
                continue
            state["wifi_name"] = name.replace("\\:", ":")
            break
    route = _run(["ip", "-4", "route", "show", "default"]) or ""
    state["online"] = bool(route.strip())
    if hardware.get("vpn") or hardware.get("hotspot"):
        # Connexions VPN (la plus récemment utilisée d'abord) et point d'accès.
        vpns = []
        for line in (_run(["nmcli", "-t", "-f", "TYPE,UUID,ACTIVE,TIMESTAMP,NAME", "connection", "show"]) or "").splitlines():
            parts = line.split(":", 4)
            if len(parts) < 5: continue
            kind, ident, active, stamp, name = parts
            if kind in ("vpn", "wireguard"):
                vpns.append({"uuid": ident, "active": active == "yes", "stamp": int(stamp) if stamp.isdigit() else 0,
                             "name": name.replace("\\:", ":")})
            elif ident == HOTSPOT_UUID:
                state["hotspot_on"] = active == "yes"
        state["vpns"] = sorted(vpns, key=lambda item: -item["stamp"])
    if hardware["bluetooth"]:
        state["bluetooth_on"] = "Powered: yes" in (_run(["bluetoothctl", "show"], timeout=3) or "")
    if hardware["backlight"]:
        state["brightness"] = brightness()
    if hardware["battery"] and modes_module:
        try:
            source, available, active = modes_module.detect()
        except Exception:
            source, available, active = None, [], None
        if "saver" in available:
            state["saver"] = (source, active == "saver")
    tool = shutil.which("winlux-ambiance")
    if tool:
        values = dict(line.split("=", 1) for line in (_run([tool, "status"], timeout=5) or "").splitlines() if "=" in line)
        if values.get("supported") == "1":
            state["night"] = values.get("nightlight") == "on"
    return state


def quick_tiles(hardware, state, in_vm):
    """(clé, titre, icône, actif, détail) dans l'ordre de Windows 11."""
    tiles = []
    if hardware["wifi"]:
        tiles.append(("wifi", state.get("wifi_name") or _t("Wi-Fi"), "network-wireless-symbolic",
                      bool(state.get("wifi_on")) and not state.get("airplane"), True))
    else:
        # Sans carte Wi-Fi (VM, PC fixe) : la connexion filaire, jamais « Wi-Fi indisponible ».
        tiles.append(("ethernet", _t("Ethernet virtuel") if in_vm else _t("Ethernet"), "network-wired-symbolic",
                      bool(state.get("online")), False))
    if hardware["bluetooth"]:
        tiles.append(("bluetooth", _t("Bluetooth"), "bluetooth-active-symbolic",
                      bool(state.get("bluetooth_on")) and not state.get("airplane"), True))
    if hardware["wifi"] or hardware["bluetooth"]:
        tiles.append(("airplane", _t("Mode avion"), "airplane-mode-symbolic", bool(state.get("airplane")), False))
    if hardware.get("vpn"):
        active = [item["name"] for item in state.get("vpns", []) if item["active"]]
        tiles.append(("vpn", active[0] if active else _t("VPN"), "network-vpn-symbolic", bool(active), True))
    if hardware.get("hotspot"):
        tiles.append(("hotspot", _t("Point d’accès mobile"), "network-wireless-hotspot-symbolic",
                      bool(state.get("hotspot_on")), True))
    if "saver" in state:
        tiles.append(("saver", _t("Économiseur de batterie"), "power-profile-power-saver-symbolic", state["saver"][1], False))
    if "night" in state:
        tiles.append(("night", _t("Éclairage nocturne"), "night-light-symbolic", state["night"], False))
    tiles.append(("accessibility", _t("Accessibilité"), "preferences-desktop-accessibility-symbolic", False, False))
    return tiles


STATE = Path(os.environ.get("XDG_STATE_HOME", Path.home() / ".local/state")) / "winlux/notifications.json"
CARDS_PER_PAGE = 50  # cartes construites à l'ouverture, puis à chaque bas de défilement
DND = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config")) / "winlux/do-not-disturb"


# ── Apparence ───────────────────────────────────────────────────────────────

# Même palette que winlux-start-menu.py (contraste vérifié par test-shell-contrast.py).
PALETTES = {
    "dark": {"bg": "#242238", "fg": "#f7f5ff", "border": "#6b5f92", "dim": "#c4bee0", "button": "#322e4a",
             "hover": "#433b60", "disabled": "#9a93b8", "accent": "#b19af9", "on_accent": "#1b1530",
             "trough": "#4a4466", "card": "#2e2b45"},
    "light": {"bg": "#f6f4fc", "fg": "#1f1b2e", "border": "#c9c0e6", "dim": "#5e5778", "button": "#ffffff",
              "hover": "#e4ddf7", "disabled": "#6c6585", "accent": "#6a3df0", "on_accent": "#ffffff",
              "trough": "#d9d2ee", "card": "#ffffff"},
}
POPUP_CSS = Template("""
  #winlux-popup { background: $bg; color: $fg; }
  #winlux-popup .panel { background: $bg; color: $fg; border: 1px solid $border; border-radius: 8px; }
  #winlux-popup box, #winlux-popup grid, #winlux-popup scrolledwindow, #winlux-popup viewport,
  #winlux-popup list, #winlux-popup row { background: transparent; border: none; }
  #winlux-popup label, #winlux-popup image, #winlux-popup scale value { color: $fg; text-shadow: none; }
  #winlux-popup .title { font-weight: bold; }
  #winlux-popup .dim, #winlux-popup .dim label { color: $dim; }
  #winlux-popup .footer { background: $card; border-top: 1px solid $border; border-radius: 0 0 8px 8px; }
  #winlux-popup button { padding: 6px 10px; border-radius: 5px; background: $button; color: $fg;
                         border: 1px solid $border; box-shadow: none; text-shadow: none; }
  #winlux-popup button:hover { background: $hover; }
  #winlux-popup button.flat { background: transparent; border-color: transparent; }
  #winlux-popup button.flat:hover { background: $hover; }
  #winlux-popup button.header { padding: 2px 0; }
  #winlux-popup button.icon { padding: 6px; min-width: 20px; min-height: 20px; }
  #winlux-popup button:disabled, #winlux-popup button:disabled label, #winlux-popup scale:disabled value { color: $disabled; }
  #winlux-popup button.mode { padding: 10px 6px; }
  #winlux-popup button.mode:checked { background: $accent; border-color: $accent; }
  #winlux-popup button.mode:checked label, #winlux-popup button.mode:checked image { color: $on_accent; }
  #winlux-popup scale trough { min-height: 4px; background: $trough; border: none; border-radius: 2px; }
  #winlux-popup scale highlight { background: $accent; border-radius: 2px; }
  #winlux-popup scale slider { background: $accent; border: 3px solid $bg; min-width: 18px; min-height: 18px;
                               border-radius: 50%; box-shadow: 0 0 0 1px $border; }
  #winlux-popup .card { background: $card; border: 1px solid $border; border-radius: 6px; }
  #winlux-popup switch { background: $trough; border: 1px solid $border; }
  #winlux-popup switch:checked { background: $accent; }
  /* Curseur blanc comme dans Paramètres : sombre, il faisait croire l'interrupteur allumé (#836). */
  #winlux-popup switch slider { background: #ffffff; border: 1px solid $border; }
  #winlux-popup switch image { color: transparent; }
  #winlux-popup switch:checked slider { background: $on_accent; }
  #winlux-popup button.day { padding: 0; min-width: 40px; min-height: 40px; border-radius: 50%;
                             background: transparent; border: 1px solid transparent; }
  #winlux-popup button.day:hover { background: $hover; }
  #winlux-popup button.day.other label { color: $dim; }
  #winlux-popup button.day.selected { border-color: $accent; }
  #winlux-popup button.day.today { background: $accent; border-color: $accent; }
  #winlux-popup button.day.today label { color: $on_accent; font-weight: bold; }
  #winlux-popup .weekday { color: $dim; font-size: smaller; }
  #winlux-popup button.tile { padding: 12px 6px; min-height: 22px; }
  #winlux-popup button.tile:checked, #winlux-popup button.tile-arrow.on { background: $accent; border-color: $accent; }
  #winlux-popup button.tile:checked image, #winlux-popup button.tile-arrow.on image { color: $on_accent; }
  #winlux-popup button.tile.split { border-top-right-radius: 0; border-bottom-right-radius: 0; }
  #winlux-popup button.tile-arrow { padding: 6px 2px; border-top-left-radius: 0; border-bottom-left-radius: 0; border-left-width: 0; }
  #winlux-popup .tile-label { font-size: smaller; }
""")


def dark_theme():
    forced=os.environ.get("GTK_THEME")
    if forced:return "dark" in forced.casefold()  # GTK ignore alors la préférence
    settings=Gtk.Settings.get_default()
    name=(settings.get_property("gtk-theme-name") or "").casefold()
    if name.startswith("winlux-"): return "-dark" in name  # thème de winlux-personalize
    return bool(settings.get_property("gtk-application-prefer-dark-theme")) or "dark" in name


def reveal(widget, visible):
    """Affiche ou cache entièrement une section (jamais grisée ni vide)."""
    if visible:
        widget.set_no_show_all(False); widget.show_all(); widget.set_no_show_all(True)
    else:
        widget.hide()


def rounded(region, x, y, width, height, radius):
    """Ajoute un rectangle aux coins arrondis à une région cairo (ligne à ligne)."""
    if width <= 0 or height <= 0: return
    radius = min(radius, width // 2, height // 2)
    region.union(cairo.RectangleInt(x, y + radius, width, height - 2 * radius))
    for row in range(radius):
        inset = radius - int(round(math.sqrt(radius * radius - (radius - row - 0.5) ** 2)))
        region.union(cairo.RectangleInt(x + inset, y + row, width - 2 * inset, 1))
        region.union(cairo.RectangleInt(x + inset, y + height - 1 - row, width - 2 * inset, 1))


class Popup(Gtk.Application):
    KINDS = {"volume": "volume", "power": "power", "calendar": "center", "notifications": "center", "center": "center",
             "quick": "quick"}

    def __init__(self,kind):
        self.kind=self.KINDS[kind]
        super().__init__(application_id="org.winlux.Popup."+self.kind,flags=Gio.ApplicationFlags.FLAGS_NONE)
        self.window=None;self.timer=0;self.child=None;self.backend=None
        self.updating=False;self.anchor=None;self.modes_busy=False;self.refresh_source=0

    # ── Ouverture, ancrage et fermeture ─────────────────────────────────────

    def hide(self,*_):
        if self.window.has_grab():self.window.grab_remove()
        self.window.get_display().get_default_seat().ungrab()
        self.window.hide()
        return True

    def activate_seat(self):
        if self.window.get_visible():
            # owner_events=True : les clics dans le panneau restent livrés à ses
            # boutons et curseurs ; seuls les clics extérieurs arrivent à outside.
            self.pointer_status=self.window.get_display().get_default_seat().grab(
                self.window.get_window(),Gdk.SeatCapabilities.POINTER,True,None,None,None,None)
            if self.pointer_status==Gdk.GrabStatus.SUCCESS:self.window.grab_add()
        return False

    def outside(self,_,event):
        x,y=self.window.get_position();width,height=self.window.get_size()
        if not (x<=event.x_root<x+width and y<=event.y_root<y+height):return self.hide()
        return False

    def do_activate(self):
        if self.window and self.window.get_visible():self.hide();return
        # Langue changée depuis le lancement (Paramètres > Heure et langue) :
        # le panneau resté en mémoire gardait l'ancienne ; il se relance.
        # Après la réponse à l'activation, sinon le lanceur restait seul.
        if _interface_lang()!=_LANG:
            GLib.idle_add(os.execv,sys.executable,[sys.executable,os.path.abspath(sys.argv[0])]+sys.argv[1:])
            return
        if not self.window:self.build()
        self.on_open()
        self.window.show_all()
        self.refresh()
        self.start_refresh()
        self.window.present()
        display=self.window.get_display()
        monitor=display.get_monitor_at_point(*display.get_default_seat().get_pointer().get_position()[1:])
        self.anchor=(monitor.get_workarea(),monitor.get_geometry())
        if self.kind=="center":self.fit_center()
        self.place()
        GLib.idle_add(self.activate_seat)

    def place(self,*_):
        """Coin de l'écran côté barre : en bas à droite, en haut si la barre y est,
        en bas à gauche avec une barre verticale à gauche (#110)."""
        if not self.anchor or not self.window.get_visible():return
        area,screen=self.anchor
        width,height=self.window.get_size()
        top=area.y>screen.y  # la zone utile commence sous une barre placée en haut
        left=area.x>screen.x  # barre verticale à gauche (#110) : près de l'heure, en bas à gauche
        x=area.x+12 if left else area.x+area.width-width-12
        y=area.y+12 if top else area.y+area.height-height-12
        # Jamais au-dessus du bord de l'écran (#1344) : l'en-tête reste visible.
        x=max(area.x,x);y=max(area.y,y)
        if self.window.get_position()!=(x,y):self.window.move(x,y)

    def shape(self,widget,allocation):
        """Coins arrondis sans compositeur : la fenêtre prend la forme de ses panneaux."""
        if cairo is None:return
        region=cairo.Region()
        for panel in self.panels:
            if not panel.get_visible():continue
            child=panel.get_allocation()
            rounded(region,child.x,child.y,child.width,child.height,8)
        if not region.is_empty():
            self.window.shape_combine_region(region)
        GLib.idle_add(self.place)

    def build(self):
        titles={"volume":_t("Volume Winlux"),"power":_t("Alimentation Winlux"),"center":_t("Notifications et calendrier"),
                "quick":_t("Réglages rapides")}
        self.window=Gtk.ApplicationWindow(application=self,title=titles[self.kind])
        self.window.set_name("winlux-popup")
        # Même palette que le menu Démarrer, au-dessus du gtk.css utilisateur.
        self.css=Gtk.CssProvider()
        Gtk.StyleContext.add_provider_for_screen(self.window.get_screen(),self.css,Gtk.STYLE_PROVIDER_PRIORITY_USER+1)
        settings=Gtk.Settings.get_default()
        for name in ("gtk-theme-name","gtk-application-prefer-dark-theme"):
            settings.connect("notify::"+name,lambda *_:self.apply_theme())
        self.apply_theme()
        self.window.set_decorated(False);self.window.set_resizable(False)
        self.window.set_skip_taskbar_hint(True);self.window.set_skip_pager_hint(True)
        self.window.set_type_hint(Gdk.WindowTypeHint.UTILITY);self.window.set_keep_above(True)
        self.window.add_events(Gdk.EventMask.BUTTON_PRESS_MASK)
        self.window.connect("button-press-event",self.outside)
        self.window.connect("key-press-event",lambda _,event:self.hide() if event.keyval==Gdk.KEY_Escape else False)
        self.window.connect("focus-out-event",lambda *_:self.hide())
        self.outer=Gtk.Box(orientation=Gtk.Orientation.VERTICAL,spacing=12)
        self.window.add(self.outer)
        self.panels=[]
        getattr(self,"build_"+self.kind)()
        self.window.connect("size-allocate",self.shape)

    def panel(self,width=360):
        frame=Gtk.Box(orientation=Gtk.Orientation.VERTICAL,spacing=0)
        frame.get_style_context().add_class("panel")
        frame.set_size_request(width,-1)
        body=Gtk.Box(orientation=Gtk.Orientation.VERTICAL,spacing=12,margin=16)
        frame.pack_start(body,True,True,0)
        self.outer.pack_start(frame,False,False,0)
        self.panels.append(frame)
        return frame,body

    def footer(self,frame,label,callback):
        bar=Gtk.Box(spacing=8);bar.get_style_context().add_class("footer")
        inner=Gtk.Box(spacing=8,margin=10,margin_start=16,margin_end=16);bar.pack_start(inner,True,True,0)
        button=Gtk.Button(label=label);button.get_style_context().add_class("flat")
        button.connect("clicked",lambda *_:callback())
        inner.pack_end(button,False,False,0)
        frame.pack_end(bar,False,False,0)
        return inner

    def label(self,text="",*classes,**props):
        props.setdefault("xalign",0)
        widget=Gtk.Label(label=text,**props)
        for name in classes:widget.get_style_context().add_class(name)
        return widget

    def icon_button(self,icon,tooltip,callback,*classes):
        button=Gtk.Button.new_from_icon_name(icon,Gtk.IconSize.BUTTON)
        for name in ("icon","flat")+classes:button.get_style_context().add_class(name)
        button.set_tooltip_text(tooltip);button.get_accessible().set_name(tooltip)
        button.connect("clicked",lambda *_:callback())
        return button

    def apply_theme(self):
        self.css.load_from_data(POPUP_CSS.substitute(PALETTES["dark" if dark_theme() else "light"]).encode())

    def on_open(self):
        if self.kind=="power":self.refresh_modes()
        if self.kind=="quick":self.quick_stamp=0
        if self.kind=="center":
            self.shown_month=None;self.selected=None
            now=today();self.month=(now.tm_year,now.tm_mon)

    def command(self,args):
        if self.child and self.child.poll() is None:return
        self.child=subprocess.Popen(args,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)

    def settings(self,page):
        self.hide()
        try:subprocess.Popen(["winlux-shell-app","settings",page],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        except OSError:pass

    def refresh(self):
        # Rafraîchi chaque seconde tant que le panneau est ouvert ; caché, le
        # minuteur s'arrête : le processus résident ne se réveille plus (#3315).
        if not self.window or not self.window.get_visible():
            self.refresh_source=0
            return False
        getattr(self,"refresh_"+self.kind)()
        return True

    def start_refresh(self):
        if not self.refresh_source:self.refresh_source=GLib.timeout_add_seconds(1,self.refresh)

    # ── Son ─────────────────────────────────────────────────────────────────

    def build_volume(self):
        frame,body=self.panel()
        # Sortie absente : message seul, sans curseur grisé (la section est cachée).
        self.missing=Gtk.Box(orientation=Gtk.Orientation.VERTICAL,spacing=4)
        self.missing.pack_start(self.label(_t("Aucune sortie audio détectée"),"title"),False,False,0)
        self.missing.pack_start(self.label(_t("Branchez un casque ou des haut-parleurs, puis rouvrez ce panneau."),"dim",wrap=True,max_width_chars=40),False,False,0)
        self.missing.set_no_show_all(True)
        body.pack_start(self.missing,False,False,0)
        self.output=Gtk.Box(orientation=Gtk.Orientation.VERTICAL,spacing=6)
        row=Gtk.Box(spacing=6)
        self.mute=self.icon_button("audio-volume-high-symbolic",_t("Muet / rétablir"),self.toggle_mute)
        self.slider=Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL,0,100,1)
        self.slider.set_draw_value(False);self.slider.set_hexpand(True)
        self.slider.set_tooltip_text(_t("Volume de sortie"))
        self.slider.get_accessible().set_name(_t("Volume de sortie, en pourcentage"))
        self.slider.connect("value-changed",self.change_volume)
        self.value=self.label("",width_chars=4,xalign=1)
        row.pack_start(self.mute,False,False,0);row.pack_start(self.slider,True,True,0);row.pack_start(self.value,False,False,0)
        self.output.pack_start(row,False,False,0)
        self.device=self.label("","dim",ellipsize=3,max_width_chars=40)
        self.output.pack_start(self.device,False,False,0)
        # Mélangeur : une barre par application qui joue du son en ce moment.
        self.apps=Gtk.Box(orientation=Gtk.Orientation.VERTICAL,spacing=8)
        self.output.pack_start(self.apps,False,False,6)
        self.output.set_no_show_all(True)
        body.pack_start(self.output,False,False,0)
        self.apps_key=None;self.app_rows={}
        self.footer(frame,_t("Paramètres du son"),lambda:self.settings("3"))

    def toggle_mute(self):
        if self.backend=="pactl":self.command(["pactl","set-sink-mute","@DEFAULT_SINK@","toggle"])
        elif self.backend=="wpctl":self.command(["wpctl","set-mute","@DEFAULT_AUDIO_SINK@","toggle"])
        elif self.backend=="amixer":self.command(["amixer","set","Master","toggle"])
        GLib.timeout_add(250,lambda:(self.refresh(),False)[1])

    def change_volume(self,slider):
        self.value.set_text(f"{round(slider.get_value())}")
        if self.updating:return
        if self.timer:GLib.source_remove(self.timer)
        self.timer=GLib.timeout_add(120,self.set_volume)

    def set_volume(self):
        self.timer=0
        if self.child and self.child.poll() is None:
            self.timer=GLib.timeout_add(60,self.set_volume)
            return False
        value=round(self.slider.get_value())
        if self.backend=="pactl":self.command(["pactl","set-sink-volume","@DEFAULT_SINK@",f"{value}%"])
        elif self.backend=="wpctl":self.command(["wpctl","set-volume","-l","1","@DEFAULT_AUDIO_SINK@",f"{value}%"])
        elif self.backend=="amixer":self.command(["amixer","set","Master",f"{value}%"])
        return False

    def app_row(self,index,name,icon):
        box=Gtk.Box(orientation=Gtk.Orientation.VERTICAL,spacing=2)
        head=Gtk.Box(spacing=8)
        image=Gtk.Image.new_from_icon_name(icon if icon and Gtk.IconTheme.get_default().has_icon(icon)
                                           else "application-x-executable-symbolic",Gtk.IconSize.MENU)
        head.pack_start(image,False,False,0)
        head.pack_start(self.label(name,ellipsize=3,max_width_chars=34),True,True,0)
        box.pack_start(head,False,False,0)
        row=Gtk.Box(spacing=6)
        mute=self.icon_button("audio-volume-high-symbolic",_t("Couper le son de {name}").format(name=name),
                              lambda:subprocess.Popen(["pactl","set-sink-input-mute",str(index),"toggle"],
                                                      stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL))
        scale=Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL,0,100,1)
        scale.set_draw_value(False);scale.set_hexpand(True)
        scale.get_accessible().set_name(_t("Volume de {name}").format(name=name))
        value=self.label("",width_chars=4,xalign=1)
        def changed(scale,index=index,value=value):
            value.set_text(f"{round(scale.get_value())}")
            if not self.updating:
                subprocess.Popen(["pactl","set-sink-input-volume",str(index),f"{round(scale.get_value())}%"],
                                 stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        scale.connect("value-changed",changed)
        row.pack_start(mute,False,False,0);row.pack_start(scale,True,True,0);row.pack_start(value,False,False,0)
        box.pack_start(row,False,False,0)
        return box,mute,scale,value

    def refresh_apps(self):
        streams=app_streams()
        key=tuple((index,name) for index,name,_,_,_ in streams)
        if key!=self.apps_key:
            self.apps_key=key;self.app_rows={}
            for child in self.apps.get_children():self.apps.remove(child)
            if streams:self.apps.pack_start(self.label(_t("Mélangeur de volume"),"title"),False,False,0)
            for index,name,icon,_,_ in streams:
                box,mute,scale,value=self.app_row(index,name,icon)
                self.apps.pack_start(box,False,False,0);self.app_rows[index]=(mute,scale,value)
            self.apps.show_all()
        for index,_,_,level,muted in streams:
            mute,scale,value=self.app_rows.get(index,(None,None,None))
            if not scale:continue
            mute.get_image().set_from_icon_name(volume_icon(level,muted),Gtk.IconSize.BUTTON)
            if not scale.get_state_flags() & Gtk.StateFlags.ACTIVE:
                self.updating=True;scale.set_value(level);value.set_text(f"{level}");self.updating=False

    def refresh_volume(self):
        self.backend,value,muted,device=audio()
        reveal(self.missing,not self.backend)
        if not self.backend:
            self.output.hide()
            return
        if not self.output.get_visible():reveal(self.output,True)
        self.mute.get_image().set_from_icon_name(volume_icon(value,muted),Gtk.IconSize.BUTTON)
        self.device.set_text(_t("Sortie : ")+device)
        if not self.timer and not (self.child and self.child.poll() is None) and not self.slider.get_state_flags() & Gtk.StateFlags.ACTIVE:
            self.updating=True;self.slider.set_value(value);self.value.set_text(f"{value}");self.updating=False
        self.refresh_apps()

    # ── Alimentation ────────────────────────────────────────────────────────

    MODE_LABELS = (("saver", "Économie", "power-profile-power-saver-symbolic", "Autonomie maximale, processeur ralenti"),
                   ("balanced", "Normal", "power-profile-balanced-symbolic", "Équilibre entre performances et consommation"),
                   ("performance", "Turbo", "power-profile-performance-symbolic", "Performances maximales, consommation plus élevée"))

    def build_power(self):
        frame,body=self.panel()
        self.battery=self.label("","title");self.battery_detail=self.label("","dim")
        body.pack_start(self.battery,False,False,0);body.pack_start(self.battery_detail,False,False,0)
        # Mode d'alimentation : seulement les modes que la machine sait appliquer.
        self.modes=Gtk.Box(orientation=Gtk.Orientation.VERTICAL,spacing=8)
        self.modes.pack_start(self.label(_t("Mode d’alimentation"),"title"),False,False,0)
        self.mode_row=Gtk.Box(spacing=6,homogeneous=True)
        self.modes.pack_start(self.mode_row,False,False,0)
        self.mode_hint=self.label("","dim",wrap=True,max_width_chars=40)
        self.modes.pack_start(self.mode_hint,False,False,0)
        self.modes.set_no_show_all(True)
        body.pack_start(self.modes,False,False,4)
        self.mode_buttons={};self.mode_state=(None,[],None);self.modes_module=power_modes()
        actions=Gtk.Box(spacing=8,homogeneous=True)
        for title,icon,action in [(_t("Redémarrer"),"system-reboot-symbolic","reboot"),(_t("Éteindre"),"system-shutdown-symbolic","poweroff")]:
            button=Gtk.Button(label=title,image=Gtk.Image.new_from_icon_name(icon,Gtk.IconSize.BUTTON),always_show_image=True)
            button.connect("clicked",lambda _,value=action:self.power_action(value))
            actions.pack_start(button,True,True,0)
        body.pack_start(actions,False,False,0)
        self.footer(frame,_t("Options d’alimentation"),lambda:self.settings("23"))

    def refresh_modes(self):
        """Détection en arrière-plan (powerprofilesctl/tuned-adm peuvent tarder)."""
        if self.modes_busy or not self.modes_module:return
        self.modes_busy=True
        def worker():
            try:state=self.modes_module.detect()
            except Exception:state=(None,[],None)
            GLib.idle_add(self.show_modes,state)
        threading.Thread(target=worker,daemon=True).start()

    def show_modes(self,state):
        self.modes_busy=False
        self.mode_state=state
        _,available,active=state
        if [m for m in self.mode_buttons]!=available:
            for child in self.mode_row.get_children():self.mode_row.remove(child)
            self.mode_buttons={}
            for mode,title,icon,_ in self.MODE_LABELS:
                if mode not in available:continue
                button=Gtk.ToggleButton()
                content=Gtk.Box(orientation=Gtk.Orientation.VERTICAL,spacing=4)
                theme=Gtk.IconTheme.get_default()
                content.pack_start(Gtk.Image.new_from_icon_name(icon if theme.has_icon(icon) else "battery-good-symbolic",Gtk.IconSize.LARGE_TOOLBAR),False,False,0)
                content.pack_start(Gtk.Label(label=_t(title)),False,False,0)
                button.add(content);button.get_style_context().add_class("mode")
                button.get_accessible().set_name(_t(title))
                button.connect("toggled",lambda b,value=mode:self.choose_mode(b,value))
                self.mode_row.pack_start(button,True,True,0);self.mode_buttons[mode]=button
        self.updating=True
        for mode,button in self.mode_buttons.items():button.set_active(mode==active)
        self.updating=False
        hint=next((_t(text) for mode,_,_,text in self.MODE_LABELS if mode==active),"")
        if self.mode_hint.get_text()!=_t("Mode non appliqué : droits insuffisants ou service arrêté") or active:
            self.mode_hint.set_text(hint)
        reveal(self.modes,bool(available))
        return False

    def choose_mode(self,button,mode):
        if self.updating:return
        if not button.get_active():
            self.updating=True;button.set_active(True);self.updating=False  # un mode reste toujours actif
            return
        self.updating=True
        for other,widget in self.mode_buttons.items():widget.set_active(other==mode)
        self.updating=False
        source=self.mode_state[0]
        def worker():
            try:done=self.modes_module.apply(mode,source)
            except Exception:done=False
            GLib.idle_add(lambda:(self.mode_hint.set_text("" if done else _t("Mode non appliqué : droits insuffisants ou service arrêté")),
                                  self.refresh_modes(),False)[-1])
        threading.Thread(target=worker,daemon=True).start()

    def power_action(self,action):
        # Même boîte de confirmation et même arrêt que le menu Démarrer.
        self.hide()
        subprocess.Popen(["/usr/bin/winlux-power","ask",action],start_new_session=True)

    def refresh_power(self):
        batteries=system_batteries("/sys/class/power_supply")
        if batteries:
            try:
                level=int(batteries[0].read_text())
                status=(batteries[0].parent/"status").read_text().strip()
                self.battery.set_text(_t("Batterie · {level} %").format(level=level))
                self.battery_detail.set_text(_t({"Charging":"En charge","Discharging":"Sur batterie","Full":"Chargée",
                                                 "Not charging":"Branchée, pas en charge"}.get(status,"Sur batterie")))
            except (OSError,ValueError):
                self.battery.set_text(_t("État de batterie indisponible"));self.battery_detail.set_text("")
        else:
            self.battery.set_text(_t("Alimentation secteur"))
            self.battery_detail.set_text(_t("Aucune batterie exposée par cet ordinateur"))
        self.power_ticks=getattr(self,"power_ticks",0)+1
        if self.power_ticks%5==0:self.refresh_modes()  # mode changé ailleurs (Paramètres)

    # ── Réglages rapides (Win+A) ────────────────────────────────────────────

    def build_quick(self):
        frame,body=self.panel(380)
        self.hardware=quick_hardware();self.in_vm=virtual_machine()
        self.modes_module=power_modes() if self.hardware["battery"] else None
        self.tile_grid=Gtk.Grid(column_spacing=10,row_spacing=12,column_homogeneous=True)
        body.pack_start(self.tile_grid,False,False,0)
        self.tiles={};self.tile_layout=None;self.quick={};self.quick_busy=False;self.quick_stamp=0
        # Luminosité : seulement avec un contrôle réel (rétroéclairage, DDC/CI, gamma).
        self.light_row=Gtk.Box(spacing=8)
        self.light_row.pack_start(Gtk.Image.new_from_icon_name("display-brightness-symbolic",Gtk.IconSize.BUTTON),False,False,6)
        self.light=Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL,5,100,1)
        self.light.set_draw_value(False);self.light.set_hexpand(True)
        self.light.set_tooltip_text(_t("Luminosité"))
        self.light.get_accessible().set_name(_t("Luminosité de l’écran, en pourcentage"))
        self.light.connect("value-changed",self.change_brightness)
        self.light_timer=0
        self.light_row.pack_start(self.light,True,True,0)
        # Valeur affichée à droite, comme le volume.
        self.light_value=self.label("",width_chars=4,xalign=1)
        self.light_value.set_name("winlux-brightness-value")
        self.light_row.pack_start(self.light_value,False,False,0)
        self.light_row.set_no_show_all(True)
        body.pack_start(self.light_row,False,False,4)
        # Volume : même réglage que le panneau Son, flèche vers le mélangeur.
        self.volume_row=Gtk.Box(spacing=6)
        self.mute=self.icon_button("audio-volume-high-symbolic",_t("Muet / rétablir"),self.toggle_mute)
        self.slider=Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL,0,100,1)
        self.slider.set_draw_value(False);self.slider.set_hexpand(True)
        self.slider.set_tooltip_text(_t("Volume de sortie"))
        self.slider.get_accessible().set_name(_t("Volume de sortie, en pourcentage"))
        self.slider.connect("value-changed",self.change_volume)
        self.value=self.label("",width_chars=4,xalign=1)
        self.volume_row.pack_start(self.mute,False,False,0);self.volume_row.pack_start(self.slider,True,True,0)
        self.volume_row.pack_start(self.value,False,False,0)
        self.volume_row.pack_start(self.icon_button("pan-end-symbolic",_t("Mélangeur de volume"),lambda:self.open_popup("volume")),False,False,0)
        self.volume_row.set_no_show_all(True)
        body.pack_start(self.volume_row,False,False,0)
        # Pied : batterie à gauche (vers le panneau Alimentation), engrenage à droite.
        bar=Gtk.Box(spacing=8);bar.get_style_context().add_class("footer")
        inner=Gtk.Box(spacing=8,margin=6,margin_start=10,margin_end=10);bar.pack_start(inner,True,True,0)
        self.battery_button=Gtk.Button();self.battery_button.get_style_context().add_class("flat")
        content=Gtk.Box(spacing=6)
        self.battery_image=Gtk.Image.new_from_icon_name("battery-good-symbolic",Gtk.IconSize.BUTTON)
        self.battery_text=self.label("")
        content.pack_start(self.battery_image,False,False,0);content.pack_start(self.battery_text,False,False,0)
        self.battery_button.add(content)
        self.battery_button.set_tooltip_text(_t("Options d’alimentation et de batterie"))
        self.battery_button.get_accessible().set_name(_t("Options d’alimentation et de batterie"))
        self.battery_button.connect("clicked",lambda *_:self.open_popup("power"))
        self.battery_button.set_no_show_all(True)
        inner.pack_start(self.battery_button,False,False,0)
        inner.pack_end(self.icon_button("emblem-system-symbolic",_t("Tous les paramètres"),self.settings_home),False,False,0)
        frame.pack_end(bar,False,False,0)

    def open_popup(self,kind):
        """Ouvre un autre panneau (mélangeur, alimentation) à la place de celui-ci."""
        self.hide()
        tool=shutil.which("winlux-popup")
        args=[tool,kind] if tool else [sys.executable,str(Path(__file__).resolve()),kind]
        subprocess.Popen(args,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,start_new_session=True)

    def settings_home(self):
        self.hide()
        try:subprocess.Popen(["winlux-shell-app","settings"],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        except OSError:pass

    def tile(self,key,title,icon,detail):
        box=Gtk.Box(orientation=Gtk.Orientation.VERTICAL,spacing=6)
        row=Gtk.Box(spacing=0)
        button=Gtk.ToggleButton()
        theme=Gtk.IconTheme.get_default()
        image=Gtk.Image.new_from_icon_name(icon if theme.has_icon(icon) else "emblem-system-symbolic",Gtk.IconSize.LARGE_TOOLBAR)
        button.add(image);button.get_style_context().add_class("tile")
        button.set_tooltip_text(title);button.get_accessible().set_name(title)
        button.connect("toggled",lambda widget,value=key:self.tile_toggled(widget,value))
        row.pack_start(button,True,True,0)
        arrow=None
        if detail:
            button.get_style_context().add_class("split")
            arrow=Gtk.Button.new_from_icon_name("pan-end-symbolic",Gtk.IconSize.BUTTON)
            arrow.get_style_context().add_class("tile-arrow")
            hint={"wifi":_t("Réseaux Wi-Fi disponibles"),"bluetooth":_t("Périphériques Bluetooth"),
                  "vpn":_t("Connexions VPN"),"hotspot":_t("Réglages du point d’accès mobile")}.get(key,title)
            arrow.set_tooltip_text(hint);arrow.get_accessible().set_name(hint)
            arrow.connect("clicked",lambda *_,value=key:self.tile_detail(value))
            row.pack_start(arrow,False,False,0)
        box.pack_start(row,False,False,0)
        label=self.label(title,"tile-label",xalign=0.5,justify=Gtk.Justification.CENTER,wrap=True,
                         lines=2,ellipsize=3,max_width_chars=12,width_chars=12)
        box.pack_start(label,False,False,0)
        return box,button,arrow,label

    def show_tiles(self):
        tiles=quick_tiles(self.hardware,self.quick,self.in_vm)
        layout=tuple((key,detail) for key,_,_,_,detail in tiles)
        if layout!=self.tile_layout:
            self.tile_layout=layout;self.tiles={}
            for child in self.tile_grid.get_children():self.tile_grid.remove(child)
            for index,(key,title,icon,_,detail) in enumerate(tiles):
                box,button,arrow,label=self.tile(key,title,icon,detail)
                self.tile_grid.attach(box,index%3,index//3,1,1);self.tiles[key]=(button,arrow,label)
            self.tile_grid.show_all()
        self.updating=True
        for key,title,_,active,_ in tiles:
            button,arrow,label=self.tiles[key]
            button.set_active(active);label.set_text(title)
            button.set_tooltip_text(title);button.get_accessible().set_name(title)
            if arrow:(arrow.get_style_context().add_class if active else arrow.get_style_context().remove_class)("on")
        self.updating=False

    def tile_toggled(self,button,key):
        if self.updating:return
        on=button.get_active()
        if arrow:=self.tiles.get(key,(None,None,None))[1]:
            (arrow.get_style_context().add_class if on else arrow.get_style_context().remove_class)("on")
        if key=="ethernet":
            self.updating=True;button.set_active(not on);self.updating=False
            self.settings("2");return
        if key=="accessibility":
            self.updating=True;button.set_active(False);self.updating=False
            self.settings("12");return
        commands=[]
        if key=="wifi":
            # winlux-wifi passe par le relais root : nmcli lancé par le compte
            # recevait « non autorisé » (pas de session active pour polkit).
            commands=[["winlux-wifi","radio","on" if on else "off"]] if shutil.which("winlux-wifi") else [["nmcli","radio","wifi","on" if on else "off"]]
            if on:AIRPLANE.unlink(missing_ok=True)
        elif key=="bluetooth":
            commands=[["bluetoothctl","power","on" if on else "off"]]
            if on:AIRPLANE.unlink(missing_ok=True)
        elif key=="airplane":
            try:
                if on:AIRPLANE.parent.mkdir(parents=True,exist_ok=True);AIRPLANE.touch(mode=0o600)
                else:AIRPLANE.unlink(missing_ok=True)
            except OSError:
                pass
            if shutil.which("winlux-wifi") and self.hardware["wifi"]:commands.append(["winlux-wifi","airplane","on" if on else "off"])
            elif self.hardware["wifi"] and shutil.which("nmcli"):commands.append(["nmcli","radio","all","off" if on else "on"])
            if self.hardware["bluetooth"]:commands.append(["bluetoothctl","power","off" if on else "on"])
        elif key=="vpn":
            # Se connecter au dernier VPN utilisé ; sans connexion, la page VPN.
            vpns=self.quick.get("vpns",[])
            if on and not vpns:
                self.updating=True;button.set_active(False);self.updating=False
                self.settings("40");return
            tool=side_tool("winlux-vpn")
            commands=[tool+["connect",vpns[0]["uuid"]]] if on else [tool+["disconnect",item["uuid"]] for item in vpns if item["active"]]
        elif key=="hotspot":
            tool=side_tool("winlux-hotspot")
            def worker():
                answer=_run(tool+["start" if on else "stop"],timeout=90)
                # Refus (même carte que la connexion, pas d'Internet) : la page dit pourquoi.
                if on and (not answer or '"ok": false' in answer):GLib.idle_add(self.settings,"41")
                GLib.idle_add(self.poll_quick,True)
            threading.Thread(target=worker,daemon=True).start()
            return
        elif key=="night":
            commands=[["winlux-ambiance","toggle"]]
        elif key=="saver":
            source=self.quick.get("saver",(None,False))[0]
            module=self.modes_module
            def worker():
                try:module.apply("saver" if on else "balanced",source)
                except Exception:pass
                GLib.idle_add(self.poll_quick,True)
            threading.Thread(target=worker,daemon=True).start()
            return
        def run_all():
            for args in commands:_run(args,timeout=10)
            GLib.idle_add(self.poll_quick,True)
        threading.Thread(target=run_all,daemon=True).start()

    def tile_detail(self,key):
        self.hide()
        try:self.open_detail(key)
        except OSError:pass

    def open_detail(self,key):
        if key=="wifi":
            # La page Wi-Fi de Paramètres (réseaux, clé, WPS), pas un outil générique.
            subprocess.Popen(["winlux-shell-app","settings","35"],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        elif key=="bluetooth":
            subprocess.Popen(["winlux-shell-app","settings","22"],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        elif key in ("vpn","hotspot"):
            subprocess.Popen(["winlux-shell-app","settings","40" if key=="vpn" else "41"],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)

    def change_brightness(self,scale):
        self.light_value.set_text(f"{round(scale.get_value())}")
        if self.updating:return
        if self.light_timer:GLib.source_remove(self.light_timer)
        self.light_timer=GLib.timeout_add(120,self.set_brightness)

    def set_brightness(self):
        self.light_timer=0
        tool=brightness_tool()
        if tool:subprocess.Popen(tool+["set",str(round(self.light.get_value()))],
                                 stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        return False

    def poll_quick(self,force=False):
        """État des tuiles lu en arrière-plan toutes les deux secondes."""
        if self.quick_busy:return False
        now=time.monotonic()
        if not force and now-self.quick_stamp<2:return False
        self.quick_busy=True;self.quick_stamp=now
        def worker():
            try:state=quick_state(self.hardware,self.modes_module)
            except Exception:state={}
            GLib.idle_add(self.apply_quick,state)
        threading.Thread(target=worker,daemon=True).start()
        return False

    def apply_quick(self,state):
        self.quick_busy=False;self.quick=state
        self.show_tiles()
        level=state.get("brightness")
        reveal(self.light_row,level is not None)
        if level is not None and not self.light_timer and not self.light.get_state_flags() & Gtk.StateFlags.ACTIVE:
            self.updating=True;self.light.set_value(max(5,level));self.light_value.set_text(f"{max(5,level)}");self.updating=False
        return False

    def refresh_quick(self):
        if self.tile_layout is None:self.show_tiles()
        self.poll_quick()
        self.backend,value,muted,_=audio()
        if bool(self.backend)!=self.volume_row.get_visible():reveal(self.volume_row,bool(self.backend))
        if self.backend:
            self.mute.get_image().set_from_icon_name(volume_icon(value,muted),Gtk.IconSize.BUTTON)
            if not self.timer and not (self.child and self.child.poll() is None) and not self.slider.get_state_flags() & Gtk.StateFlags.ACTIVE:
                self.updating=True;self.slider.set_value(value);self.value.set_text(f"{value}");self.updating=False
        battery=battery_level()
        if battery:
            level,status=battery
            self.battery_image.set_from_icon_name(battery_icon(level,status),Gtk.IconSize.BUTTON)
            self.battery_text.set_text(_t("{level} %").format(level=level))
        if bool(battery)!=self.battery_button.get_visible():reveal(self.battery_button,bool(battery))


    # ── Notifications et calendrier ─────────────────────────────────────────

    def build_center(self):
        frame,body=self.panel()
        head=Gtk.Box(spacing=8)
        head.pack_start(self.label(_t("Notifications"),"title"),True,True,0)
        self.clear=Gtk.Button(label=_t("Tout effacer"));self.clear.get_style_context().add_class("flat")
        self.clear.connect("clicked",lambda *_:self.notification_call("Clear"))
        head.pack_end(self.clear,False,False,0)
        body.pack_start(head,False,False,0)
        quiet=Gtk.Box(spacing=8)
        quiet.pack_start(self.label(_t("Ne pas déranger")),True,True,0)
        self.dnd=Gtk.Switch(valign=Gtk.Align.CENTER);self.dnd.get_accessible().set_name(_t("Ne pas déranger"))
        self.dnd.connect("notify::active",self.toggle_dnd)
        quiet.pack_end(self.dnd,False,False,0)
        body.pack_start(quiet,False,False,0)
        self.scroll=Gtk.ScrolledWindow(hscrollbar_policy=Gtk.PolicyType.NEVER)
        self.scroll.set_propagate_natural_height(True);self.scroll.set_max_content_height(340)
        self.cards=Gtk.Box(orientation=Gtk.Orientation.VERTICAL,spacing=8)
        self.scroll.add(self.cards)
        # Tout l'historique gardé par le démon se relit (#3058) : les cartes
        # s'ajoutent par tranches au bas du défilement, l'ouverture reste rapide.
        self.pending=[];self.shown={};self.reading=None
        self.empty=self.label(_t("Aucune nouvelle notification"),"dim",xalign=0.5,margin=18)
        self.scroll.connect("edge-reached",lambda _,edge:edge==Gtk.PositionType.BOTTOM and self.more_cards())
        body.pack_start(self.scroll,False,False,0)
        self.snapshot=None
        # Calendrier : panneau séparé sous les notifications, comme Windows 11.
        frame,body=self.panel()
        self.today_button=Gtk.Button(halign=Gtk.Align.START)
        for name in ("flat","header"):self.today_button.get_style_context().add_class(name)
        self.today_label=self.label("","title");self.today_button.add(self.today_label)
        self.today_button.set_tooltip_text(_t("Revenir à aujourd’hui"))
        self.today_button.connect("clicked",lambda *_:self.go_today())
        # Calendrier repliable (#1344) : sur un petit écran ou à 200 %, il
        # se replie de lui-même pour laisser voir les notifications.
        top=Gtk.Box(spacing=4)
        top.pack_start(self.today_button,True,True,0)
        self.calendar_folded=False
        self.fold_button=self.icon_button("pan-down-symbolic",_t("Réduire le calendrier"),self.toggle_calendar)
        top.pack_end(self.fold_button,False,False,0)
        body.pack_start(top,False,False,0)
        self.month_box=Gtk.Box(orientation=Gtk.Orientation.VERTICAL,spacing=12)
        body.pack_start(self.month_box,False,False,0)
        body=self.month_box
        nav=Gtk.Box(spacing=4)
        self.month_label=self.label("","title")
        nav.pack_start(self.month_label,True,True,0)
        nav.pack_end(self.icon_button("pan-down-symbolic",_t("Mois suivant"),lambda:self.shift_month(1)),False,False,0)
        nav.pack_end(self.icon_button("pan-up-symbolic",_t("Mois précédent"),lambda:self.shift_month(-1)),False,False,0)
        body.pack_start(nav,False,False,0)
        self.grid=Gtk.Grid(column_spacing=4,row_spacing=2,halign=Gtk.Align.CENTER)
        events=Gtk.EventBox();events.add(self.grid)
        events.add_events(Gdk.EventMask.SCROLL_MASK|Gdk.EventMask.SMOOTH_SCROLL_MASK)
        events.connect("scroll-event",self.scroll_month)
        body.pack_start(events,False,False,0)
        self.days=[]
        names=SHORT_DAYS[_LANG].split()
        for column in range(7):
            name=names[(column+FIRST_WEEKDAY)%7]
            self.grid.attach(self.label(name,"weekday",xalign=0.5),column,0,1,1)
        for row in range(6):
            for column in range(7):
                button=Gtk.Button(label="");button.get_style_context().add_class("day")
                button.connect("clicked",self.pick_day)
                self.grid.attach(button,column,row+1,1,1);self.days.append(button)

    def show_calendar(self,folded):
        self.month_box.set_visible(not folded)
        tooltip=_t("Afficher le calendrier") if folded else _t("Réduire le calendrier")
        self.fold_button.set_image(Gtk.Image.new_from_icon_name("pan-up-symbolic" if folded else "pan-down-symbolic",Gtk.IconSize.BUTTON))
        self.fold_button.set_tooltip_text(tooltip);self.fold_button.get_accessible().set_name(tooltip)

    def toggle_calendar(self):
        self.calendar_folded=self.month_box.get_visible()
        self.show_calendar(self.calendar_folded)
        self.fit_center(keep_fold=True)

    def fit_center(self,keep_fold=False):
        """Le panneau tient dans la zone utile de l'écran (#1344) : d'abord le
        calendrier se replie, puis la liste des notifications rétrécit et
        défile. L'en-tête (Notifications, Ne pas déranger) reste visible."""
        if not self.anchor:return
        room=self.anchor[0].height-24
        self.scroll.set_max_content_height(340)
        if not keep_fold:self.show_calendar(self.calendar_folded)
        natural=self.outer.get_preferred_height()[1]
        if natural>room and self.month_box.get_visible() and not keep_fold:
            self.show_calendar(True)
            natural=self.outer.get_preferred_height()[1]
        if natural>room:
            self.scroll.set_max_content_height(max(60,340-(natural-room)))
        self.window.resize(1,1)

    def notification_call(self,method,parameters=None):
        try:
            Gio.bus_get_sync(Gio.BusType.SESSION,None).call_sync("org.freedesktop.Notifications",
                "/org/freedesktop/Notifications","org.winlux.Notifications",method,
                parameters,None,Gio.DBusCallFlags.NONE,3000,None)
        except GLib.Error:
            pass
        self.snapshot=None;self.refresh()

    def toggle_dnd(self,switch,_):
        if self.updating:return
        try:
            DND.parent.mkdir(parents=True,exist_ok=True)
            if switch.get_active():DND.touch(mode=0o600)
            else:DND.unlink(missing_ok=True)
        except OSError:
            pass

    def notification_card(self,item):
        card=Gtk.Box(orientation=Gtk.Orientation.VERTICAL,spacing=4);card.get_style_context().add_class("card")
        inner=Gtk.Box(orientation=Gtk.Orientation.VERTICAL,spacing=4,margin=10);card.pack_start(inner,True,True,0)
        head=Gtk.Box(spacing=6)
        stamp=time.localtime(item.get("time",0))
        when=time.strftime("%H:%M" if stamp[:3]==today()[:3] else "%d/%m %H:%M",stamp)
        head.pack_start(self.label(f"{item.get('app') or _t('Application')} · {when}","dim",ellipsize=3,max_width_chars=30),True,True,0)
        head.pack_end(self.icon_button("window-close-symbolic",_t("Ignorer"),
                                       lambda identity=item.get("id",0):self.notification_call("Dismiss",GLib.Variant("(u)",(identity,)))),False,False,0)
        inner.pack_start(head,False,False,0)
        if item.get("title"):inner.pack_start(self.label(item["title"],"title",wrap=True,max_width_chars=36),False,False,0)
        if item.get("body"):inner.pack_start(self.label(item["body"],wrap=True,max_width_chars=36,lines=4,ellipsize=3),False,False,0)
        actions=item.get("actions",[])
        if len(actions)>=2:
            row=Gtk.Box(spacing=6)
            for index in range(0,len(actions)-1,2):
                button=Gtk.Button(label=actions[index+1])
                button.connect("clicked",lambda _,identity=item.get("id",0),action=actions[index]:
                               self.notification_call("Activate",GLib.Variant("(us)",(identity,action))))
                row.pack_start(button,False,False,0)
            inner.pack_start(row,False,False,0)
        return card

    def refresh_notifications(self):
        try:text=STATE.read_text(encoding="utf-8")
        except OSError:text=""
        self.updating=True;self.dnd.set_active(DND.exists());self.updating=False
        if text==self.snapshot:return
        self.snapshot=text
        try:history=json.loads(text or "[]")
        except ValueError:history=[]
        if not isinstance(history,list):history=[]
        # Centre ouvert : tout ce qu'il montre est vu, la pastille s'éteint (#3057).
        if self.window and self.window.get_visible() and any(isinstance(item,dict) and item.get("nouvelle") for item in history):
            try:
                Gio.bus_get_sync(Gio.BusType.SESSION,None).call("org.freedesktop.Notifications",
                    "/org/freedesktop/Notifications","org.winlux.Notifications","MarkSeen",
                    None,None,Gio.DBusCallFlags.NONE,3000,None,None,None)
            except GLib.Error:
                pass
        self.show_items([item for item in reversed(history) if isinstance(item,dict)])
        self.clear.set_visible(bool(history))
        self.clear.set_no_show_all(not history)
        self.cards.show_all()

    @staticmethod
    def card_key(item):
        """Ce que montre une carte : le marqueur « nouvelle » n'y paraît pas,
        MarkSeen ne la refait donc pas (#3342)."""
        return json.dumps({key:value for key,value in item.items() if key!="nouvelle"},sort_keys=True,ensure_ascii=False)

    def show_items(self,items):
        """Liste mise à jour en place (#3342) : les cartes inchangées restent,
        les nouvelles s'ajoutent en tête, les effacées partent. Autant de
        cartes qu'avant restent chargées, et la lecture reste sur la même
        carte même quand d'autres arrivent au-dessus."""
        shown=getattr(self,"shown",{})
        keep=CARDS_PER_PAGE
        for index,item in enumerate(items):
            if item.get("id") in shown:keep=max(keep,index+1)
        visible,self.pending=items[:keep],items[keep:]
        anchor=self.reading_anchor()
        if self.empty.get_parent():self.cards.remove(self.empty)
        fresh={}
        for index,item in enumerate(visible):
            identity,key=item.get("id"),self.card_key(item)
            previous=shown.pop(identity,None)
            if previous and previous[0]==key:card=previous[1]
            else:
                if previous:self.cards.remove(previous[1])
                card=self.notification_card(item);self.cards.pack_start(card,False,False,0)
            self.cards.reorder_child(card,index);fresh[identity]=(key,card)
        for _,card in shown.values():self.cards.remove(card)
        self.shown=fresh
        if not fresh:self.cards.pack_start(self.empty,False,False,0)
        if anchor:self.keep_reading(*anchor)

    def reading_anchor(self):
        """Première carte visible et son décalage, quand la liste est défilée."""
        value=self.scroll.get_vadjustment().get_value()
        if value<=0:return None
        for card in self.cards.get_children():
            area=card.get_allocation()
            if area.y+area.height>value:return card,value-area.y
        return None

    def keep_reading(self,card,offset):
        """Après la mise en page, la même carte revient au même endroit."""
        if getattr(self,"reading",None):self.cards.disconnect(self.reading)
        def placed(*_):
            self.cards.disconnect(self.reading);self.reading=None
            if card.get_parent() is self.cards:
                self.scroll.get_vadjustment().set_value(card.get_allocation().y+offset)
        self.reading=self.cards.connect_after("size-allocate",placed)

    def more_cards(self,count=CARDS_PER_PAGE):
        """Tranche suivante de l'historique (#3058), plus récentes d'abord."""
        batch,self.pending=self.pending[:count],self.pending[count:]
        shown=getattr(self,"shown",{})
        for item in batch:
            card=self.notification_card(item);self.cards.pack_start(card,False,False,0)
            shown[item.get("id")]=(self.card_key(item),card)
        self.shown=shown
        if batch:self.cards.show_all()
        return bool(batch)

    def go_today(self):
        now=today();self.month=(now.tm_year,now.tm_mon);self.selected=None;self.render_month()

    def shift_month(self,step):
        year,month=self.month
        month+=step
        if month<1:year,month=year-1,12
        if month>12:year,month=year+1,1
        self.month=(year,month);self.render_month()

    def scroll_month(self,_,event):
        direction=event.direction
        if direction==Gdk.ScrollDirection.SMOOTH:
            delta=event.get_scroll_deltas()[2]
            if abs(delta)<0.5:return True
            self.shift_month(1 if delta>0 else -1)
        elif direction in (Gdk.ScrollDirection.UP,Gdk.ScrollDirection.DOWN):
            self.shift_month(-1 if direction==Gdk.ScrollDirection.UP else 1)
        return True

    def pick_day(self,button):
        day=getattr(button,"winlux_date",None)
        if not day:return
        self.selected=day
        if day[:2]!=self.month:self.month=day[:2]
        self.render_month()

    def render_month(self):
        now=today()
        self.today_label.set_text(long_date(now))
        year,month=self.month
        self.month_label.set_text(month_title(year,month))
        weeks=calendar.Calendar(FIRST_WEEKDAY).monthdatescalendar(year,month)
        while len(weeks)<6:  # grille fixe de six semaines : le panneau ne saute pas
            last=weeks[-1][-1]
            weeks.append([last+datetime.timedelta(days=offset) for offset in range(1,8)])
        for index,button in enumerate(self.days):
            day=weeks[index//7][index%7]
            key=(day.year,day.month,day.day)
            button.winlux_date=key
            button.set_label(str(day.day))
            style=button.get_style_context()
            for name,state in (("other",day.month!=month),("today",key==tuple(now[:3])),("selected",key==self.selected)):
                (style.add_class if state else style.remove_class)(name)
            button.get_accessible().set_name(f"{day.day} {MONTHS[_LANG].split()[day.month-1]} {day.year}")
        self.shown_month=(self.month,tuple(now[:3]),self.selected)

    def refresh_center(self):
        self.refresh_notifications()
        day=tuple(today()[:3])
        if self.shown_month is None or self.shown_month!=(self.month,day,self.selected):self.render_month()


if __name__=="__main__":
    kind=sys.argv[1] if len(sys.argv)>1 else "volume"
    if kind not in Popup.KINDS:raise SystemExit(2)
    raise SystemExit(Popup(kind).run([]))
