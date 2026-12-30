#!/usr/bin/python3
"""Partage de proximité de Winlux (#1328) : envoyer des fichiers et des
dossiers à un autre PC Winlux du même réseau local.

    winlux-nearby serve                 service de la session : annonce ce PC et reçoit
    winlux-nearby send CHEMIN…          fenêtre d'envoi (clic droit › Envoyer à un PC à proximité…)
    winlux-nearby status                état en JSON
    winlux-nearby set enabled on|off    autoriser la réception (désactivée par défaut)
    winlux-nearby set name NOM          nom vu par les autres PC
    winlux-nearby set folder DOSSIER    dossier des fichiers reçus (Téléchargements par défaut)
    winlux-nearby discover [SECONDES]   PC trouvés sur le réseau (JSON)
    winlux-nearby push ADRESSE CHEMIN…  envoi sans fenêtre : affiche le code, « oui » sur l'entrée l'envoie

Fonctionnement :
- découverte : question en UDP diffusée sur le réseau local (port 47640),
  chaque PC qui reçoit répond par son nom ;
- envoi : connexion TCP chiffrée en TLS 1.3 (port 47641), avec le certificat
  auto-signé du PC qui reçoit. Les deux écrans affichent le même code à six
  chiffres (code court d'authentification à engagement) : l'envoyeur
  s'engage sur un nombre secret (son empreinte SHA-256), le PC qui reçoit
  répond par son propre nombre, puis l'envoyeur révèle le sien. Le code est
  tiré du certificat du PC qui reçoit, des deux nombres et de l'offre. Un
  intermédiaire glissé sur le réseau aurait un autre certificat et ne peut
  plus choisir ses nombres après coup pour retomber sur le même code : il a
  une chance sur un million ;
- les deux personnes comparent le code : le PC qui reçoit demande d'abord
  (nom de l'envoyeur, fichiers, taille, code), l'envoyeur confirme que le
  même code est affiché en face ; aucune donnée ne part avant ces deux
  accords, rien n'est écrit avant « Accepter ». Les fichiers arrivent dans un
  dossier caché provisoire puis prennent leur place sans jamais en écraser
  un autre (un numéro est ajouté).

Le service ne tourne que si la réception est activée dans Paramètres et que
le réseau est privé : sur un réseau public, ce PC ne s'annonce pas et les
ports restent fermés par le pare-feu Winlux.
"""
import hashlib
import json
import unicodedata
import os
from pathlib import Path
import re
import secrets
import shutil
import socket
import ssl
import subprocess
import sys
import threading
import time
import uuid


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
    "Partage de proximité": ("Nearby sharing", "Uso compartido en proximidad", "Nahe Freigabe"),
    "Recevoir des fichiers des PC Winlux du réseau privé. Chaque envoi vous est d’abord demandé.": (
        "Receive files from Winlux PCs on the private network. You are asked before each transfer.",
        "Recibir archivos de los PC Winlux de la red privada. Se le pregunta antes de cada envío.",
        "Dateien von Winlux-PCs im privaten Netzwerk empfangen. Vor jeder Übertragung werden Sie gefragt."),
    "Désactivé : ce PC n’est pas visible des autres.": ("Off: other PCs cannot see this PC.", "Desactivado: los demás PC no ven este PC.", "Aus: Andere PCs sehen diesen PC nicht."),
    "Nom de ce PC pour les autres": ("Name other PCs see", "Nombre que ven los demás PC", "Name, den andere PCs sehen"),
    "Enregistrer les fichiers reçus dans": ("Save received files in", "Guardar los archivos recibidos en", "Empfangene Dateien speichern in"),
    "Changer…": ("Change…", "Cambiar…", "Ändern…"),
    "Choisir un dossier": ("Choose a folder", "Elegir una carpeta", "Ordner auswählen"),
    "Ce PC est sur un réseau public : le partage de proximité reste fermé.": (
        "This PC is on a public network: nearby sharing stays closed.",
        "Este PC está en una red pública: el uso compartido en proximidad permanece cerrado.",
        "Dieser PC ist in einem öffentlichen Netzwerk: Die nahe Freigabe bleibt geschlossen."),
    "Pour envoyer : clic droit sur un fichier ou un dossier › « Envoyer à un PC à proximité… ».": (
        "To send: right-click a file or folder › “Send to a nearby PC…”.",
        "Para enviar: clic derecho en un archivo o una carpeta › «Enviar a un PC cercano…».",
        "Zum Senden: Rechtsklick auf eine Datei oder einen Ordner › „An einen PC in der Nähe senden…“."),
    "Envoyer à un PC à proximité": ("Send to a nearby PC", "Enviar a un PC cercano", "An einen PC in der Nähe senden"),
    "{n} élément(s) · {size}": ("{n} item(s) · {size}", "{n} elemento(s) · {size}", "{n} Element(e) · {size}"),
    "Recherche des PC à proximité…": ("Looking for nearby PCs…", "Buscando PC cercanos…", "PCs in der Nähe werden gesucht…"),
    "Aucun PC trouvé. Sur l’autre PC : Paramètres › Réseau › Partage et transfert › Partage de proximité.": (
        "No PC found. On the other PC: Settings › Network › Sharing & transfer › Nearby sharing.",
        "No se encontró ningún PC. En el otro PC: Configuración › Red › Compartir y transferir › Uso compartido en proximidad.",
        "Kein PC gefunden. Auf dem anderen PC: Einstellungen › Netzwerk › Freigabe und Übertragung › Nahe Freigabe."),
    "Code de vérification : {code}": ("Verification code: {code}", "Código de verificación: {code}", "Prüfcode: {code}"),
    "En attente de « {name} »… Le même code doit s’afficher sur son écran.": (
        "Waiting for “{name}”… The same code must show on its screen.",
        "Esperando a «{name}»… El mismo código debe aparecer en su pantalla.",
        "Warten auf „{name}“… Derselbe Code muss auf seinem Bildschirm erscheinen."),
    "Envoi à « {name} »…": ("Sending to “{name}”…", "Enviando a «{name}»…", "Senden an „{name}“…"),
    "Envoyé à « {name} ».": ("Sent to “{name}”.", "Enviado a «{name}».", "An „{name}“ gesendet."),
    "« {name} » a refusé.": ("“{name}” declined.", "«{name}» lo rechazó.", "„{name}“ hat abgelehnt."),
    "« {name} » reçoit déjà des fichiers. Réessayez dans un instant.": (
        "“{name}” is already receiving files. Try again in a moment.",
        "«{name}» ya está recibiendo archivos. Inténtelo de nuevo en un momento.",
        "„{name}“ empfängt bereits Dateien. Versuchen Sie es gleich noch einmal."),
    "« {name} » n’a pas assez de place.": ("“{name}” does not have enough space.", "«{name}» no tiene suficiente espacio.", "„{name}“ hat nicht genug Platz."),
    "L’envoi a échoué : {error}": ("Sending failed: {error}", "El envío ha fallado: {error}", "Senden fehlgeschlagen: {error}"),
    "Fermer": ("Close", "Cerrar", "Schließen"),
    "« {name} » veut vous envoyer {n} élément(s) ({size}) :": (
        "“{name}” wants to send you {n} item(s) ({size}):",
        "«{name}» quiere enviarle {n} elemento(s) ({size}):",
        "„{name}“ möchte Ihnen {n} Element(e) senden ({size}):"),
    "Vérifiez que l’autre PC affiche le même code avant d’accepter.": (
        "Check that the other PC shows the same code before accepting.",
        "Compruebe que el otro PC muestra el mismo código antes de aceptar.",
        "Prüfen Sie vor dem Annehmen, dass der andere PC denselben Code anzeigt."),
    "Accepter": ("Accept", "Aceptar", "Annehmen"),
    "Trop d’essais de connexion ratés : la réception est fermée pendant 15 minutes.": (
        "Too many failed connection attempts: receiving is closed for 15 minutes.",
        "Demasiados intentos de conexión fallidos: la recepción se cierra durante 15 minutos.",
        "Zu viele fehlgeschlagene Verbindungsversuche: Der Empfang ist 15 Minuten lang geschlossen."),
    "Le même code s’affiche sur l’autre PC ?": ("Does the other PC show the same code?", "¿El otro PC muestra el mismo código?", "Zeigt der andere PC denselben Code?"),
    "Oui, envoyer": ("Yes, send", "Sí, enviar", "Ja, senden"),
    "Annuler": ("Cancel", "Cancelar", "Abbrechen"),
    "Envoi annulé.": ("Sending cancelled.", "Envío cancelado.", "Senden abgebrochen."),
    "Contient des programmes : ne les ouvrez que si vous faites confiance à l’expéditeur.": (
        "Contains programs: only open them if you trust the sender.",
        "Contiene programas: ábralos solo si confía en el remitente.",
        "Enthält Programme: Öffnen Sie sie nur, wenn Sie dem Absender vertrauen."),
    "Refuser": ("Decline", "Rechazar", "Ablehnen"),
    "et {n} autre(s)": ("and {n} more", "y {n} más", "und {n} weitere"),
    "{n} élément(s) reçu(s) de « {name} »": ("{n} item(s) received from “{name}”", "{n} elemento(s) recibido(s) de «{name}»", "{n} Element(e) von „{name}“ empfangen"),
    "Enregistré dans {folder}": ("Saved in {folder}", "Guardado en {folder}", "Gespeichert in {folder}"),
    "o": ("B", "B", "B"),
    "Ko": ("KB", "KB", "KB"),
    "Mo": ("MB", "MB", "MB"),
    "Go": ("GB", "GB", "GB"),
    "To": ("TB", "TB", "TB"),
}


def _t(text):
    row = _TR.get(text)
    return row[_COL[_LANG]] if row and _LANG in _COL else text


def human(size):
    value, unit = float(size), "o"
    for unit in ("o", "Ko", "Mo", "Go", "To"):
        if value < 1000 or unit == "To": break
        value /= 1024
    if unit == "o": return f"{int(value)} {_t(unit)}"
    text = f"{value:.1f}" if value < 10 else f"{value:.0f}"
    if _LANG != "en": text = text.replace(".", ",")
    return f"{text} {_t(unit)}"


# ── Réglages et identité ────────────────────────────────────────────────────

HOME = Path(os.environ.get("HOME") or os.path.expanduser("~"))
CONFIG = Path(os.environ.get("WINLUX_NEARBY_CONFIG") or
              Path(os.environ.get("XDG_CONFIG_HOME") or HOME / ".config") / "winlux" / "nearby")
SETTINGS = CONFIG / "settings.json"
CERT, KEY, ID_FILE = CONFIG / "cert.pem", CONFIG / "key.pem", CONFIG / "id"
UDP_PORT = int(os.environ.get("WINLUX_NEARBY_PORT", "47640"))
TCP_PORT = UDP_PORT + 1
FIREWALL_CONF = Path(os.environ.get("WINLUX_FIREWALL_CONF", "/etc/winlux/firewall.conf"))
FIREWALL_RULES = ("9449", "9450")
MAGIC = "winlux-nearby"
VERSION = 1
MAX_ITEMS = 20000
MAX_HEADER = 4 << 20
FREE_MARGIN = 256 << 20
ASK_TIMEOUT = float(os.environ.get("WINLUX_NEARBY_ASK_TIMEOUT", "120"))
CHUNK = 256 << 10


def log(*parts):
    print("winlux-nearby:", *parts, file=sys.stderr, flush=True)


# Caractères invisibles ou de mise en forme (contrôle, sens d'écriture, séparateurs de ligne) :
# ils permettraient de maquiller un nom (« facture‮fdp.exe » affiché « facture exe.pdf »).
def strip_hidden(text):
    out = []
    for char in unicodedata.normalize("NFC", str(text or "")):
        kind = unicodedata.category(char)
        if kind in ("Zs", "Zl", "Zp"): out.append(" ")
        elif kind not in ("Cc", "Cf", "Cs", "Co", "Cn"): out.append(char)
    return re.sub(r" +", " ", "".join(out)).strip()


def clean_name(name, limit=40):
    """Nom affichable d'un PC : ni caractère invisible ni guillemet, 40 caractères au plus."""
    name = re.sub(r"[\"«»<>]", "", strip_hidden(name))
    return name[:limit] or "Winlux"


def shorten(name, limit=60):
    """Nom de fichier long raccourci au milieu, l'extension toujours visible."""
    if len(name) <= limit: return name
    stem, dot, ext = name.rpartition(".")
    tail = (dot + ext) if stem and len(ext) <= 10 else name[-12:]
    keep = max(8, limit - len(tail) - 1)
    return name[:keep] + "…" + tail


EXECUTABLE = {"exe", "msi", "msix", "appx", "bat", "cmd", "com", "scr", "pif", "ps1", "vbs", "js", "jar", "lnk",
              "sh", "run", "bin", "appimage", "desktop", "deb", "rpm", "py", "reg"}


def is_program(name):
    return name.rpartition(".")[2].lower() in EXECUTABLE if "." in name else False


def downloads_dir():
    dirs = Path(os.environ.get("XDG_CONFIG_HOME") or HOME / ".config") / "user-dirs.dirs"
    try:
        for line in dirs.read_text(encoding="utf-8").splitlines():
            if line.startswith("XDG_DOWNLOAD_DIR="):
                path = Path(line.split("=", 1)[1].strip().strip('"').replace("$HOME", str(HOME)))
                if path.is_absolute(): return path
    except OSError:
        pass
    for name in ("Téléchargements", "Downloads"):
        if (HOME / name).is_dir(): return HOME / name
    return HOME / "Téléchargements"


def load_settings():
    data = {"enabled": False, "name": "", "folder": ""}
    try:
        saved = json.loads(SETTINGS.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        saved = {}
    if isinstance(saved, dict):
        if isinstance(saved.get("enabled"), bool): data["enabled"] = saved["enabled"]
        if isinstance(saved.get("name"), str): data["name"] = clean_name(saved["name"]) if saved["name"].strip() else ""
        if isinstance(saved.get("folder"), str) and saved["folder"].startswith("/"): data["folder"] = saved["folder"]
    return data


def save_settings(data):
    CONFIG.mkdir(parents=True, exist_ok=True)
    os.chmod(CONFIG, 0o700)
    tmp = SETTINGS.with_name("settings.json.tmp")
    tmp.write_text(json.dumps(data, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
    os.replace(tmp, SETTINGS)


def device_name():
    return load_settings()["name"] or clean_name(socket.gethostname())


def receive_folder():
    folder = load_settings()["folder"]
    return Path(folder) if folder else downloads_dir()


def ensure_identity():
    """Identifiant et certificat auto-signé de ce PC, créés une seule fois."""
    CONFIG.mkdir(parents=True, exist_ok=True)
    os.chmod(CONFIG, 0o700)
    ident = ID_FILE.read_text().strip() if ID_FILE.exists() else ""
    if not re.fullmatch(r"[0-9a-f]{32}", ident):
        ident = uuid.uuid4().hex
        ID_FILE.write_text(ident + "\n")
    if not CERT.exists() or not KEY.exists():
        openssl = shutil.which("openssl")
        if not openssl: raise RuntimeError("openssl est introuvable : certificat impossible")
        subprocess.run([openssl, "req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1",
                        "-nodes", "-sha256", "-days", "3650", "-subj", f"/O=Winlux/CN={ident}",
                        "-keyout", str(KEY), "-out", str(CERT)],
                       check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        os.chmod(KEY, 0o600)
    return ident


def certificate_der():
    return ssl.PEM_cert_to_DER_cert(CERT.read_text())


def commitment(nonce):
    return hashlib.sha256(b"winlux-nearby-commit\0" + bytes.fromhex(nonce)).hexdigest()


def pair_code(cert_der, sender_nonce, receiver_nonce, offer_line):
    """Code à six chiffres commun aux deux écrans : certificat du PC qui reçoit, nombre de
    l'envoyeur (engagé avant de connaître l'autre), nombre du PC qui reçoit, et l'offre."""
    digest = hashlib.sha256(b"winlux-nearby-code-2\0" + hashlib.sha256(cert_der).digest() + bytes.fromhex(sender_nonce)
                            + bytes.fromhex(receiver_nonce) + hashlib.sha256(offer_line).digest()).digest()
    number = int.from_bytes(digest[:8], "big") % 1000000
    return f"{number // 1000:03d} {number % 1000:03d}"


# ── Réseau et pare-feu ──────────────────────────────────────────────────────

def network_profile():
    try:
        for line in FIREWALL_CONF.read_text(encoding="utf-8").splitlines():
            if line.startswith("profile="): return line[8:].strip() or "private"
    except OSError:
        pass
    return "private"


def firewall_open():
    try:
        text = FIREWALL_CONF.read_text(encoding="utf-8")
    except OSError:
        return False
    return all(f"rule={rule}\t" in text for rule in FIREWALL_RULES)


def firewall(on):
    """Règles « Partage de proximité » du pare-feu (réseaux privés), par winlux-control."""
    if os.environ.get("WINLUX_NEARBY_NO_FIREWALL") == "1" or firewall_open() == on: return
    tool = shutil.which("winlux-control")
    if not tool: return
    try:
        subprocess.run([tool, "nearby-firewall-" + ("on" if on else "off")], env=dict(os.environ, WINLUX_CONTROL_NO_STATUS="1"),
                       stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=60)
    except (OSError, subprocess.SubprocessError):
        pass


def broadcast_addresses():
    """Adresses de diffusion des cartes IPv4 actives, plus la diffusion générale."""
    if os.environ.get("WINLUX_NEARBY_BROADCAST"):
        return [a for a in os.environ["WINLUX_NEARBY_BROADCAST"].split(",") if a]
    found = []
    try:
        out = subprocess.run(["ip", "-4", "-o", "addr", "show", "up"], capture_output=True, text=True, timeout=5).stdout
        for match in re.finditer(r"\sbrd\s+(\d+\.\d+\.\d+\.\d+)", out):
            if match.group(1) not in found: found.append(match.group(1))
    except (OSError, subprocess.SubprocessError):
        pass
    return found + ["255.255.255.255"]


def packet(op, **fields):
    return json.dumps({MAGIC: VERSION, "op": op, **fields}, ensure_ascii=False).encode()


def parse_packet(data):
    try:
        message = json.loads(data.decode("utf-8"))
    except (UnicodeDecodeError, ValueError):
        return None
    return message if isinstance(message, dict) and message.get(MAGIC) == VERSION else None


def discover(seconds=3.0, own_id=None, on_found=None, stop=None):
    """PC qui répondent à la question diffusée : {id: {name, address, port}}."""
    sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    sock.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1)
    sock.bind(("0.0.0.0", 0))
    sock.settimeout(0.3)
    found, deadline, next_query = {}, time.time() + seconds, 0.0
    try:
        while time.time() < deadline and not (stop and stop.is_set()):
            if time.time() >= next_query:
                for address in broadcast_addresses():
                    try:
                        sock.sendto(packet("query"), (address, UDP_PORT))
                    except OSError:
                        pass
                next_query = time.time() + 1.5
            try:
                data, (address, _) = sock.recvfrom(4096)
            except socket.timeout:
                continue
            message = parse_packet(data)
            if not message or message.get("op") != "here": continue
            ident, port = message.get("id"), message.get("port")
            if not isinstance(ident, str) or not re.fullmatch(r"[0-9a-f]{32}", ident) or ident == own_id: continue
            if not isinstance(port, int) or not 0 < port < 65536: continue
            entry = {"name": clean_name(message.get("name")), "address": address, "port": port}
            if found.get(ident) != entry:
                found[ident] = entry
                if on_found: on_found(ident, entry)
    finally:
        sock.close()
    return found


# ── Fichiers envoyés : liste, chemins sûrs ──────────────────────────────────

def local_path(arg):
    """Chemin donné par l'Explorateur : Linux, ou Windows (C:\\ = dossier personnel, Z:\\ = racine)."""
    if re.match(r"^[A-Za-z]:\\", arg):
        letter, rest = arg[0].upper(), arg[3:].replace("\\", "/")
        if letter == "C": return HOME / rest
        if letter == "Z": return Path("/") / rest
    return Path(arg)


def collect(paths):
    """[(chemin local, chemin relatif envoyé, taille)] : fichiers réguliers, dossiers parcourus, liens ignorés."""
    items = []
    for raw in paths:
        path = Path(raw)
        if path.is_symlink() or not path.exists(): continue
        if path.is_file():
            items.append((path, path.name, path.stat().st_size))
        elif path.is_dir():
            for base, dirs, files in os.walk(path, followlinks=False):
                dirs[:] = sorted(d for d in dirs if not Path(base, d).is_symlink())
                for name in sorted(files):
                    full = Path(base) / name
                    if full.is_symlink() or not full.is_file(): continue
                    rel = Path(path.name) / full.relative_to(path)
                    items.append((full, rel.as_posix(), full.stat().st_size))
    return items[:MAX_ITEMS]


def safe_relpath(text):
    """Chemin relatif reçu, nettoyé : None s'il pourrait sortir du dossier de réception."""
    if not isinstance(text, str) or not text or len(text) > 4096 or "\0" in text: return None
    parts = text.replace("\\", "/").split("/")
    if len(parts) > 32: return None
    clean = []
    for part in parts:
        if part in (".", ".."): return None
        part = strip_hidden(part)
        if part in ("", ".", ".."): return None
        if len(part.encode("utf-8")) > 255: return None
        clean.append(part.lstrip(".") or "_")
    return clean


def unique_name(folder, name):
    """Nom libre dans `folder` : « rapport.pdf », sinon « rapport (2).pdf »…"""
    if not (folder / name).exists() and not (folder / name).is_symlink(): return name
    stem, dot, ext = name.rpartition(".")
    if not stem or (folder / name).is_dir(): stem, dot, ext = name, "", ""
    for number in range(2, 10000):
        candidate = f"{stem} ({number}){dot}{ext}"
        if not (folder / candidate).exists() and not (folder / candidate).is_symlink(): return candidate
    return f"{name}-{secrets.token_hex(4)}"


# ── Liaison chiffrée : lignes JSON et données brutes ────────────────────────

def send_line(conn, message):
    conn.sendall(json.dumps(message, ensure_ascii=False).encode() + b"\n")


def read_line(conn, buffer, limit=MAX_HEADER, raw=False, within=None):
    """Une ligne JSON ; `within` secondes au plus en tout (pas par lecture), sinon TimeoutError."""
    deadline = time.monotonic() + within if within else None
    while b"\n" not in buffer:
        if len(buffer) > limit: raise ValueError("message trop long")
        if deadline is not None:
            left = deadline - time.monotonic()
            if left <= 0: raise TimeoutError("délai dépassé")
            conn.settimeout(left)
        data = conn.recv(65536)
        if not data: raise ConnectionError("connexion fermée")
        buffer.extend(data)
    line, _, rest = bytes(buffer).partition(b"\n")
    if len(line) > limit: raise ValueError("message trop long")
    buffer[:] = rest
    try:
        message = json.loads(line.decode("utf-8"))
    except RecursionError:
        raise ValueError("message invalide")
    if not isinstance(message, dict): raise ValueError("message invalide")
    return (message, line) if raw else message


def server_context():
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.minimum_version = ssl.TLSVersion.TLSv1_3
    context.load_cert_chain(str(CERT), str(KEY))
    return context


def client_context():
    # Certificat auto-signé du PC qui reçoit : il n'est pas vérifié par une
    # autorité, c'est le code affiché des deux côtés qui le relie à ce PC.
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    context.minimum_version = ssl.TLSVersion.TLSv1_3
    context.check_hostname = False
    context.verify_mode = ssl.CERT_NONE
    return context


# ── Réception ───────────────────────────────────────────────────────────────

def ask(offer, code):
    """Demande à l'utilisateur (fenêtre) ; vrai s'il accepte. Refus au bout de 2 minutes."""
    forced = os.environ.get("WINLUX_NEARBY_AUTO_ACCEPT")
    if forced in ("0", "1"): return forced == "1"
    try:
        result = subprocess.run([sys.executable, os.path.abspath(__file__), "prompt"],
                                input=json.dumps({"offer": offer, "code": code}), text=True,
                                capture_output=True, timeout=ASK_TIMEOUT + 5)
        return result.stdout.strip() == "accept"
    except (OSError, subprocess.SubprocessError):
        return False


def notify(title, body):
    tool = shutil.which("notify-send")
    if not tool or os.environ.get("WINLUX_NEARBY_NO_NOTIFY"): return
    try:
        subprocess.run([tool, "-a", _t("Partage de proximité"), "-i", "folder-download", title, body], timeout=5,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    except (OSError, subprocess.SubprocessError):
        pass


# Essais d'appairage avortés (engagement non tenu) : chacun donne à un
# intermédiaire une chance sur un million de retomber sur le même code. Au
# bout de FAILURE_LIMIT en FAILURE_WINDOW secondes, la réception se ferme
# FAILURE_PAUSE secondes, pour tout le monde (une adresse se falsifie).
FAILURE_LIMIT, FAILURE_WINDOW, FAILURE_PAUSE = 5, 600, 900


class Receiver:
    def __init__(self):
        self.busy = threading.Lock()
        self.guard = threading.Lock()
        self.failures = []
        self.closed_until = 0.0

    def blocked(self):
        with self.guard:
            return time.monotonic() < self.closed_until

    def failed(self):
        with self.guard:
            now = time.monotonic()
            self.failures = [t for t in self.failures if now - t < FAILURE_WINDOW] + [now]
            if len(self.failures) >= FAILURE_LIMIT:
                self.failures = []
                self.closed_until = now + FAILURE_PAUSE
                log("trop d'essais d'appairage avortés : réception fermée", FAILURE_PAUSE, "s")
                return True
        return False

    def handle(self, raw, address):
        raw.settimeout(30)
        try:
            conn = server_context().wrap_socket(raw, server_side=True)
        except (OSError, ssl.SSLError) as error:
            log("liaison refusée", address, error)
            raw.close()
            return
        try:
            self.session(conn, address)
        except (OSError, ValueError, ConnectionError, ssl.SSLError) as error:
            log("réception interrompue", address, error)
        finally:
            try: conn.close()
            except OSError: pass

    def session(self, conn, address):
        buffer = bytearray()
        offer, offer_line = read_line(conn, buffer, raw=True, within=30)
        if self.blocked():
            send_line(conn, {"op": "answer", "accept": False, "reason": "busy"})
            return
        if offer.get("op") != "offer" or offer.get("v") != VERSION: raise ValueError("offre invalide")
        commit = offer.get("commit")
        if not isinstance(commit, str) or not re.fullmatch(r"[0-9a-f]{64}", commit): raise ValueError("offre invalide")
        files, total = [], 0
        entries = offer.get("files")
        if not isinstance(entries, list) or not 0 < len(entries) <= MAX_ITEMS: raise ValueError("offre invalide")
        for entry in entries:
            parts = safe_relpath(entry.get("path") if isinstance(entry, dict) else None)
            size = entry.get("size") if isinstance(entry, dict) else None
            if parts is None or not isinstance(size, int) or isinstance(size, bool) or size < 0:
                send_line(conn, {"op": "answer", "accept": False, "reason": "invalid"})
                return
            files.append((parts, size))
            total += size
        if total != offer.get("total"): raise ValueError("taille annoncée fausse")
        name = clean_name(offer.get("from"))
        folder = receive_folder()
        if not self.busy.acquire(blocking=False):
            send_line(conn, {"op": "answer", "accept": False, "reason": "busy"})
            return
        try:
            folder.mkdir(parents=True, exist_ok=True)
            if shutil.disk_usage(folder).free < total + FREE_MARGIN:
                send_line(conn, {"op": "answer", "accept": False, "reason": "space"})
                return
            # Fermé entre-temps par des essais avortés : vérifié sous le verrou, juste avant notre nombre.
            if self.blocked():
                send_line(conn, {"op": "answer", "accept": False, "reason": "busy"})
                return
            # Code à engagement : notre nombre part seulement après l'engagement de l'envoyeur.
            mine = secrets.token_hex(16)
            send_line(conn, {"op": "challenge", "nonce": mine})
            # Dès notre nombre envoyé, un essai qui n'aboutit pas compte comme un échec.
            verified = False
            try:
                reveal = read_line(conn, buffer, limit=1024, within=10)
                theirs = reveal.get("nonce")
                if (reveal.get("op") != "reveal" or not isinstance(theirs, str) or not re.fullmatch(r"[0-9a-f]{32}", theirs)
                        or commitment(theirs) != commit):
                    raise ValueError("engagement de l'envoyeur faux")
                verified = True
            finally:
                # Toute issue autre qu'un engagement tenu compte, quelle que soit l'erreur.
                if not verified and self.failed():
                    # Prévenu, pas en silence : désactiver puis réactiver le partage rouvre aussitôt.
                    notify(_t("Partage de proximité"), _t("Trop d’essais de connexion ratés : la réception est fermée pendant 15 minutes."))
            code = pair_code(certificate_der(), theirs, mine, offer_line)
            tops = sorted({parts[0] for parts, _ in files})
            shown = {"from": name, "count": len(tops), "total": total, "names": [shorten(t) for t in tops[:5]],
                     "more": max(0, len(tops) - 5), "programs": any(is_program(parts[-1]) for parts, _ in files)}
            conn.settimeout(ASK_TIMEOUT + 30)
            if not ask(shown, code):
                send_line(conn, {"op": "answer", "accept": False, "reason": "declined"})
                return
            send_line(conn, {"op": "answer", "accept": True})
            # L'envoyeur confirme à son tour que le même code s'affiche chez lui.
            go = read_line(conn, buffer, limit=1024, within=ASK_TIMEOUT + 30)
            if go.get("op") != "go": raise ConnectionError("envoi annulé par l'envoyeur")
            conn.settimeout(60)
            placed = self.receive(conn, buffer, files, folder)
            send_line(conn, {"op": "done", "ok": True})
            notify(_t("{n} élément(s) reçu(s) de « {name} »").format(n=len(placed), name=name),
                   _t("Enregistré dans {folder}").format(folder=folder))
            log("reçu de", name, address, len(files), "fichier(s)", total, "octets")
        finally:
            self.busy.release()

    def receive(self, conn, buffer, files, folder):
        staging = folder / f".winlux-nearby-{secrets.token_hex(6)}"
        staging.mkdir(mode=0o700)
        try:
            for parts, size in files:
                target = staging.joinpath(*parts)
                if staging not in target.parents: raise ValueError("chemin refusé")
                target.parent.mkdir(parents=True, exist_ok=True)
                if target.exists(): raise ValueError("fichier en double")
                with open(target, "xb") as out:
                    left = size
                    if buffer:
                        take = bytes(buffer[:left])
                        del buffer[:len(take)]
                        out.write(take)
                        left -= len(take)
                    while left > 0:
                        data = conn.recv(min(CHUNK, left))
                        if not data: raise ConnectionError("envoi interrompu")
                        out.write(data)
                        left -= len(data)
            placed = []
            for entry in sorted(os.listdir(staging)):
                final = unique_name(folder, entry)
                os.rename(staging / entry, folder / final)
                placed.append(final)
            return placed
        finally:
            shutil.rmtree(staging, ignore_errors=True)


def serve():
    """Service de la session : annonce et réception, tant que la réception est activée."""
    if not load_settings()["enabled"]: return 0
    import fcntl
    CONFIG.mkdir(parents=True, exist_ok=True)
    lock = open(CONFIG / "serve.lock", "a+")
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        return 0
    ident = ensure_identity()
    if network_profile() == "public":
        log("réseau public : rien n'est annoncé")
    firewall(network_profile() != "public")
    udp = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    udp.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    udp.bind(("0.0.0.0", UDP_PORT))
    udp.settimeout(1.0)
    tcp = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    tcp.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    tcp.bind(("0.0.0.0", TCP_PORT))
    tcp.listen(4)
    tcp.settimeout(1.0)
    receiver = Receiver()
    stop = threading.Event()

    def answer():
        while not stop.is_set():
            try:
                data, source = udp.recvfrom(4096)
            except socket.timeout:
                continue
            except OSError:
                return
            message = parse_packet(data)
            if message and message.get("op") == "query" and network_profile() != "public":
                try:
                    udp.sendto(packet("here", id=ident, name=device_name(), port=TCP_PORT), source)
                except OSError:
                    pass
    threading.Thread(target=answer, daemon=True).start()
    log("prêt :", device_name(), "UDP", UDP_PORT, "TCP", TCP_PORT)
    checked = time.time()
    try:
        while True:
            try:
                raw, address = tcp.accept()
            except socket.timeout:
                raw = None
            if raw is not None:
                if network_profile() == "public":
                    raw.close()
                else:
                    threading.Thread(target=receiver.handle, args=(raw, address), daemon=True).start()
            if time.time() - checked > 2:
                checked = time.time()
                if not load_settings()["enabled"]: break
    finally:
        stop.set()
        udp.close()
        tcp.close()
    log("arrêté : réception désactivée")
    return 0


def start_serve():
    try:
        subprocess.Popen([sys.executable, os.path.abspath(__file__), "serve"], stdin=subprocess.DEVNULL,
                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
    except OSError:
        pass


def set_enabled(on):
    data = load_settings()
    data["enabled"] = bool(on)
    save_settings(data)
    if on:
        ensure_identity()
        if network_profile() != "public": firewall(True)
        if not os.environ.get("WINLUX_NEARBY_NO_SERVE"): start_serve()
    else:
        firewall(False)


# ── Envoi ───────────────────────────────────────────────────────────────────

class Refused(Exception):
    def __init__(self, reason):
        super().__init__(reason)
        self.reason = reason


def push(address, port, items, on_code=None, on_progress=None, confirm=None):
    """Envoie `items` (de collect) ; renvoie le nombre d'octets. Refused si l'autre PC refuse
    ou si `confirm()` (l'utilisateur compare le code) répond non. Sans `confirm`, rien ne part."""
    nonce = secrets.token_hex(16)
    total = sum(size for _, _, size in items)
    raw = socket.create_connection((address, port), timeout=15)
    conn = client_context().wrap_socket(raw)
    try:
        cert = conn.getpeercert(binary_form=True)
        offer = {"op": "offer", "v": VERSION, "from": device_name(), "commit": commitment(nonce), "total": total,
                 "files": [{"path": rel, "size": size} for _, rel, size in items]}
        offer_line = json.dumps(offer, ensure_ascii=False).encode()
        conn.sendall(offer_line + b"\n")
        conn.settimeout(ASK_TIMEOUT + 60)
        buffer = bytearray()
        challenge = read_line(conn, buffer)
        if challenge.get("op") == "answer": raise Refused(str(challenge.get("reason") or "declined"))
        theirs = challenge.get("nonce")
        if challenge.get("op") != "challenge" or not isinstance(theirs, str) or not re.fullmatch(r"[0-9a-f]{32}", theirs):
            raise ValueError("réponse invalide")
        send_line(conn, {"op": "reveal", "nonce": nonce})
        code = pair_code(cert, nonce, theirs, offer_line)
        if on_code: on_code(code)
        # La personne qui envoie compare le code pendant que l'autre décide.
        agreed = {}
        checker = threading.Thread(target=lambda: agreed.setdefault("ok", bool(confirm and confirm(code))), daemon=True)
        checker.start()
        answer = read_line(conn, buffer)
        if answer.get("op") != "answer" or not answer.get("accept"): raise Refused(str(answer.get("reason") or "declined"))
        checker.join()
        if not agreed.get("ok"):
            send_line(conn, {"op": "cancel"})
            raise Refused("cancelled")
        send_line(conn, {"op": "go"})
        conn.settimeout(60)
        sent = 0
        for path, _, size in items:
            left = size
            with open(path, "rb") as source:
                while left > 0:
                    data = source.read(min(CHUNK, left))
                    if not data: raise OSError(f"{path} a raccourci pendant l'envoi")
                    conn.sendall(data)
                    left -= len(data)
                    sent += len(data)
                    if on_progress: on_progress(sent, total)
        done = read_line(conn, buffer)
        if done.get("op") != "done" or not done.get("ok"): raise ConnectionError("réception non confirmée")
        return sent
    finally:
        conn.close()


def send_window(paths):
    import gi
    gi.require_version("Gtk", "3.0")
    from gi.repository import GLib, Gtk
    items = collect([local_path(p) for p in paths])
    window = Gtk.Window(title=_t("Envoyer à un PC à proximité"))
    window.set_name("nearby-send")
    window.set_default_size(460, 380)
    window.set_icon_name("folder-publicshare")
    outer = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12, margin=20)
    window.add(outer)
    title = Gtk.Label(xalign=0)
    title.set_markup(f"<span size='large' weight='bold'>{GLib.markup_escape_text(_t('Envoyer à un PC à proximité'))}</span>")
    outer.pack_start(title, False, False, 0)
    tops = sorted({rel.split("/")[0] for _, rel, _ in items})
    what = ", ".join(tops[:3]) + (" " + _t("et {n} autre(s)").format(n=len(tops) - 3) if len(tops) > 3 else "")
    summary = Gtk.Label(label=f"{what}\n" + _t("{n} élément(s) · {size}").format(n=len(tops), size=human(sum(s for _, _, s in items))),
                        xalign=0, wrap=True)
    summary.get_style_context().add_class("dim-label")
    outer.pack_start(summary, False, False, 0)
    listbox = Gtk.ListBox()
    listbox.set_name("nearby-devices")
    listbox.set_selection_mode(Gtk.SelectionMode.NONE)
    scroller = Gtk.ScrolledWindow(vexpand=True)
    scroller.add(listbox)
    outer.pack_start(scroller, True, True, 0)
    status = Gtk.Label(label=_t("Recherche des PC à proximité…"), xalign=0, wrap=True, selectable=True)
    status.set_name("nearby-status")
    outer.pack_start(status, False, False, 0)
    code_label = Gtk.Label(xalign=0)
    code_label.set_name("nearby-code")
    code_label.set_no_show_all(True)
    outer.pack_start(code_label, False, False, 0)
    ask_box = Gtk.Box(spacing=8)
    ask_box.set_name("nearby-confirm")
    ask_box.set_no_show_all(True)
    ask_label = Gtk.Label(label=_t("Le même code s’affiche sur l’autre PC ?"), xalign=0, wrap=True)
    ask_box.pack_start(ask_label, True, True, 0)
    no_button = Gtk.Button(label=_t("Annuler"))
    yes_button = Gtk.Button(label=_t("Oui, envoyer"))
    yes_button.get_style_context().add_class("suggested-action")
    ask_box.pack_end(yes_button, False, False, 0)
    ask_box.pack_end(no_button, False, False, 0)
    outer.pack_start(ask_box, False, False, 0)
    progress = Gtk.ProgressBar()
    progress.set_no_show_all(True)
    outer.pack_start(progress, False, False, 0)
    decision = {}

    def decided(answer):
        decision["ok"] = answer
        decision["event"].set()
        ask_box.hide()
    yes_button.connect("clicked", lambda *_: decided(True))
    no_button.connect("clicked", lambda *_: decided(False))
    close = Gtk.Button(label=_t("Fermer"))
    close.connect("clicked", lambda *_: window.destroy())
    line = Gtk.Box()
    line.pack_end(close, False, False, 0)
    outer.pack_start(line, False, False, 0)
    stop = threading.Event()
    rows, sending = {}, {"on": False}
    try:
        own = ID_FILE.read_text().strip()
    except OSError:
        own = None

    def start_send(entry):
        if sending["on"]: return
        sending["on"] = True
        for row in rows.values(): row.set_sensitive(False)
        name = entry["name"]
        status.set_text(_t("Envoi à « {name} »…").format(name=name))

        decision.clear()
        decision["event"] = threading.Event()

        def coded(code):
            GLib.idle_add(lambda: (code_label.set_markup(
                f"<span size='x-large' weight='bold'>{GLib.markup_escape_text(_t('Code de vérification : {code}').format(code=code))}</span>"),
                code_label.show(), [w.show() for w in (ask_label, no_button, yes_button, ask_box)],
                status.set_text(_t("En attente de « {name} »… Le même code doit s’afficher sur son écran.").format(name=name))) and False)

        def confirm(code):
            decision["event"].wait()
            return decision.get("ok", False)

        def moved(sent, total):
            GLib.idle_add(lambda: (progress.show(), status.set_text(_t("Envoi à « {name} »…").format(name=name)),
                                   progress.set_fraction(sent / total if total else 1)) and False)

        def work():
            try:
                push(entry["address"], entry["port"], items, coded, moved, confirm)
                text = _t("Envoyé à « {name} ».").format(name=name)
                GLib.idle_add(lambda: (progress.show(), progress.set_fraction(1)) and False)
            except Refused as refused:
                text = _t("Envoi annulé.") if refused.reason == "cancelled" else {"busy": _t("« {name} » reçoit déjà des fichiers. Réessayez dans un instant."),
                        "space": _t("« {name} » n’a pas assez de place.")}.get(refused.reason, _t("« {name} » a refusé.")).format(name=name)
            except (OSError, ValueError, ConnectionError, ssl.SSLError) as error:
                text = _t("L’envoi a échoué : {error}").format(error=error)
            def finish():
                status.set_text(text)
                code_label.hide()
                ask_box.hide()
                if not decision["event"].is_set(): decided(False)
                sending["on"] = False
                for row in rows.values(): row.set_sensitive(True)
                return False
            GLib.idle_add(finish)
        threading.Thread(target=work, daemon=True).start()

    def add(ident, entry):
        def build():
            if ident in rows: return False
            button = Gtk.Button(relief=Gtk.ReliefStyle.NONE)
            box = Gtk.Box(spacing=12, margin=6)
            box.pack_start(Gtk.Image.new_from_icon_name("computer", Gtk.IconSize.DND), False, False, 0)
            texts = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, valign=Gtk.Align.CENTER)
            texts.pack_start(Gtk.Label(label=entry["name"], xalign=0), False, False, 0)
            sub = Gtk.Label(label=entry["address"], xalign=0)
            sub.get_style_context().add_class("dim-label")
            texts.pack_start(sub, False, False, 0)
            box.pack_start(texts, True, True, 0)
            button.add(box)
            button.connect("clicked", lambda *_: start_send(entry))
            listbox.add(button)
            rows[ident] = button
            button.show_all()
            if not sending["on"]: status.set_text("")
            return False
        GLib.idle_add(build)

    def search():
        while not stop.is_set():
            discover(6.0, own, add, stop)
            if not rows and not stop.is_set():
                GLib.idle_add(lambda: (not rows and not sending["on"] and status.set_text(
                    _t("Aucun PC trouvé. Sur l’autre PC : Paramètres › Réseau › Partage et transfert › Partage de proximité."))) and False)
    threading.Thread(target=search, daemon=True).start()
    window.connect("destroy", lambda *_: (stop.set(), decision.get("event") and decision["event"].set(), Gtk.main_quit()))
    window.show_all()
    Gtk.main()
    return 0


def prompt_window():
    """Fenêtre « Accepter / Refuser » du PC qui reçoit ; écrit accept ou decline."""
    import gi
    gi.require_version("Gtk", "3.0")
    from gi.repository import GLib, Gtk
    request = json.loads(sys.stdin.read())
    offer, code = request["offer"], request["code"]
    names = ", ".join(shorten(strip_hidden(n)) for n in offer.get("names", []))
    if offer.get("more"): names += " " + _t("et {n} autre(s)").format(n=offer["more"])
    dialog = Gtk.Dialog(title=_t("Partage de proximité"))
    dialog.set_name("nearby-prompt")
    dialog.set_keep_above(True)
    dialog.set_default_size(420, -1)
    dialog.add_button(_t("Refuser"), Gtk.ResponseType.CANCEL)
    accept = dialog.add_button(_t("Accepter"), Gtk.ResponseType.ACCEPT)
    accept.get_style_context().add_class("suggested-action")
    dialog.set_default_response(Gtk.ResponseType.CANCEL)
    area = dialog.get_content_area()
    area.set_spacing(10)
    area.set_border_width(18)
    head = Gtk.Label(xalign=0, wrap=True)
    head.set_markup("<b>" + GLib.markup_escape_text(_t("« {name} » veut vous envoyer {n} élément(s) ({size}) :").format(
        name=clean_name(offer.get("from")), n=offer.get("count", 0), size=human(offer.get("total", 0)))) + "</b>")
    area.pack_start(head, False, False, 0)
    area.pack_start(Gtk.Label(label=names, xalign=0, wrap=True), False, False, 0)
    code_label = Gtk.Label(xalign=0)
    code_label.set_markup(f"<span size='x-large' weight='bold'>{GLib.markup_escape_text(_t('Code de vérification : {code}').format(code=code))}</span>")
    area.pack_start(code_label, False, False, 0)
    if offer.get("programs"):
        warn = Gtk.Label(label=_t("Contient des programmes : ne les ouvrez que si vous faites confiance à l’expéditeur."), xalign=0, wrap=True)
        warn.get_style_context().add_class("error")
        area.pack_start(warn, False, False, 0)
    hint = Gtk.Label(label=_t("Vérifiez que l’autre PC affiche le même code avant d’accepter."), xalign=0, wrap=True)
    hint.get_style_context().add_class("dim-label")
    area.pack_start(hint, False, False, 0)
    GLib.timeout_add_seconds(int(ASK_TIMEOUT), lambda: dialog.response(Gtk.ResponseType.CANCEL) or False)
    dialog.show_all()
    answer = dialog.run()
    print("accept" if answer == Gtk.ResponseType.ACCEPT else "decline", flush=True)
    return 0


# ── Section des Paramètres (page Partage et transfert) ──────────────────────

def available():
    return shutil.which("openssl") is not None


def settings_section(host):
    """Section « Partage de proximité » ajoutée à la page Partage et transfert."""
    import gi
    gi.require_version("Gtk", "3.0")
    from gi.repository import Gtk
    data = load_settings()
    host.section(_t("Partage de proximité"))
    box = host.card()
    public = network_profile() == "public"
    labels = {}

    def toggled(on):
        set_enabled(on)
        if "sub" in labels:
            labels["sub"].set_text(_t("Recevoir des fichiers des PC Winlux du réseau privé. Chaque envoi vous est d’abord demandé.")
                                   if on else _t("Désactivé : ce PC n’est pas visible des autres."))
    switch = host.switch(box, _t("Partage de proximité"), data["enabled"], toggled,
                         _t("Recevoir des fichiers des PC Winlux du réseau privé. Chaque envoi vous est d’abord demandé.")
                         if data["enabled"] else _t("Désactivé : ce PC n’est pas visible des autres."))
    switch.set_name("nearby-switch")
    try:
        texts = switch.get_parent().get_children()[0].get_children()
        if len(texts) > 1: labels["sub"] = texts[1]
    except (AttributeError, IndexError):
        pass
    entry = Gtk.Entry(text=device_name(), max_length=40, width_chars=22)
    entry.set_name("nearby-name")

    def renamed(*_):
        saved = load_settings()
        saved["name"] = clean_name(entry.get_text()) if entry.get_text().strip() else ""
        save_settings(saved)
    entry.connect("activate", renamed)
    entry.connect("focus-out-event", lambda *_: renamed() or False)
    host.row(box, _t("Nom de ce PC pour les autres"), entry)
    # Chemin entier, dossier personnel abrégé en « ~ », renvoyé à la ligne
    # plutôt que coupé : un libellé tronqué cachait le dossier (allemand).
    folder_label = Gtk.Label(xalign=1, wrap=True, max_width_chars=28)
    folder_label.set_line_wrap_mode(2)  # Pango.WrapMode.WORD_CHAR
    folder_label.set_name("nearby-folder")

    def show_folder(path):
        path = str(path)
        home = str(Path.home())
        folder_label.set_text("~" + path[len(home):] if path == home or path.startswith(home + "/") else path)
        folder_label.set_tooltip_text(path)
    show_folder(receive_folder())
    change = Gtk.Button(label=_t("Changer…"))

    def pick(*_):
        chooser = Gtk.FileChooserNative.new(_t("Choisir un dossier"), host, Gtk.FileChooserAction.SELECT_FOLDER, None, None)
        if chooser.run() == Gtk.ResponseType.ACCEPT and chooser.get_filename():
            saved = load_settings()
            saved["folder"] = chooser.get_filename()
            save_settings(saved)
            show_folder(chooser.get_filename())
        chooser.destroy()
    change.connect("clicked", pick)
    line = Gtk.Box(spacing=8)
    line.pack_start(folder_label, False, False, 0)
    line.pack_start(change, False, False, 0)
    host.row(box, _t("Enregistrer les fichiers reçus dans"), line)
    if public:
        host.hint(_t("Ce PC est sur un réseau public : le partage de proximité reste fermé."), box)
    host.hint(_t("Pour envoyer : clic droit sur un fichier ou un dossier › « Envoyer à un PC à proximité… »."), box)
    return switch


# ── Ligne de commande ───────────────────────────────────────────────────────

def main(argv):
    command = argv[1] if len(argv) > 1 else "status"
    if command == "serve":
        return serve()
    if command == "send" and len(argv) > 2:
        return send_window(argv[2:])
    if command == "prompt":
        return prompt_window()
    if command == "status":
        data = load_settings()
        print(json.dumps({"enabled": data["enabled"], "name": device_name(), "folder": str(receive_folder()),
                          "profile": network_profile(), "firewall": firewall_open()}, ensure_ascii=False))
        return 0
    if command == "set" and len(argv) == 4:
        key, value = argv[2], argv[3]
        if key == "enabled" and value in ("on", "off"):
            set_enabled(value == "on")
        elif key == "name":
            data = load_settings(); data["name"] = clean_name(value) if value.strip() else ""; save_settings(data)
        elif key == "folder" and value.startswith("/"):
            data = load_settings(); data["folder"] = value; save_settings(data)
        else:
            print(f"winlux-nearby: réglage refusé : {key} {value}", file=sys.stderr)
            return 2
        return 0
    if command == "discover":
        seconds = float(argv[2]) if len(argv) > 2 else 3.0
        own = ID_FILE.read_text().strip() if ID_FILE.exists() else None
        print(json.dumps(discover(seconds, own), ensure_ascii=False))
        return 0
    if command == "push" and len(argv) > 3:
        host, _, port = argv[2].partition(":")
        items = collect([local_path(p) for p in argv[3:]])
        if not items:
            print("winlux-nearby: rien à envoyer", file=sys.stderr)
            return 2
        try:
            # Sans fenêtre : le code est affiché, puis une ligne « oui » sur l'entrée confirme.
            sent = push(host, int(port or TCP_PORT), items, on_code=lambda c: print("code", c, flush=True),
                        confirm=lambda c: sys.stdin.readline().strip().lower() in ("o", "oui", "y", "yes"))
        except Refused as refused:
            print("refused", refused.reason, flush=True)
            return 3
        print("sent", sent, flush=True)
        return 0
    print(__doc__.split("\n\n")[1], file=sys.stderr)
    return 2


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
