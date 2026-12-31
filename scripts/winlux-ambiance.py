#!/usr/bin/python3
"""Ambiance de l'écran : éclairage nocturne, thème et fond d'écran selon l'heure.

Comme dans Paramètres > Système > Écran > Éclairage nocturne :
- interrupteur « Activer maintenant », intensité de 0 à 100 ;
- planning : désactivé, du coucher au lever du soleil, ou heures choisies ;
- le coucher et le lever du soleil sont calculés sans service en ligne, à
  partir des coordonnées du fuseau horaire (zone1970.tab de tzdata) ;
- au début et à la fin d'une plage du planning, l'interrupteur suit le
  planning ; entre les deux, il garde le choix de l'utilisateur ;
- passage progressif d'une couleur à l'autre.

Les couleurs sont appliquées par les rampes gamma de chaque écran (RandR,
libXrandr). Un pilote sans rampe gamma (certaines VM) rend la fonction
indisponible : Paramètres et réglages rapides la masquent.

Le même démon suit aussi Paramètres › Personnalisation (#281) : mode de
couleur automatique (clair du lever au coucher du soleil, sombre ensuite) et
fond d'écran en diaporama (dossier, intervalle, ordre aléatoire) ou « Winlux
Aube » le jour et « Winlux Nuit » le soir. Il passe par winlux-personalize.

Diaporama rapide (#1298) : jusqu'à une image toutes les 10 s, pour presque
rien. Changer de fond par winlux-personalize coûtait près de 2 s de
processeur (Python, GdkPixbuf, thème GTK réécrit, xsettings) : le démon
écrit lui-même wallpaper.json, que le bureau natif suit, et xfconf tant
qu'XFCE est là. Les images plus grandes que l'écran sont réduites une fois
pour toutes (« prepare », lancé à part, priorité basse) dans
~/.cache/winlux/diaporama : le bureau ne décode plus une 4K à chaque tour.
La position du diaporama vit en mémoire vive ($XDG_RUNTIME_DIR) : rien n'est
écrit sur le disque toutes les 10 s.

    winlux-ambiance status            état, une valeur par ligne (clé=valeur)
    winlux-ambiance set CLÉ VALEUR    NIGHTLIGHT on|off, SCHEDULE off|sun|manual,
                                      FROM HH:MM, TO HH:MM, STRENGTH 0-100,
                                      THEME_AUTO on|off, WALLPAPER fixed|slideshow|daynight,
                                      SLIDE_FOLDER DOSSIER,
                                      SLIDE_SECONDS 10|20|30|60|600|1800|3600|21600|86400,
                                      SLIDE_SHUFFLE on|off,
                                      DIM 10-100 (luminosité logicielle)
    winlux-ambiance next              image suivante du diaporama
    winlux-ambiance toggle            active ou coupe l'éclairage nocturne
    winlux-ambiance apply             applique tout de suite l'état voulu
    winlux-ambiance reset             couleurs normales sur tous les écrans
    winlux-ambiance daemon            suit le planning (lancé avec la session)
    winlux-ambiance prepare           copies du diaporama à la taille de l'écran

Réglages : ~/.config/winlux/ambiance.conf. Tests : WINLUX_AMBIANCE_FAKE=FICHIER
remplace l'écran par un fichier (rampes écrites en clair), WINLUX_AMBIANCE_NOW
fixe l'heure (AAAA-MM-JJTHH:MM), WINLUX_ZONEINFO déplace /usr/share/zoneinfo.
"""
import ctypes
import ctypes.util
import datetime as dt
import json
import math
import os
import shutil
from pathlib import Path
import sys
import time

DEFAULTS = {"NIGHTLIGHT": "off", "SCHEDULE": "off", "FROM": "21:00", "TO": "07:00",
            "STRENGTH": "50", "STAMP": "",
            "THEME_AUTO": "off", "THEME_STAMP": "", "WALLPAPER": "fixed", "WALL_STAMP": "",
            "SLIDE_FOLDER": "", "SLIDE_SECONDS": "1800", "SLIDE_SHUFFLE": "off", "SLIDE_INDEX": "-1", "SLIDE_NEXT": "0",
            "DIM": "100"}
# Clés tenues par le démon, pas par l'utilisateur.
INTERNAL = {"STAMP", "THEME_STAMP", "WALL_STAMP", "SLIDE_INDEX", "SLIDE_NEXT"}
SLIDE_SECONDS = ("10", "20", "30", "60", "600", "1800", "3600", "21600", "86400")
# Ancienne clé (minutes), relue et acceptée par « set » : 1 min ... 1 jour.
LEGACY_MINUTES = ("1", "10", "30", "60", "360", "1440")
# Position du diaporama : en mémoire vive, jamais dans ambiance.conf.
SLIDE_STATE = ("SLIDE_INDEX", "SLIDE_NEXT")
IMAGE_SUFFIXES = {".png", ".jpg", ".jpeg", ".webp", ".bmp", ".gif", ".tif", ".tiff"}
DAY_KELVIN = 6500
NIGHT_MIN_KELVIN = 2700   # intensité 100 : comparable au réglage le plus chaud de Windows
FALLBACK_SUN = ("20:00", "07:00")


# ── Réglages ────────────────────────────────────────────────────────────────

def config_path():
    base = os.environ.get("XDG_CONFIG_HOME") or str(Path.home() / ".config")
    return Path(base) / "winlux" / "ambiance.conf"


def state_path():
    """Position du diaporama, en mémoire vive (tmpfs), propre à ce fichier de réglages."""
    runtime = os.environ.get("XDG_RUNTIME_DIR")
    if not runtime or not os.path.isdir(runtime): return None
    # Nom tiré du chemin des réglages, sans hashlib : le démon ne charge pas
    # libcrypto pour si peu (quelques Mo de mémoire en moins).
    tag = str(config_path()).strip("/").replace("/", "_")[-150:]
    return Path(runtime) / f"winlux-ambiance-{tag}.slide"


def load():
    values = dict(DEFAULTS)
    raw = {}
    try:
        for line in config_path().read_text(encoding="utf-8").splitlines():
            if "=" in line and not line.lstrip().startswith("#"):
                key, value = line.split("=", 1)
                raw[key.strip()] = value.strip()
    except OSError:
        pass
    values.update((key, value) for key, value in raw.items() if key in DEFAULTS)
    # Réglage d'avant #1298, en minutes.
    if "SLIDE_SECONDS" not in raw and raw.get("SLIDE_MINUTES") in LEGACY_MINUTES:
        values["SLIDE_SECONDS"] = str(int(raw["SLIDE_MINUTES"]) * 60)
    state = state_path()
    if state is not None:
        try:
            index, due = state.read_text(encoding="utf-8").split()[:2]
            values.update(SLIDE_INDEX=index, SLIDE_NEXT=due)
        except (OSError, ValueError):
            pass
    return values


def _write_if_changed(path, text):
    """Rien n'est réécrit quand le contenu ne change pas (pas d'écriture disque inutile)."""
    try:
        if path.read_text(encoding="utf-8") == text: return
    except OSError:
        pass
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_name(path.name + ".tmp")
    temporary.write_text(text, encoding="utf-8")
    os.replace(temporary, path)


def save(values):
    state = state_path()
    keys = [key for key in DEFAULTS if state is None or key not in SLIDE_STATE]
    _write_if_changed(config_path(), "".join(f"{key}={values[key]}\n" for key in keys))
    if state is not None:
        _write_if_changed(state, f"{values['SLIDE_INDEX']} {values['SLIDE_NEXT']}\n")


def parse_clock(text):
    try:
        hours, minutes = text.strip().split(":")
        hours, minutes = int(hours), int(minutes)
    except ValueError:
        return None
    return hours * 60 + minutes if 0 <= hours < 24 and 0 <= minutes < 60 else None


def validate(key, value):
    """Valeur normalisée, ou None si elle est refusée."""
    value = value.strip()
    if key == "NIGHTLIGHT": return value if value in ("on", "off") else None
    if key == "SCHEDULE": return value if value in ("off", "sun", "manual") else None
    if key in ("FROM", "TO"):
        minutes = parse_clock(value)
        return None if minutes is None else f"{minutes // 60:02d}:{minutes % 60:02d}"
    if key == "STRENGTH":
        try: number = int(value)
        except ValueError: return None
        return str(min(100, max(0, number)))
    if key == "DIM":
        # Luminosité logicielle (winlux-brightness) : écran sans rétroéclairage
        # pilotable. Jamais sous 10 %, l'écran resterait lisible.
        try: number = int(value)
        except ValueError: return None
        return str(min(100, max(10, number)))
    if key in ("THEME_AUTO", "SLIDE_SHUFFLE"): return value if value in ("on", "off") else None
    if key == "WALLPAPER": return value if value in ("fixed", "slideshow", "daynight") else None
    if key == "SLIDE_SECONDS": return value if value in SLIDE_SECONDS else None
    if key == "SLIDE_FOLDER":
        folder = Path(value).expanduser()
        return str(folder.resolve()) if folder.is_dir() else None
    return None


def now():
    fixed = os.environ.get("WINLUX_AMBIANCE_NOW")
    if fixed:
        try: return dt.datetime.fromisoformat(fixed)
        except ValueError: pass
    return dt.datetime.now()


# ── Soleil : coordonnées du fuseau horaire, puis équation du lever ─────────

def timezone_name():
    if os.environ.get("TZ", "").strip(": "):
        return os.environ["TZ"].strip(": ")
    try:
        name = Path("/etc/timezone").read_text(encoding="utf-8").strip()
        if name: return name
    except OSError:
        pass
    try:
        target = os.readlink("/etc/localtime")
        if "zoneinfo/" in target: return target.split("zoneinfo/", 1)[1]
    except OSError:
        pass
    return ""


def _coordinate(text, degrees_digits):
    sign = -1 if text[0] == "-" else 1
    digits = text[1:]
    degrees = int(digits[:degrees_digits])
    minutes = int(digits[degrees_digits:degrees_digits + 2])
    seconds = int(digits[degrees_digits + 2:] or 0)
    return sign * (degrees + minutes / 60 + seconds / 3600)


def zone_coordinates(name):
    """(latitude, longitude) du fuseau, d'après zone1970.tab ou zone.tab."""
    if not name: return None
    folder = Path(os.environ.get("WINLUX_ZONEINFO", "/usr/share/zoneinfo"))
    for table in ("zone1970.tab", "zone.tab"):
        try:
            lines = (folder / table).read_text(encoding="utf-8").splitlines()
        except OSError:
            continue
        for line in lines:
            if line.startswith("#"): continue
            fields = line.split("\t")
            if len(fields) < 3 or fields[2] != name: continue
            position = fields[1]
            split = max(position.rfind("+"), position.rfind("-"))
            if split <= 0: continue
            try:
                latitude = _coordinate(position[:split], 2)
                longitude = _coordinate(position[split:], 3)
            except ValueError:
                continue
            return latitude, longitude
    return None


def sun_times(day, latitude, longitude, offset_hours):
    """Lever et coucher (minutes depuis minuit, heure locale) ; None l'été polaire ou l'hiver polaire."""
    n = day.timetuple().tm_yday
    gamma = 2 * math.pi / 365 * (n - 1)
    equation = 229.18 * (0.000075 + 0.001868 * math.cos(gamma) - 0.032077 * math.sin(gamma)
                         - 0.014615 * math.cos(2 * gamma) - 0.040849 * math.sin(2 * gamma))
    declination = (0.006918 - 0.399912 * math.cos(gamma) + 0.070257 * math.sin(gamma)
                   - 0.006758 * math.cos(2 * gamma) + 0.000907 * math.sin(2 * gamma)
                   - 0.002697 * math.cos(3 * gamma) + 0.00148 * math.sin(3 * gamma))
    phi = math.radians(latitude)
    cos_h = (math.cos(math.radians(90.833)) / (math.cos(phi) * math.cos(declination))
             - math.tan(phi) * math.tan(declination))
    if cos_h < -1 or cos_h > 1: return None
    hour_angle = math.degrees(math.acos(cos_h))
    noon = 720 - 4 * longitude - equation + offset_hours * 60
    return (round(noon - 4 * hour_angle) % 1440, round(noon + 4 * hour_angle) % 1440)


def sun_window(moment):
    """(coucher, lever) en « HH:MM », et True s'ils viennent du calcul réel."""
    coordinates = zone_coordinates(timezone_name())
    if coordinates:
        offset = moment.astimezone().utcoffset() if moment.tzinfo is None else moment.utcoffset()
        offset_hours = offset.total_seconds() / 3600 if offset is not None else 0
        result = sun_times(moment.date(), coordinates[0], coordinates[1], offset_hours)
        if result:
            sunrise, sunset = result
            return f"{sunset // 60:02d}:{sunset % 60:02d}", f"{sunrise // 60:02d}:{sunrise % 60:02d}", True
    return FALLBACK_SUN[0], FALLBACK_SUN[1], False


# ── Planning ────────────────────────────────────────────────────────────────

def schedule_window(values, moment):
    """(début, fin) de la plage de nuit en minutes, ou None sans planning."""
    if values["SCHEDULE"] == "sun":
        start, end, _ = sun_window(moment)
    elif values["SCHEDULE"] == "manual":
        start, end = values["FROM"], values["TO"]
    else:
        return None
    start, end = parse_clock(start), parse_clock(end)
    if start is None or end is None or start == end: return None
    return start, end


def scheduled_period(values, moment):
    """(nuit ?, repère de la plage en cours) ; repère vide sans planning."""
    window = schedule_window(values, moment)
    if window is None: return False, ""
    start, end = window
    minute = moment.hour * 60 + moment.minute
    day = moment.date()
    if start < end:
        night = start <= minute < end
        if night: return True, f"{day}N"
        return False, f"{day if minute >= end else day - dt.timedelta(days=1)}D"
    # Plage à cheval sur minuit (21:00 → 07:00).
    if minute >= start: return True, f"{day}N"
    if minute < end: return True, f"{day - dt.timedelta(days=1)}N"
    return False, f"{day}D"


def follow_schedule(values, moment):
    """Au changement de plage, l'interrupteur reprend la valeur du planning."""
    night, stamp = scheduled_period(values, moment)
    if stamp and stamp != values.get("STAMP"):
        values["STAMP"] = stamp
        values["NIGHTLIGHT"] = "on" if night else "off"
        return True
    return False


def target_kelvin(values):
    if values["NIGHTLIGHT"] != "on": return DAY_KELVIN
    try: strength = min(100, max(0, int(values["STRENGTH"])))
    except ValueError: strength = 50
    return round(DAY_KELVIN - (DAY_KELVIN - NIGHT_MIN_KELVIN) * strength / 100)


def kelvin_rgb(kelvin):
    """Multiplicateurs rouge, vert, bleu (0..1) pour une température de couleur."""
    kelvin = min(DAY_KELVIN, max(1000, kelvin))
    if kelvin >= DAY_KELVIN: return 1.0, 1.0, 1.0
    t = kelvin / 100
    green = (99.4708025861 * math.log(t) - 161.1195681661) / 255
    blue = 0.0 if t <= 19 else (138.5177312231 * math.log(t - 10) - 305.0447927307) / 255
    # Normalisé sur 6500 K (blanc neutre) : le rouge reste plein.
    reference_green = (99.4708025861 * math.log(65) - 161.1195681661) / 255
    reference_blue = (138.5177312231 * math.log(55) - 305.0447927307) / 255
    clamp = lambda value: min(1.0, max(0.0, value))
    return 1.0, clamp(green / reference_green), clamp(blue / reference_blue)


# ── Écrans : rampes gamma RandR ─────────────────────────────────────────────

class _Resources(ctypes.Structure):
    _fields_ = [("timestamp", ctypes.c_ulong), ("configTimestamp", ctypes.c_ulong),
                ("ncrtc", ctypes.c_int), ("crtcs", ctypes.POINTER(ctypes.c_ulong)),
                ("noutput", ctypes.c_int), ("outputs", ctypes.POINTER(ctypes.c_ulong)),
                ("nmode", ctypes.c_int), ("modes", ctypes.c_void_p)]


class _Gamma(ctypes.Structure):
    _fields_ = [("size", ctypes.c_int), ("red", ctypes.POINTER(ctypes.c_ushort)),
                ("green", ctypes.POINTER(ctypes.c_ushort)), ("blue", ctypes.POINTER(ctypes.c_ushort))]


class RandrScreens:
    """Rampes gamma de tous les CRTC de l'affichage X courant."""

    def __init__(self):
        x11 = ctypes.CDLL(ctypes.util.find_library("X11") or "libX11.so.6")
        xrandr = ctypes.CDLL(ctypes.util.find_library("Xrandr") or "libXrandr.so.2")
        x11.XOpenDisplay.restype = ctypes.c_void_p
        x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
        x11.XDefaultRootWindow.restype = ctypes.c_ulong
        x11.XDefaultRootWindow.argtypes = [ctypes.c_void_p]
        x11.XSync.argtypes = [ctypes.c_void_p, ctypes.c_int]
        x11.XCloseDisplay.argtypes = [ctypes.c_void_p]
        xrandr.XRRGetScreenResourcesCurrent.restype = ctypes.POINTER(_Resources)
        xrandr.XRRGetScreenResourcesCurrent.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
        xrandr.XRRFreeScreenResources.argtypes = [ctypes.POINTER(_Resources)]
        xrandr.XRRGetCrtcGammaSize.restype = ctypes.c_int
        xrandr.XRRGetCrtcGammaSize.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
        xrandr.XRRAllocGamma.restype = ctypes.POINTER(_Gamma)
        xrandr.XRRAllocGamma.argtypes = [ctypes.c_int]
        xrandr.XRRSetCrtcGamma.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.POINTER(_Gamma)]
        xrandr.XRRFreeGamma.argtypes = [ctypes.POINTER(_Gamma)]
        self.x11, self.xrandr = x11, xrandr
        self.display = x11.XOpenDisplay(None)
        if not self.display: raise OSError("affichage X indisponible")

    def crtcs(self):
        resources = self.xrandr.XRRGetScreenResourcesCurrent(self.display, self.x11.XDefaultRootWindow(self.display))
        if not resources: return []
        try:
            found = []
            for index in range(resources.contents.ncrtc):
                crtc = resources.contents.crtcs[index]
                size = self.xrandr.XRRGetCrtcGammaSize(self.display, crtc)
                if size > 1: found.append((crtc, size))
            return found
        finally:
            self.xrandr.XRRFreeScreenResources(resources)

    def supported(self):
        return bool(self.crtcs())

    def apply(self, rgb):
        for crtc, size in self.crtcs():
            gamma = self.xrandr.XRRAllocGamma(size)
            if not gamma: continue
            try:
                for index in range(size):
                    level = index / (size - 1)
                    gamma.contents.red[index] = int(65535 * level * rgb[0])
                    gamma.contents.green[index] = int(65535 * level * rgb[1])
                    gamma.contents.blue[index] = int(65535 * level * rgb[2])
                self.xrandr.XRRSetCrtcGamma(self.display, crtc, gamma)
            finally:
                self.xrandr.XRRFreeGamma(gamma)
        # Attendre que le serveur ait tout reçu : la commande peut se terminer aussitôt après.
        self.x11.XSync(self.display, 0)


class FakeScreens:
    """Écran simulé pour les tests : la dernière couleur est écrite dans un fichier."""

    def __init__(self, path):
        self.path = Path(path)

    def supported(self):
        return os.environ.get("WINLUX_AMBIANCE_FAKE_SUPPORTED", "1") == "1"

    def apply(self, rgb):
        self.path.write_text("%.4f %.4f %.4f\n" % rgb, encoding="ascii")


# ── Thème et fond d'écran selon l'heure (#281) ──────────────────────────────

def personalize_command():
    custom = os.environ.get("WINLUX_PERSONALIZE")
    if custom: return custom.split()
    for path in ("/usr/bin/winlux-personalize", str(Path(__file__).resolve().with_name("winlux-personalize.py"))):
        if os.path.isfile(path): return ["/usr/bin/python3", path] if path.endswith(".py") else [path]
    return None


def personalize(kind, value):
    command = personalize_command()
    if not command: return False
    import subprocess
    try:
        return subprocess.run(command + [kind, value], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                              timeout=60).returncode == 0
    except (OSError, subprocess.SubprocessError):
        return False


def sun_period(moment):
    """(nuit ?, repère) d'après le vrai coucher et lever du soleil."""
    return scheduled_period({"SCHEDULE": "sun", "FROM": "", "TO": ""}, moment)


def theme_due(values, moment):
    """'light' ou 'dark' quand le mode automatique doit changer de thème, sinon None."""
    if values["THEME_AUTO"] != "on": return None
    night, stamp = sun_period(moment)
    if not stamp or stamp == values["THEME_STAMP"]: return None
    values["THEME_STAMP"] = stamp
    return "dark" if night else "light"


def wallpaper_folder():
    return Path(os.environ.get("WINLUX_WALLPAPERS", "/usr/share/winlux")) / "wallpapers"


def daynight_due(values, moment):
    """Fond « Winlux Aube » le jour, « Winlux Nuit » le soir, au changement de plage."""
    if values["WALLPAPER"] != "daynight": return None
    night, stamp = sun_period(moment)
    if not stamp or stamp == values["WALL_STAMP"]: return None
    values["WALL_STAMP"] = stamp
    path = wallpaper_folder() / ("winlux-prisme-nuit.png" if night else "winlux-prisme-aube.png")
    return str(path) if path.is_file() else None


def sized_copy_of(stem):
    """« nom-2560x1440 » -> « nom » : copie d'une image en une autre définition."""
    base, dash, size = stem.rpartition("-")
    width, cross, height = size.partition("x")
    return base if dash and cross and width.isdigit() and height.isdigit() and base else None


def slideshow_images(folder):
    try:
        found = [p for p in Path(folder).iterdir()
                 if p.suffix.lower() in IMAGE_SUFFIXES and p.is_file() and not p.name.startswith(".")]
    except OSError:
        return []
    # #1275 : « nom.png » et ses copies « nom-2560x1440.png », « nom-3840x2160.png »
    # sont une seule image (fonds Winlux) : une diapositive, pas trois.
    stems = {p.stem for p in found}
    return sorted((str(p) for p in found if sized_copy_of(p.stem) not in stems), key=str.casefold)


def slideshow_due(values, epoch, force=False):
    """Image suivante du diaporama quand l'intervalle est passé (ou `force`), sinon None."""
    if values["WALLPAPER"] != "slideshow" or not values["SLIDE_FOLDER"]: return None
    try: due = float(values["SLIDE_NEXT"])
    except ValueError: due = 0
    if not force and epoch < due: return None
    images = slideshow_images(values["SLIDE_FOLDER"])
    interval = slide_interval(values)
    # Cadence tenue : l'image suivante part de l'échéance, pas du réveil du
    # démon (sinon chaque tour prendrait jusqu'à une seconde de retard).
    values["SLIDE_NEXT"] = str(round(due + interval if not force and 0 < due <= epoch < due + interval
                                     else epoch + interval, 1))
    if not images: return None
    try: index = int(values["SLIDE_INDEX"])
    except ValueError: index = -1
    if values["SLIDE_SHUFFLE"] == "on" and len(images) > 1:
        import random
        index = random.choice([i for i in range(len(images)) if i != index % len(images)])
    else:
        index = (index + 1) % len(images)
    values["SLIDE_INDEX"] = str(index)
    return images[index]


def slide_interval(values):
    try: seconds = int(values.get("SLIDE_SECONDS", "1800"))
    except ValueError: seconds = 1800
    return seconds if str(seconds) in SLIDE_SECONDS else 1800


# ── Diaporama rapide (#1298) ────────────────────────────────────────────────

def cache_folder():
    base = os.environ.get("XDG_CACHE_HOME") or str(Path.home() / ".cache")
    return Path(base) / "winlux" / "diaporama"


def wallpaper_json():
    base = os.environ.get("XDG_CONFIG_HOME") or str(Path.home() / ".config")
    return Path(base) / "winlux" / "wallpaper.json"


_copies = {"stamp": None, "map": {}}


def screen_copy(picture):
    """Copie déjà réduite à la taille de l'écran (« prepare »), ou l'image elle-même."""
    manifest = cache_folder() / "index.json"
    try: stamp = manifest.stat().st_mtime_ns
    except OSError: stamp = None
    if stamp != _copies["stamp"]:
        try: data = json.loads(manifest.read_text(encoding="utf-8")) if stamp else {}
        except (OSError, ValueError): data = {}
        _copies.update(stamp=stamp, map=data.get("copies", {}) if isinstance(data, dict) else {})
    entry = _copies["map"].get(picture)
    try:
        info = os.stat(picture)
        if entry and entry[0] == info.st_mtime_ns and entry[1] == info.st_size and os.path.isfile(entry[2]):
            return entry[2]
    except (OSError, TypeError, IndexError):
        pass
    return picture


def missing_copies(images):
    """Vrai si « prepare » n'a pas encore vu une de ces images (nouvelle ou modifiée)."""
    screen_copy("")
    known = _copies["map"]
    for picture in images:
        entry = known.get(picture)
        try: info = os.stat(picture)
        except OSError: continue
        if not entry or entry[0] != info.st_mtime_ns or entry[1] != info.st_size: return True
    return False


_xfconf = {"props": None}


def show_slide(picture, previous=None):
    """Pose une image du diaporama sans winlux-personalize : wallpaper.json
    (bureau natif, verrouillage) et, tant qu'XFCE est là, xfconf. Renvoie
    False si rien n'a pu être écrit (le démon repasse alors par
    winlux-personalize)."""
    import subprocess
    shown = screen_copy(picture)
    path = wallpaper_json()
    try:
        try: stored = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, ValueError): stored = {}
        if not isinstance(stored, dict): stored = {}
        stored.pop("outputs", None)
        stored.pop("color", None)  # une image remplace la couleur unie (#1293)
        stored["default"] = shown
        path.parent.mkdir(parents=True, exist_ok=True)
        temporary = path.with_name(path.name + ".tmp")
        temporary.write_text(json.dumps(stored), encoding="utf-8")
        os.replace(temporary, path)
    except OSError:
        return False
    if shutil.which("xfconf-query"):
        try:
            if not _xfconf["props"]:
                listed = subprocess.run(["xfconf-query", "-c", "xfce4-desktop", "-l"], capture_output=True,
                                        text=True, timeout=10).stdout.split()
                _xfconf["props"] = [prop for prop in listed if prop.endswith("/last-image")]
            for prop in _xfconf["props"]:
                if subprocess.run(["xfconf-query", "-c", "xfce4-desktop", "-p", prop, "-s", shown],
                                  stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=10).returncode:
                    _xfconf["props"] = None   # écrans changés : relus au prochain tour
        except (OSError, subprocess.SubprocessError):
            _xfconf["props"] = None
    # Fond Aurore animé (#3079) : repris ou arrêté quand Aurore entre ou sort.
    if any(Path(p or "").name.startswith("winlux-prisme-aurore") for p in (picture, previous)) \
            and shutil.which("winlux-fond-anime"):
        try:
            subprocess.run(["winlux-fond-anime", "ensure"], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                           stderr=subprocess.DEVNULL, timeout=10)
        except (OSError, subprocess.SubprocessError):
            pass
    # Accent automatique (#1295) : il suit l'image du diaporama.
    try: auto = json.loads((path.parent / "appearance.json").read_text(encoding="utf-8")).get("accent-auto") == "on"
    except (OSError, ValueError, AttributeError): auto = False
    if auto: personalize("accent-auto", "refresh")
    return True


def screen_size():
    """Plus grand écran branché, en pixels réels (None sans affichage)."""
    try:
        import gi
        gi.require_version("Gdk", "3.0")
        from gi.repository import Gdk
        display = Gdk.Display.get_default()
        if display is None: return None
        sizes = []
        for index in range(display.get_n_monitors()):
            monitor = display.get_monitor(index)
            area, scale = monitor.get_geometry(), monitor.get_scale_factor()
            sizes.append((area.width * scale, area.height * scale))
        return max(sizes, key=lambda size: size[0] * size[1]) if sizes else None
    except (ImportError, ValueError):
        return None


def prepare(folder, size=None):
    """Réduit une fois pour toutes les images plus grandes que l'écran (couvrir
    l'écran sans déformer, comme le bureau), les autres servent telles quelles.
    Écrit index.json : image -> (mtime, taille, copie)."""
    size = size or screen_size()
    if not size: return 1
    import hashlib
    import gi
    gi.require_version("GdkPixbuf", "2.0")
    from gi.repository import GdkPixbuf, GLib
    width, height = size
    cache = cache_folder()
    cache.mkdir(parents=True, exist_ok=True)
    manifest = cache / "index.json"
    try: old = json.loads(manifest.read_text(encoding="utf-8")).get("copies", {})
    except (OSError, ValueError, AttributeError): old = {}
    copies = {}
    for picture in slideshow_images(folder):
        try: info = os.stat(picture)
        except OSError: continue
        entry = old.get(picture)
        if entry and entry[:2] == [info.st_mtime_ns, info.st_size] and \
                (entry[2] == picture or os.path.isfile(entry[2])) and entry[3:] == [width, height]:
            copies[picture] = entry
            continue
        target = picture
        try:
            fmt, source_width, source_height = GdkPixbuf.Pixbuf.get_file_info(picture)
            ratio = max(width / source_width, height / source_height) if fmt and source_width and source_height else 1
            if ratio < 0.8:
                pixbuf = GdkPixbuf.Pixbuf.new_from_file_at_scale(picture, max(1, math.ceil(source_width * ratio)),
                                                                 max(1, math.ceil(source_height * ratio)), False)
                key = hashlib.sha1(f"{picture}|{info.st_mtime_ns}|{info.st_size}|{width}x{height}".encode()).hexdigest()[:20]
                if pixbuf.get_has_alpha():
                    target = str(cache / f"{key}.png")
                    pixbuf.savev(target + ".tmp", "png", [], [])
                else:
                    target = str(cache / f"{key}.jpg")
                    pixbuf.savev(target + ".tmp", "jpeg", ["quality"], ["92"])
                os.replace(target + ".tmp", target)
                del pixbuf
        except (GLib.Error, OSError, ZeroDivisionError, TypeError):
            target = picture
        copies[picture] = [info.st_mtime_ns, info.st_size, target, width, height]
    keep = {entry[2] for entry in copies.values()}
    for leftover in cache.iterdir():
        if leftover.name != "index.json" and str(leftover) not in keep:
            try: leftover.unlink()
            except OSError: pass
    _write_if_changed(manifest, json.dumps({"folder": str(folder), "copies": copies}))
    return 0


def follow_appearance(values, moment, epoch=None, fast=False):
    """Applique thème et fond dus ; renvoie True si les réglages ont changé.
    `fast` (démon) : les images du diaporama sont posées par show_slide."""
    before = dict(values)
    theme = theme_due(values, moment)
    if theme: personalize("theme", theme)
    previous = before["SLIDE_INDEX"]
    picture = daynight_due(values, moment)
    if picture:
        personalize("wallpaper", picture)
    else:
        picture = slideshow_due(values, time.time() if epoch is None else epoch)
        if picture:
            shown = False
            if fast:
                images = slideshow_images(values["SLIDE_FOLDER"])
                try: last = images[int(previous) % len(images)] if images and int(previous) >= 0 else None
                except ValueError: last = None
                shown = show_slide(picture, last)
            if not shown:
                personalize("wallpaper", screen_copy(picture))
    return values != before


def screens():
    fake = os.environ.get("WINLUX_AMBIANCE_FAKE")
    if fake: return FakeScreens(fake)
    try: return RandrScreens()
    except OSError:
        return None


# ── Commandes ───────────────────────────────────────────────────────────────

def status_lines(values, moment, output):
    sunset, sunrise, real = sun_window(moment)
    supported = output is not None and output.supported()
    return [f"supported={int(supported)}", f"nightlight={values['NIGHTLIGHT']}",
            f"schedule={values['SCHEDULE']}", f"from={values['FROM']}", f"to={values['TO']}",
            f"strength={values['STRENGTH']}", f"sunset={sunset}", f"sunrise={sunrise}",
            f"sun_known={int(real)}", f"kelvin={target_kelvin(values)}",
            f"theme_auto={values['THEME_AUTO']}", f"wallpaper={values['WALLPAPER']}",
            f"slide_folder={values['SLIDE_FOLDER']}", f"slide_seconds={slide_interval(values)}",
            f"slide_shuffle={values['SLIDE_SHUFFLE']}", f"dim={dim_percent(values)}"]


def dim_percent(values):
    try: return min(100, max(10, int(values.get("DIM", "100"))))
    except ValueError: return 100


def apply_now(values, output, previous=None, steps=1):
    """Applique la couleur voulue, en fondu depuis `previous` (kelvins), et la
    luminosité logicielle (DIM) par-dessus."""
    if output is None or not output.supported(): return None
    target = target_kelvin(values)
    start = previous if previous is not None else target
    dim = dim_percent(values) / 100
    for step in range(1, max(1, steps) + 1):
        kelvin = start + (target - start) * step / max(1, steps)
        output.apply(tuple(channel * dim for channel in kelvin_rgb(kelvin)))
        if step < steps: time.sleep(0.05)
    return target


def start_prepare(folder):
    """« prepare » dans un processus à part, à basse priorité : le démon ne
    charge jamais de bibliothèque d'images (sa mémoire ne bouge pas)."""
    import subprocess
    command = [sys.executable, "-I", str(Path(__file__).resolve()), "prepare", folder]
    if shutil.which("nice"): command = ["nice", "-n", "19"] + command
    try:
        return subprocess.Popen(command, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    except OSError:
        return None


def daemon():
    output = screens()
    current = None
    dim = 100
    last_full = 0.0
    preparing = None
    prepared = None
    while True:
        values = load()
        changed = follow_schedule(values, now())
        if follow_appearance(values, now(), fast=True): changed = True
        if changed:
            # Relire juste avant d'écrire : un réglage changé pendant ce tour reste.
            fresh = load()
            for key in INTERNAL | {"NIGHTLIGHT"}: fresh[key] = values[key]
            save(fresh)
        slideshow = values["WALLPAPER"] == "slideshow" and values["SLIDE_FOLDER"]
        if preparing is not None and preparing.poll() is not None:
            preparing = None
        if slideshow and preparing is None and changed:
            # Une fois par image ajoutée ou modifiée, jamais à chaque tour.
            images = slideshow_images(values["SLIDE_FOLDER"])
            signature = (values["SLIDE_FOLDER"], len(images))
            if missing_copies(images) and signature != prepared:
                prepared = signature
                preparing = start_prepare(values["SLIDE_FOLDER"])
        if output is None:
            output = screens()
        target = target_kelvin(values)
        wanted_dim = dim_percent(values)
        # Rampe réécrite quand la couleur change, et chaque minute la nuit ou
        # écran assombri (écran rebranché). De jour, à pleine luminosité et sans
        # changement, les rampes de l'écran ne sont pas touchées.
        if current is None and target == DAY_KELVIN and wanted_dim == 100:
            current = target
        elif output is not None and (target != current or wanted_dim != dim or
                                     ((target != DAY_KELVIN or wanted_dim != 100) and time.monotonic() - last_full > 60)):
            dim = wanted_dim
            try:
                current = apply_now(values, output, current, steps=20 if current not in (None, target) else 1)
            except OSError:
                output = None
            last_full = time.monotonic()
        # Réveil toutes les 5 s, ou à l'échéance exacte de l'image suivante.
        wait = 5.0
        if slideshow:
            try: wait = min(wait, max(0.2, float(values["SLIDE_NEXT"]) - time.time()))
            except ValueError: pass
        time.sleep(wait)


def main(argv):
    command = argv[1] if len(argv) > 1 else "status"
    values = load()
    moment = now()
    if command == "status":
        print("\n".join(status_lines(values, moment, screens())))
        return 0
    if command == "set" and len(argv) == 4:
        key = argv[2].upper()
        if key == "SLIDE_MINUTES" and argv[3].strip() in LEGACY_MINUTES:
            key, argv = "SLIDE_SECONDS", argv[:3] + [str(int(argv[3]) * 60)]
        value = validate(key, argv[3]) if key in DEFAULTS and key not in INTERNAL else None
        if value is None:
            print(f"winlux-ambiance : valeur refusée pour {argv[2]}", file=sys.stderr)
            return 2
        values[key] = value
        if key in ("SCHEDULE", "FROM", "TO"):
            # Nouveau planning : il s'applique tout de suite.
            values["STAMP"] = ""
            follow_schedule(values, moment)
        if key in ("THEME_AUTO", "WALLPAPER", "SLIDE_FOLDER", "SLIDE_SECONDS", "SLIDE_SHUFFLE"):
            # Mode automatique ou diaporama choisi : appliqué tout de suite.
            values.update(THEME_STAMP="", WALL_STAMP="")
            if key in ("WALLPAPER", "SLIDE_FOLDER"): values.update(SLIDE_NEXT="0", SLIDE_INDEX="-1")
            if key == "SLIDE_SECONDS":
                # Passer de 30 min à 10 s : l'image suivante n'attend pas l'ancienne échéance.
                try: due = float(values["SLIDE_NEXT"])
                except ValueError: due = 0
                if due > 0: values["SLIDE_NEXT"] = str(round(min(due, time.time() + int(value)), 1))
            follow_appearance(values, moment)
            save(values)
            return 0
        save(values)
        apply_now(values, screens(), steps=1)
        return 0
    if command == "next":
        picture = slideshow_due(values, time.time(), force=True)
        save(values)
        return 0 if picture and personalize("wallpaper", screen_copy(picture)) else 1
    if command == "prepare":
        folder = argv[2] if len(argv) > 2 else values["SLIDE_FOLDER"]
        return prepare(folder) if folder else 2
    if command == "toggle":
        follow_schedule(values, moment)
        values["NIGHTLIGHT"] = "off" if values["NIGHTLIGHT"] == "on" else "on"
        save(values)
        apply_now(values, screens(), steps=1)
        return 0
    if command == "apply":
        if follow_schedule(values, moment): save(values)
        return 0 if apply_now(values, screens()) is not None else 1
    if command == "reset":
        output = screens()
        if output is not None and output.supported(): output.apply((1.0, 1.0, 1.0))
        return 0
    if command == "daemon":
        try: daemon()
        except KeyboardInterrupt: pass
        return 0
    print(__doc__.strip().split("\n\n")[-2], file=sys.stderr)
    return 2


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
