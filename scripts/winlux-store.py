#!/usr/bin/python3
"""Store Winlux : une seule bibliothèque pour les logiciels Linux et Windows.

Sources (chacune n'apparaît que si elle est utilisable sur la machine) :
  apt       paquets Debian/Ubuntu, métadonnées AppStream (DEP-11) + sélection Winlux
  flatpak   dépôts Flatpak configurés (Flathub...), métadonnées AppStream XML
  snap      Snap Store, via l'API locale de snapd
  appimage  catalogue AppImageHub, AppImage installées dans ~/Applications
  editeur   logiciels publiés pour Linux par leur éditeur (Claude, Spotify…),
            integration/store-editeurs.json ; confirmation avant téléchargement
  windows   catalogues de logiciels Windows interchangeables (voir docs/STORE.md),
            exécutés par le runtime Winlux

Commandes (écrites par le shell via ShellExecute, résultats dans $run) :
  refresh [--force]   index de la bibliothèque     -> store.txt
  details <clé>       fiche complète d'un logiciel -> store-detail.txt
  install|remove|update <clé>, update-all, install-file <fichier>
                      avancement                   -> store-progress.txt
  starter --list | --resume | <id>...
                      logiciels courants de l'appli Bienvenue, installés
                      l'un après l'autre avec reprise -> starter.txt
Une clé est « source:référence », par exemple apt:vlc ou flatpak:org.gimp.GIMP.

Le Store n'utilise que les outils standards (apt-get, flatpak, snap) avec
leurs verrous : apt update / apt upgrade en terminal restent inchangés.
"""
import gzip
import hashlib
import html
import io
import http.client
import json
import os
from pathlib import Path
import re
import shutil
import tempfile
import socket
import struct
import subprocess
import sys
import tarfile
import threading
import time
import urllib.parse
import urllib.request
import xml.etree.ElementTree as ET
import zipfile

ROOT = os.environ.get("WINLUX_CONTROL_ROOT", "")
RUN = Path(ROOT + "/run/winlux")
# Index, fiches, avancement et journal du Store : dossier propre au compte
# (winlux-shell-app), relu par la fenêtre du Store. Les verrous de l'amorçage
# (starter, lancé par l'init) restent dans RUN.
STORE_RUN = Path(os.environ.get("WINLUX_STORE_RUN") or RUN)
HOME = Path(os.environ.get("HOME", "/root"))
CACHE = Path(os.environ.get("XDG_CACHE_HOME", HOME / ".cache")) / "winlux/store"
DATA = Path(os.environ.get("XDG_DATA_HOME", HOME / ".local/share"))
STATE = DATA / "winlux/store-state.json"
CONFIG_DIRS = [Path(ROOT + "/etc/winlux/store-sources.d"),
               Path(os.environ.get("XDG_CONFIG_HOME", HOME / ".config")) / "winlux/store-sources.d"]
CATALOG = Path(os.environ.get("WINLUX_STORE_CATALOG", ROOT + "/usr/share/winlux/store-catalog.txt"))
# Boutiques proposées (integration/store-catalogs.json) et celles choisies.
CATALOG_DEFS = Path(os.environ.get("WINLUX_STORE_CATALOGS_DEFS", ROOT + "/usr/share/winlux/store-catalogs.json"))
CATALOG_CHOICE = Path(ROOT + "/etc/winlux/store-catalogs")


def catalog_defs():
    try:
        defs = json.loads(CATALOG_DEFS.read_text(encoding="utf-8")).get("catalogs", [])
    except (OSError, ValueError, AttributeError):
        return []
    return [c for c in defs if isinstance(c, dict) and isinstance(c.get("id"), str)] if isinstance(defs, list) else []


def chosen_catalogs():
    try:
        ids = set(CATALOG_CHOICE.read_text().split())
    except OSError:
        return []
    return [c for c in catalog_defs() if c["id"] in ids]
def interface_lang():
    """Langue de l'interface : WINLUX_LANG, sinon /etc/winlux/locale.conf
    (Paramètres > Langue), sinon LANG ; fr, en, es ou de."""
    code = os.environ.get("WINLUX_LANG", "")
    if not code:
        try:
            for line in Path(ROOT + "/etc/winlux/locale.conf").read_text().splitlines():
                if line.startswith("LANG="):
                    code = line[5:].strip()
        except OSError:
            pass
    code = (code or os.environ.get("LANG", "fr"))[:2].lower()
    return code if code in ("fr", "en", "es", "de") else ("en" if code.isalpha() and code not in ("c", "po") else "fr")


LANG = interface_lang()

# Messages relus et affichés par le Store (store-progress.txt).
T = {
    "fr": {"busy": "Une installation est déjà en cours.", "preparing": "Préparation...",
           "all_software": "Tous les logiciels", "unknown": "Logiciel inconnu : {target}",
           "installed": "{name} est installé.", "removed": "{name} est désinstallé.",
           "updated": "{name} est à jour.", "all_updated": "{name} sont à jour.",
           "failed": "Échec ({code}) : voir {log}", "not_found": "Fichier introuvable : {path}",
           "installing": "Installation de {name}...", "install_failed": "Installation impossible : {error}",
           "offline": "Téléchargement impossible : vérifiez la connexion réseau.",
           "win32": "Programme Windows 32 bits : pas encore pris en charge par le runtime Winlux.",
           "admin": "Droits administrateur requis pour installer des logiciels.",
           "sha": "Empreinte SHA-256 invalide : installateur refusé.",
           "latest": "Recherche de la dernière version...", "download": "Téléchargement de {name}...",
           "runtime": "Installation de {name} avec le runtime Winlux...",
           "apt_download": "Téléchargement des fichiers...", "apt_prepare": "Préparation de {name}...",
           "apt_unpack": "Décompression de {name}...", "apt_configure": "Configuration de {name}...",
           "apt_installed": "{name} installé", "apt_remove": "Suppression de {name}...",
           "apt_removed": "{name} supprimé", "apt_finish": "Finalisation...",
           "apt_triggers": "Mise à jour du système après l'installation ({name}) : cela peut prendre quelques minutes...",
           "apt_working": "Opération en cours...",
           "installed_version": "installé",
           "ed_label": "Site de l'éditeur",
           "ed_title": "Installer {name} ?",
           "ed_update_title": "Mettre à jour {name} ?",
           "ed_publisher": "Éditeur : {publisher}",
           "ed_version": "Version : {version}",
           "ed_source": "Source : {source}",
           "ed_size": "Taille : {size} Mo",
           "ed_licence_free": "Licence : logiciel libre",
           "ed_licence_owner": "Licence : logiciel propriétaire de l'éditeur",
           "ed_sha": "Empreinte SHA-256 vérifiée avant l'installation : {sha}",
           "ed_sha512": "Empreinte SHA-512 vérifiée avant l'installation : {sha}",
           "win_runtime": "Programme .exe exécuté par Winlux ; la désinstallation garde vos documents.",
           "fp_commit": "Révision installée : {commit} (somme SHA-256 signée par Flathub, vérifiée par Flatpak)",
           "fp_linux": "Application Linux en bac à sable, distribuée par Flathub ; la désinstallation garde vos documents.",
           "win_tested": "Installé et utilisé sur le banc de test de Winlux.",
           "win_tested_name": "Testés sur Winlux",
           "ed_repo": "Le paquet de l'éditeur peut ajouter son dépôt pour les mises à jour ; la désinstallation retire le logiciel et ce dépôt.",
           "ed_ok": "Installer",
           "ed_ok_update": "Mettre à jour",
           "ed_cancel": "Annuler",
           "ed_authorize": "En attente de l'autorisation d'un administrateur...",
           "ed_mb": "{got} Mo / {total} Mo",
           "denied": "Autorisation refusée : rien n'a été téléchargé ni modifié.",
           "ed_waiting": "En attente de votre confirmation...",
           "ed_cancelled": "Installation annulée : rien n'a été téléchargé.",
           "ed_mismatch": "Le fichier reçu n'est pas la version annoncée : installation refusée.",
           "licence_refused": "Contrat de licence non accepté : rien n'a été installé.",
           "nothing_installed": "L'installateur s'est fermé sans rien installer.",
           "licence_waiting": "Lisez le contrat de licence de {name} pour continuer...",
           "system_part": "{name} fait partie de Winlux : le système en a besoin ({blocker}), il ne peut pas être désinstallé. Rien n'a été modifié."},
    "en": {"busy": "An installation is already running.", "preparing": "Preparing...",
           "all_software": "All software", "unknown": "Unknown software: {target}",
           "installed": "{name} is installed.", "removed": "{name} is uninstalled.",
           "updated": "{name} is up to date.", "all_updated": "{name} is up to date.",
           "failed": "Failed ({code}): see {log}", "not_found": "File not found: {path}",
           "installing": "Installing {name}...", "install_failed": "Installation failed: {error}",
           "offline": "Download failed: check the network connection.",
           "win32": "32-bit Windows program: not supported by the Winlux runtime yet.",
           "admin": "Administrator rights are required to install software.",
           "sha": "Invalid SHA-256 fingerprint: installer rejected.",
           "latest": "Looking for the latest version...", "download": "Downloading {name}...",
           "runtime": "Installing {name} with the Winlux runtime...",
           "apt_download": "Downloading files...", "apt_prepare": "Preparing {name}...",
           "apt_unpack": "Unpacking {name}...", "apt_configure": "Configuring {name}...",
           "apt_installed": "{name} installed", "apt_remove": "Removing {name}...",
           "apt_removed": "{name} removed", "apt_finish": "Finishing...",
           "apt_triggers": "Updating the system after installation ({name}): this can take a few minutes...",
           "apt_working": "Working...",
           "installed_version": "installed",
           "ed_label": "Publisher's website",
           "ed_title": "Install {name}?",
           "ed_update_title": "Update {name}?",
           "ed_publisher": "Publisher: {publisher}",
           "ed_version": "Version: {version}",
           "ed_source": "Source: {source}",
           "ed_size": "Size: {size} MB",
           "ed_licence_free": "Licence: free software",
           "ed_licence_owner": "Licence: publisher's proprietary software",
           "ed_sha": "SHA-256 fingerprint checked before installation: {sha}",
           "ed_sha512": "SHA-512 fingerprint checked before installation: {sha}",
           "win_runtime": ".exe program run by Winlux; uninstalling keeps your documents.",
           "fp_commit": "Installed revision: {commit} (SHA-256 checksum signed by Flathub, checked by Flatpak)",
           "fp_linux": "Sandboxed Linux app distributed by Flathub; uninstalling keeps your documents.",
           "win_tested": "Installed and used on the Winlux test bench.",
           "win_tested_name": "Tested on Winlux",
           "ed_repo": "The publisher's package may add its repository for updates; uninstalling removes the software and that repository.",
           "ed_ok": "Install",
           "ed_ok_update": "Update",
           "ed_cancel": "Cancel",
           "ed_authorize": "Waiting for an administrator's permission...",
           "ed_mb": "{got} MB / {total} MB",
           "denied": "Permission refused: nothing was downloaded or changed.",
           "ed_waiting": "Waiting for your confirmation...",
           "ed_cancelled": "Installation cancelled: nothing was downloaded.",
           "ed_mismatch": "The file received is not the announced version: installation refused.",
           "licence_refused": "License agreement not accepted: nothing was installed.",
           "nothing_installed": "The installer closed without installing anything.",
           "licence_waiting": "Read the {name} license agreement to continue...",
           "system_part": "{name} is part of Winlux: the system needs it ({blocker}), so it cannot be uninstalled. Nothing was changed."},
    "es": {"busy": "Ya hay una instalación en curso.", "preparing": "Preparando...",
           "all_software": "Todo el software", "unknown": "Software desconocido: {target}",
           "installed": "{name} está instalado.", "removed": "{name} está desinstalado.",
           "updated": "{name} está actualizado.", "all_updated": "{name} está actualizado.",
           "failed": "Error ({code}): consulte {log}", "not_found": "Archivo no encontrado: {path}",
           "installing": "Instalando {name}...", "install_failed": "No se pudo instalar: {error}",
           "offline": "No se pudo descargar: compruebe la conexión de red.",
           "win32": "Programa de Windows de 32 bits: el runtime de Winlux aún no lo admite.",
           "admin": "Se necesitan derechos de administrador para instalar software.",
           "sha": "Huella SHA-256 no válida: instalador rechazado.",
           "latest": "Buscando la última versión...", "download": "Descargando {name}...",
           "runtime": "Instalando {name} con el runtime de Winlux...",
           "apt_download": "Descargando archivos...", "apt_prepare": "Preparando {name}...",
           "apt_unpack": "Desempaquetando {name}...", "apt_configure": "Configurando {name}...",
           "apt_installed": "{name} instalado", "apt_remove": "Eliminando {name}...",
           "apt_removed": "{name} eliminado", "apt_finish": "Finalizando...",
           "apt_triggers": "Actualizando el sistema tras la instalación ({name}): puede tardar unos minutos...",
           "apt_working": "Operación en curso...",
           "installed_version": "instalado",
           "ed_label": "Sitio del editor",
           "ed_title": "¿Instalar {name}?",
           "ed_update_title": "¿Actualizar {name}?",
           "ed_publisher": "Editor: {publisher}",
           "ed_version": "Versión: {version}",
           "ed_source": "Origen: {source}",
           "ed_size": "Tamaño: {size} MB",
           "ed_licence_free": "Licencia: software libre",
           "ed_licence_owner": "Licencia: software propietario del editor",
           "ed_sha": "Huella SHA-256 comprobada antes de la instalación: {sha}",
           "ed_sha512": "Huella SHA-512 comprobada antes de la instalación: {sha}",
           "win_runtime": "Programa .exe ejecutado por Winlux; al desinstalarlo se conservan tus documentos.",
           "fp_commit": "Revisión instalada: {commit} (suma SHA-256 firmada por Flathub, comprobada por Flatpak)",
           "fp_linux": "Aplicación Linux aislada, distribuida por Flathub; al desinstalarla se conservan tus documentos.",
           "win_tested": "Instalado y usado en el banco de pruebas de Winlux.",
           "win_tested_name": "Probados en Winlux",
           "ed_repo": "El paquete del editor puede añadir su repositorio para las actualizaciones; al desinstalar se quitan el programa y ese repositorio.",
           "ed_ok": "Instalar",
           "ed_ok_update": "Actualizar",
           "ed_cancel": "Cancelar",
           "ed_authorize": "Esperando la autorización de un administrador...",
           "ed_mb": "{got} MB / {total} MB",
           "denied": "Autorización denegada: no se ha descargado ni modificado nada.",
           "ed_waiting": "Esperando su confirmación...",
           "ed_cancelled": "Instalación cancelada: no se ha descargado nada.",
           "ed_mismatch": "El archivo recibido no es la versión anunciada: instalación rechazada.",
           "licence_refused": "Contrato de licencia no aceptado: no se ha instalado nada.",
           "nothing_installed": "El instalador se cerró sin instalar nada.",
           "licence_waiting": "Lea el contrato de licencia de {name} para continuar...",
           "system_part": "{name} forma parte de Winlux: el sistema lo necesita ({blocker}), no se puede desinstalar. No se ha modificado nada."},
    "de": {"busy": "Es läuft bereits eine Installation.", "preparing": "Vorbereitung...",
           "all_software": "Alle Programme", "unknown": "Unbekannte Software: {target}",
           "installed": "{name} ist installiert.", "removed": "{name} ist deinstalliert.",
           "updated": "{name} ist auf dem neuesten Stand.",
           "all_updated": "{name} sind auf dem neuesten Stand.",
           "failed": "Fehlgeschlagen ({code}): siehe {log}", "not_found": "Datei nicht gefunden: {path}",
           "installing": "{name} wird installiert...", "install_failed": "Installation fehlgeschlagen: {error}",
           "offline": "Download fehlgeschlagen: Überprüfen Sie die Netzwerkverbindung.",
           "win32": "32-Bit-Windows-Programm: von der Winlux-Laufzeit noch nicht unterstützt.",
           "admin": "Zum Installieren von Software sind Administratorrechte erforderlich.",
           "sha": "Ungültiger SHA-256-Fingerabdruck: Installationsprogramm abgelehnt.",
           "latest": "Neueste Version wird gesucht...", "download": "{name} wird heruntergeladen...",
           "runtime": "{name} wird mit der Winlux-Laufzeit installiert...",
           "apt_download": "Dateien werden heruntergeladen...", "apt_prepare": "{name} wird vorbereitet...",
           "apt_unpack": "{name} wird entpackt...", "apt_configure": "{name} wird eingerichtet...",
           "apt_installed": "{name} installiert", "apt_remove": "{name} wird entfernt...",
           "apt_removed": "{name} entfernt", "apt_finish": "Wird abgeschlossen...",
           "apt_triggers": "System wird nach der Installation aktualisiert ({name}): Das kann einige Minuten dauern...",
           "apt_working": "Vorgang läuft...",
           "installed_version": "installiert",
           "ed_label": "Website des Herausgebers",
           "ed_title": "{name} installieren?",
           "ed_update_title": "{name} aktualisieren?",
           "ed_publisher": "Herausgeber: {publisher}",
           "ed_version": "Version: {version}",
           "ed_source": "Quelle: {source}",
           "ed_size": "Größe: {size} MB",
           "ed_licence_free": "Lizenz: freie Software",
           "ed_licence_owner": "Lizenz: proprietäre Software des Herausgebers",
           "ed_sha": "SHA-256-Fingerabdruck vor der Installation geprüft: {sha}",
           "ed_sha512": "SHA-512-Fingerabdruck vor der Installation geprüft: {sha}",
           "win_runtime": ".exe-Programm, von Winlux ausgeführt; beim Deinstallieren bleiben Ihre Dokumente erhalten.",
           "fp_commit": "Installierte Revision: {commit} (SHA-256-Prüfsumme von Flathub signiert, von Flatpak geprüft)",
           "fp_linux": "Linux-App in einer Sandbox, von Flathub verteilt; beim Deinstallieren bleiben Ihre Dokumente erhalten.",
           "win_tested": "Auf dem Winlux-Prüfstand installiert und verwendet.",
           "win_tested_name": "Auf Winlux getestet",
           "ed_repo": "Das Paket des Herausgebers kann seine Paketquelle für Updates hinzufügen; beim Deinstallieren werden das Programm und diese Quelle entfernt.",
           "ed_ok": "Installieren",
           "ed_ok_update": "Aktualisieren",
           "ed_cancel": "Abbrechen",
           "ed_authorize": "Warten auf die Zustimmung eines Administrators...",
           "ed_mb": "{got} MB / {total} MB",
           "denied": "Zustimmung verweigert: Es wurde nichts heruntergeladen oder geändert.",
           "ed_waiting": "Warten auf Ihre Bestätigung...",
           "ed_cancelled": "Installation abgebrochen: Es wurde nichts heruntergeladen.",
           "ed_mismatch": "Die empfangene Datei ist nicht die angekündigte Version: Installation abgelehnt.",
           "licence_refused": "Lizenzvertrag nicht akzeptiert: Es wurde nichts installiert.",
           "nothing_installed": "Das Installationsprogramm wurde beendet, ohne etwas zu installieren.",
           "licence_waiting": "Lesen Sie den Lizenzvertrag von {name}, um fortzufahren...",
           "system_part": "{name} ist Teil von Winlux: Das System benötigt es ({blocker}), daher kann es nicht deinstalliert werden. Es wurde nichts geändert."},
}


def tr(key, **values):
    text = T[LANG].get(key) or T["fr"][key]
    return text.format(**values) if values else text

# Messages d'avancement d'apt (APT::Status-Fd), toujours en anglais car apt
# tourne en C.UTF-8 : traduits ici (« Installed abiword (amd64) » s'affichait tel quel).
APT_STEPS = [(r"Preparing to configure (\S+)", "apt_configure"), (r"Preparing for removal of (\S+)", "apt_remove"),
             (r"Preparing (\S+)", "apt_prepare"), (r"Unpacking (\S+)", "apt_unpack"),
             (r"(?:Configuring|Installing) (\S+)", "apt_configure"), (r"Installed (\S+)", "apt_installed"),
             (r"(?:Completely )?[Rr]emoving (\S+)", "apt_remove"), (r"(?:Completely )?[Rr]emoved (\S+)", "apt_removed"),
             # Déclencheurs de dpkg (shared-mime-info…) : plusieurs minutes (#2186).
             (r"(?:Processing triggers for|Running post-installation trigger) (\S+)", "apt_triggers"),
             (r"Running ", "apt_finish")]

TRIGGERS = r"(?:Processing triggers for|Running post-installation trigger) "

def apt_message(kind, text):
    if kind == "dlstatus":
        return tr("apt_download")
    for pattern, key in APT_STEPS:
        m = re.match(pattern, text.strip())
        if m:
            return tr(key, name=m.group(1).split(":")[0]) if m.groups() else tr(key)
    return tr("apt_working")

OFFLINE = os.environ.get("WINLUX_STORE_OFFLINE") == "1"
REMOTE_TTL = 6 * 3600
MAX_INDEX = 6000

# ---------------------------------------------------------------------------
# Outils communs
# ---------------------------------------------------------------------------

def network_up():
    """Route par défaut présente (hors ligne simulé : WINLUX_STORE_OFFLINE=1)."""
    if OFFLINE:
        return False
    try:
        lines = Path(os.environ.get("WINLUX_NETWORK_ROUTES", "/proc/net/route")).read_text().splitlines()[1:]
    except OSError:
        return True
    return any(len(f) > 1 and f[1] == "00000000" for f in (l.split() for l in lines))

def have(cmd):
    return shutil.which(cmd) is not None

def run(cmd, timeout=60, env=None):
    try:
        out = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout, env=env)
        return out.returncode, out.stdout
    except (OSError, subprocess.SubprocessError):
        return 127, ""

def atomic_write(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    # Nom imprévisible (#644) : /run/winlux est collant et ouvert à tous.
    fd, tmp = tempfile.mkstemp(prefix=f".{path.name}.", dir=path.parent)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as out:
            out.write(text)
        os.chmod(tmp, 0o644)
        os.replace(tmp, path)
    except BaseException:
        try: os.unlink(tmp)
        except OSError: pass
        raise

def field(value, limit=400):
    """Valeur sûre pour une ligne « clé=a|b|c » relue par le shell."""
    value = re.sub(r"\s+", " ", "" if value is None else str(value)).replace("|", "/").strip()
    return value[:limit]

def is_root():
    return os.geteuid() == 0

def admin(cmd):
    if is_root():
        return cmd
    if have("sudo") and run(["sudo", "-n", "true"], 5)[0] == 0:
        return ["sudo", "-n", *cmd]
    # Bureau sous le compte de l'utilisateur : relais root de Winlux, avec le
    # Contrôle de compte d'utilisateur pour installer ou désinstaller.
    if have("winlux-root") and os.path.exists(os.environ.get("WINLUX_ROOT_SOCKET", "/run/winlux-root.sock")):
        # Nom affiché par la fenêtre de confirmation.
        os.environ.setdefault("WINLUX_ROOT_APP", "Store Winlux")
        return ["winlux-root", "exec", *cmd]
    if have("pkexec"):
        return ["pkexec", *cmd]
    return None

def load_json(path, default):
    try:
        return json.loads(Path(path).read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return default

def save_state(state):
    atomic_write(STATE, json.dumps(state, indent=1, sort_keys=True))

def fetch(url, timeout=15, limit=64 << 20):
    """Télécharge une URL http(s)/file ; None si hors ligne ou en erreur."""
    if OFFLINE and not url.startswith("file:"):
        return None
    if not url.startswith(("https://", "http://", "file:")):
        return None
    try:
        req = urllib.request.Request(url, headers={"User-Agent": "Winlux-Store/1.0"})
        deadline = time.monotonic() + timeout * 4
        chunks, size = [], 0
        with urllib.request.urlopen(req, timeout=timeout) as r:
            while size <= limit:
                if time.monotonic() > deadline:
                    return None  # serveur trop lent : on réessaiera plus tard
                chunk = r.read(1 << 16)
                if not chunk:
                    break
                chunks.append(chunk)
                size += len(chunk)
        return b"".join(chunks) if size <= limit else None
    except Exception:
        return None

def cached_fetch(url, name, ttl=REMOTE_TTL, force=False):
    """Copie locale d'un catalogue distant, rafraîchie après `ttl` secondes."""
    path = CACHE / "remote" / name
    fresh = path.exists() and time.time() - path.stat().st_mtime < ttl
    if fresh and not force:
        return path.read_bytes()
    data = fetch(url)
    if data is not None:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
        return data
    return path.read_bytes() if path.exists() else None

def media(url, kind="img"):
    """Image locale (PNG) pour une URL ; téléchargée et mise en cache."""
    if not url:
        return ""
    if url.startswith("/"):
        return url if url.lower().endswith(".png") and os.path.exists(url) else ""
    digest = hashlib.sha256(url.encode()).hexdigest()[:24]
    path = CACHE / kind / f"{digest}.png"
    if path.exists():
        return str(path)
    data = fetch(url, timeout=20, limit=16 << 20)
    if not data:
        return ""
    if not data.startswith(b"\x89PNG"):
        data = to_png(data)
        if not data:
            return ""
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)
    return str(path)

def to_png(data):
    """Convertit une image (JPEG...) en PNG avec un outil local s'il existe."""
    for cmd in (["ffmpeg", "-loglevel", "error", "-i", "pipe:0", "-f", "image2", "-c:v", "png", "pipe:1"],
                ["convert", "-", "png:-"]):
        if have(cmd[0]):
            try:
                out = subprocess.run(cmd, input=data, capture_output=True, timeout=30)
                if out.returncode == 0 and out.stdout.startswith(b"\x89PNG"):
                    return out.stdout
            except (OSError, subprocess.SubprocessError):
                pass
    return None

# Catégories du Store, dans l'ordre où le premier groupe reconnu l'emporte
# (un jeu éducatif reste un jeu, Stellarium « Education;Science » va en
# Sciences). Clés AppStream/Flathub en minuscules.
CATEGORY_RULES = (
    ("accessibilite", ("accessibility",)),
    ("jeux", ("game", "games", "actiongame", "adventuregame", "arcadegame", "boardgame", "blocksgame",
              "cardgame", "kidsgame", "logicgame", "roleplaying", "shooter", "simulation", "sportsgame",
              "strategygame", "emulator")),
    ("internet", ("webbrowser", "network", "email", "chat", "instantmessaging", "ircclient", "filetransfer",
                  "p2p", "remoteaccess", "news", "feed", "telephony", "videoconference", "communication",
                  "networking")),
    ("developpement", ("development", "ide", "programming", "debugger", "revisioncontrol", "guidesigner",
                       "developer-tools", "translation", "webdevelopment", "building")),
    ("sciences", ("science", "math", "astronomy", "chemistry", "physics", "biology", "geography",
                  "geoscience", "electronics", "engineering", "datavisualization", "numericalanalysis",
                  "medicalsoftware", "maps")),
    ("education", ("education", "languages", "literature", "children", "teaching")),
    ("graphisme", ("graphics", "photography", "2dgraphics", "3dgraphics", "rastergraphics", "vectorgraphics",
                   "art-and-design", "imageprocessing", "scanning", "viewer", "drawing", "paint")),
    ("multimedia", ("audiovideo", "audio", "video", "music", "player", "recorder", "music-and-audio",
                    "photo-and-video", "tv", "midi", "mixer", "sequencer", "audiovideoediting", "discburning")),
    ("bureautique", ("office", "wordprocessor", "spreadsheet", "presentation", "productivity", "finance",
                     "projectmanagement", "calendar", "contactmanagement", "publishing", "dictionary",
                     "chart", "flowchart")),
    ("systeme", ("system", "monitor", "filesystem", "filemanager", "packagemanager", "terminalemulator",
                 "settings", "hardwaresettings", "security")),
)
CATEGORIES = tuple(c for c, _ in CATEGORY_RULES) + ("utilitaires",)
# Anciennes clés (catalogues Windows ou fichiers locaux d'avant la refonte).
CATEGORY_ALIASES = {"navigateurs": "internet"}


def category_of(cats):
    cats = {c.lower() for c in cats}
    for name, keys in CATEGORY_RULES:
        if cats & set(keys):
            return name
    return "utilitaires"


def known_category(name):
    """Catégorie déclarée par un catalogue ou le fichier de sélection."""
    name = CATEGORY_ALIASES.get(name, name)
    return name if name in CATEGORIES else "utilitaires"

def html_text(text):
    """Description AppStream (<p>, <li>) -> paragraphes de texte simple."""
    text = re.sub(r"(?i)<li>", "\n• ", text or "")
    text = re.sub(r"(?i)</p>|<br\s*/?>|</ul>|</ol>", "\n", text)
    text = html.unescape(re.sub(r"<[^>]+>", "", text))
    return [p.strip() for p in re.split(r"\n+", text) if p.strip()]

def localized(value):
    if isinstance(value, dict):
        return value.get(LANG) or value.get("C") or value.get("en") or next(iter(value.values()), "")
    return value or ""

class App:
    """Fiche normalisée, commune à toutes les sources."""
    def __init__(self, source, ref, name, **kw):
        self.source, self.ref, self.name = source, ref, name
        self.summary = kw.get("summary", "")
        self.description = kw.get("description", [])
        self.category = kw.get("category", "utilitaires")
        self.publisher = kw.get("publisher", "")
        self.license = kw.get("license", "")
        self.homepage = kw.get("homepage", "")
        self.icon = kw.get("icon", "")          # chemin local ou URL
        self.screenshots = kw.get("screenshots", [])
        self.releases = kw.get("releases", [])  # (version, date, texte)
        self.version = kw.get("version", "")    # version installée
        self.available = kw.get("available", "")
        self.size_kb = kw.get("size_kb", 0)
        self.state = kw.get("state", "a")       # a disponible, i installé, u mise à jour
        self.featured = kw.get("featured", False)
        self.appstream_id = kw.get("appstream_id", "")
        self.rank = kw.get("rank", 3)  # 0 sélection, 1 choisi par Winlux, 3 autre

    @property
    def key(self):
        return f"{self.source}:{self.ref}"

# ---------------------------------------------------------------------------
# AppStream : DEP-11 (YAML) et XML
# ---------------------------------------------------------------------------

def _scalar(text):
    text = text.strip()
    if text == "{}":
        return {}
    if text.startswith("[") and text.endswith("]"):
        inner = text[1:-1].strip()
        return [_scalar(x) for x in inner.split(",")] if inner else []
    if len(text) >= 2 and text[0] == text[-1] and text[0] in "'\"":
        text = text[1:-1]
        return text.replace("''", "'") if text and text[0] != '"' else text
    return text

def parse_yaml(text):
    """Sous-ensemble YAML utilisé par DEP-11 : documents, mappings, listes,
    scalaires et blocs « | » / « > »."""
    docs = []
    for chunk in re.split(r"^---[^\n]*\n", text, flags=re.M):
        if chunk.strip():
            lines = [l for l in chunk.split("\n") if l.strip() and not l.lstrip().startswith("#")]
            value, _ = _parse_block(lines, 0, 0)
            docs.append(value)
    return docs

def _indent(line):
    return len(line) - len(line.lstrip(" "))

def _parse_block(lines, i, indent):
    if i >= len(lines):
        return None, i
    if lines[i].lstrip().startswith("- "):
        return _parse_list(lines, i, _indent(lines[i]))
    return _parse_map(lines, i, _indent(lines[i]))

def _parse_list(lines, i, indent):
    out = []
    while i < len(lines) and _indent(lines[i]) == indent and lines[i].lstrip().startswith("- "):
        item = lines[i].lstrip()[2:]
        if re.match(r"^[\w.-]+:(\s|$)", item):
            # « - clé: valeur » : mapping dont la première clé suit le tiret.
            lines = lines[:i] + [" " * (indent + 2) + item] + lines[i + 1:]
            value, i = _parse_map(lines, i, indent + 2)
            out.append(value)
        else:
            out.append(_scalar(item))
            i += 1
    return out, i

def _parse_map(lines, i, indent):
    out = {}
    while i < len(lines) and _indent(lines[i]) == indent and not lines[i].lstrip().startswith("- "):
        m = re.match(r"^\s*([^:]+?):(?:\s+(.*))?$", lines[i])
        if not m:
            i += 1
            continue
        key, rest = m.group(1).strip().strip("'\""), (m.group(2) or "").strip()
        i += 1
        if rest in ("|", "|-", ">", ">-", "|+", ">+"):
            block = []
            while i < len(lines) and _indent(lines[i]) > indent:
                block.append(lines[i].strip())
                i += 1
            out[key] = ("\n" if rest[0] == "|" else " ").join(block)
        elif rest:
            out[key] = _scalar(rest)
        elif i < len(lines) and (_indent(lines[i]) > indent or
                                 (_indent(lines[i]) == indent and lines[i].lstrip().startswith("- "))):
            out[key], i = _parse_block(lines, i, _indent(lines[i]))
        else:
            out[key] = ""
    return out, i

def dep11_dirs():
    return [Path(ROOT + d) for d in ("/var/lib/swcatalog", "/var/lib/app-info")]

def dep11_yaml_files(pattern="*.yml*"):
    """Fiches AppStream : dossiers d'appstream, et directement les listes
    d'apt, où apt-get update les range grâce à 50winlux-appstream (#2185)."""
    for base in dep11_dirs():
        for path in sorted((base / "yaml").glob(pattern)):
            yield base, path
    lists = Path(ROOT + "/var/lib/apt/lists")
    for path in sorted(lists.glob("*_dep11_Components-*.yml*")):
        if not path.name.endswith((".yml", ".yml.gz")):
            continue
        yield lists, path

def dep11_components():
    """Composants AppStream des dépôts apt (paquet -> fiche brute)."""
    found = {}
    for base, path in dep11_yaml_files():
        try:
            raw = path.read_bytes()
            text = (gzip.decompress(raw) if path.suffix == ".gz" else raw).decode("utf-8", "replace")
        except (OSError, EOFError):
            continue
        docs = parse_yaml(text)
        if not docs:
            continue
        header, origin = docs[0], docs[0].get("Origin", "")
        media_base = header.get("MediaBaseUrl", "")
        for doc in docs[1:]:
            if not isinstance(doc, dict) or doc.get("Type") != "desktop-application" or not doc.get("Package"):
                continue
            doc["_origin"], doc["_media"], doc["_base"] = origin, media_base, base
            found.setdefault(doc["Package"], doc)
    return found

def dep11_icon_archives(force=False):
    """Icônes AppStream des dépôts apt (icons-64x64.tar.gz du miroir, comme
    les télécharge appstream) quand le système ne les a pas extraites."""
    import tarfile
    import io
    seen = set()
    for base, path in dep11_yaml_files("*_dists_*_dep11_Components-*.yml*"):
        if path.name in seen:
            continue
        seen.add(path.name)
        m = re.match(r"^(.+)_dists_(.+)_([^_]+)_dep11_Components-", path.name)
        if not m:
            continue
        try:
            head = gzip.open(path, "rt", errors="replace").read(4096) if path.suffix == ".gz" else path.read_text()[:4096]
        except (OSError, EOFError):
            continue
        origin = re.search(r"^Origin:\s*(\S+)", head, re.M)
        if not origin:
            continue
        dest = CACHE / "dep11-icons" / origin.group(1) / "64x64"
        if dest.is_dir() and not force:
            continue
        url = f"http://{m.group(1).replace('_', '/')}/dists/{m.group(2)}/{m.group(3)}/dep11/icons-64x64.tar.gz"
        data = fetch(url, 30, 256 << 20)
        if not data:
            continue
        # Extraction dans un dossier temporaire puis renommage : un
        # rafraîchissement interrompu ne laisse jamais un dossier partiel.
        tmp = dest.with_name(f".64x64.{os.getpid()}")
        shutil.rmtree(tmp, ignore_errors=True)
        tmp.mkdir(parents=True)
        try:
            with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as tar:
                for member in tar:
                    name = os.path.basename(member.name)
                    if member.isfile() and name.endswith(".png") and not name.startswith("."):
                        src = tar.extractfile(member)
                        if src:
                            (tmp / name).write_bytes(src.read())
            shutil.rmtree(dest, ignore_errors=True)
            os.replace(tmp, dest)
        except (tarfile.TarError, OSError, EOFError):
            shutil.rmtree(tmp, ignore_errors=True)

def dep11_icon(doc):
    icon = doc.get("Icon") or {}
    for cached in sorted(icon.get("cached") or [], key=lambda c: -int(c.get("width", 0) or 0)):
        size = f"{cached.get('width')}x{cached.get('height')}"
        for path in (doc["_base"] / "icons" / doc["_origin"] / size / cached.get("name", ""),
                     CACHE / "dep11-icons" / doc["_origin"] / size / cached.get("name", "")):
            if path.is_file():
                return str(path)
    for remote in icon.get("remote") or []:
        url = remote.get("url", "")
        return url if url.startswith("http") else doc["_media"].rstrip("/") + "/" + url
    stock = icon.get("stock")
    return f"/usr/share/icons/hicolor/128x128/apps/{stock}.png" if stock else ""

def dep11_screens(doc):
    shots = []
    for s in doc.get("Screenshots") or []:
        if not isinstance(s, dict):
            continue
        thumbs = sorted(s.get("thumbnails") or [], key=lambda t: abs(int(t.get("width", 0) or 0) - 752))
        img = (thumbs[0] if thumbs else s.get("source-image") or {}).get("url", "")
        if img:
            shots.append(img if img.startswith("http") else doc["_media"].rstrip("/") + "/" + img)
    return shots

def dep11_releases(doc):
    out = []
    for r in doc.get("Releases") or []:
        if isinstance(r, dict) and r.get("version"):
            date = time.strftime("%Y-%m-%d", time.gmtime(int(r.get("unix-timestamp", 0) or 0))) \
                if str(r.get("unix-timestamp", "")).isdigit() else ""
            out.append((r["version"], date, " ".join(html_text(localized(r.get("description"))))))
    return out[:8]

def dep11_index():
    """Fiches AppStream apt compactes (langue de la session), mises en cache
    pour que l'ouverture d'une fiche reste instantanée."""
    path = CACHE / f"dep11-{LANG}.json"
    # Clé : nom, taille et date de chaque fichier lu. apt garde la date du
    # serveur (2023 pour noble main), plus ancienne que le cache : une simple
    # comparaison de dates gardait pour toujours un cache vide écrit avant
    # l'arrivée des fiches (#2185).
    key = []
    for _, p in dep11_yaml_files():
        try:
            st = p.stat()
            key.append([str(p), st.st_size, int(st.st_mtime)])
        except OSError:
            pass
    icons = CACHE / "dep11-icons"
    if icons.is_dir():
        key += [[str(d), 0, int(d.stat().st_mtime)] for d in sorted(icons.iterdir())]
    cached = load_json(path, None) if path.exists() else None
    if isinstance(cached, dict) and cached.get("key") == key and isinstance(cached.get("apps"), dict):
        return cached["apps"]
    out = {}
    for pkg, doc in dep11_components().items():
        out[pkg] = {
            "Name": localized(doc.get("Name")), "Summary": localized(doc.get("Summary")),
            "Categories": doc.get("Categories") or [], "DeveloperName": localized(doc.get("DeveloperName")),
            "ID": str(doc.get("ID", "")), "ProjectLicense": doc.get("ProjectLicense", ""),
            "homepage": (doc.get("Url") or {}).get("homepage", "") if isinstance(doc.get("Url"), dict) else "",
            "icon": dep11_icon(doc), "description": html_text(localized(doc.get("Description"))),
            "screenshots": dep11_screens(doc), "releases": dep11_releases(doc),
        }
    try:
        atomic_write(path, json.dumps({"key": key, "apps": out}))
    except OSError:
        pass
    return out

def xml_text(el, tag):
    """Texte localisé d'un élément AppStream XML (xml:lang)."""
    best = None
    for child in el.findall(tag):
        lang = child.get("{http://www.w3.org/XML/1998/namespace}lang")
        if lang == LANG:
            return "".join(child.itertext()).strip()
        if lang is None and best is None:
            best = child
    return "".join(best.itertext()).strip() if best is not None else ""

def xml_description(el):
    for d in el.findall("description"):
        lang = d.get("{http://www.w3.org/XML/1998/namespace}lang")
        if lang in (None, LANG):
            parts = []
            for child in d:
                lang2 = child.get("{http://www.w3.org/XML/1998/namespace}lang")
                if lang2 not in (None, LANG):
                    continue
                if child.tag == "p":
                    parts.append("".join(child.itertext()).strip())
                elif child.tag in ("ul", "ol"):
                    parts += ["• " + "".join(li.itertext()).strip() for li in child if
                              li.get("{http://www.w3.org/XML/1998/namespace}lang") in (None, LANG)]
            return [p for p in parts if p]
    return []

def appstream_xml(data):
    """Composants d'un fichier AppStream XML (Flathub)."""
    try:
        if data[:2] == b"\x1f\x8b":
            data = gzip.decompress(data)
        root = ET.fromstring(data)
    except (ET.ParseError, OSError, EOFError):
        return []
    out = []
    for c in root.iter("component"):
        if c.get("type") not in ("desktop-application", "desktop", None):
            continue
        cid = (c.findtext("id") or "").strip()
        bundle = (c.findtext("bundle") or "").strip()
        ref = bundle.split("/")[1] if bundle.count("/") >= 2 else cid.removesuffix(".desktop")
        if not ref:
            continue
        shots = []
        for s in c.iter("screenshot"):
            imgs = [(abs(int(i.get("width", "0") or 0) - 752), i.text.strip()) for i in s.findall("image") if i.text]
            if imgs:
                shots.append(min(imgs)[1])
        releases = []
        for r in c.iter("release"):
            ts = r.get("timestamp", "")
            date = r.get("date", "") or (time.strftime("%Y-%m-%d", time.gmtime(int(ts))) if ts.isdigit() else "")
            releases.append((r.get("version", ""), date, " ".join(xml_description(r))))
        icons = {}
        for i in c.findall("icon"):
            icons.setdefault(i.get("type"), []).append((int(i.get("height", "0") or 0), (i.text or "").strip()))
        dev = c.find("developer")
        out.append({
            "ref": ref, "id": cid, "name": xml_text(c, "name") or ref,
            "summary": xml_text(c, "summary"), "description": xml_description(c),
            "categories": [x.text or "" for x in c.iter("category")],
            "publisher": xml_text(c, "developer_name") or (xml_text(dev, "name") if dev is not None else ""),
            "license": (c.findtext("project_license") or "").strip(),
            "homepage": next((u.text.strip() for u in c.findall("url") if u.get("type") == "homepage" and u.text), ""),
            "icons": icons, "screenshots": shots[:6], "releases": releases[:8],
        })
    return out

# ---------------------------------------------------------------------------
# Sources
# ---------------------------------------------------------------------------

class Source:
    """Interface d'une source de logiciels."""
    name = ""
    label = ""

    def available(self):
        return False

    def apps(self, force=False):
        return []

    def details(self, app):
        return app

    def install(self, ref, progress):
        return 1

    def remove(self, ref, progress):
        return 1

    def update(self, refs, progress):
        return 1

    def update_all(self, progress):
        return 0


def all_companions():
    """Lignes « compagnons=pkg:a,b » du catalogue (#2075) : paquet -> compagnons."""
    try:
        lines = CATALOG.read_text(encoding="utf-8").splitlines()
    except OSError:
        return {}
    out = {}
    for line in lines:
        if line.startswith("compagnons="):
            name, _, rest = line[11:].partition(":")
            out.setdefault(name, [p for p in rest.split(",") if re.fullmatch(r"[a-z0-9][a-z0-9+.-]{0,127}", p)])
    return out


def apt_companions(pkg):
    """Paquets à installer avec « pkg », quand l'application ne marche pas sans
    ce qu'apt ne fait que recommander (#2075)."""
    return all_companions().get(pkg, [])


class Apt(Source):
    name, label = "apt", "Ubuntu"
    local_only = False

    def available(self):
        return have("apt-get") and have("dpkg-query")

    def curated(self):
        apps, featured = {}, set()
        try:
            lines = CATALOG.read_text(encoding="utf-8").splitlines()
        except OSError:
            lines = []
        for line in lines:
            if line.startswith("featured="):
                featured.update(line[9:].split(","))
            elif line and not line.startswith("#") and line.count("|") >= 5:
                # id|catégorie|nom|paquet|éditeur|fr[|en|es|de]
                ident, cat, name, pkg, pub, *descs = line.split("|")
                descs = (descs + ["", "", ""])[:4]
                desc = dict(zip(("fr", "en", "es", "de"), descs)).get(LANG) or descs[0]
                apps[pkg] = {"id": ident, "cat": known_category(cat), "name": name, "pub": pub, "desc": desc}
        for pkg, entry in apps.items():
            entry["featured"] = entry["id"] in featured
        return apps

    def installed(self):
        code, out = run(["dpkg-query", "-W", "-f", "${Package}\t${db:Status-Abbrev}\t${Version}\t${Installed-Size}\n"])
        result = {}
        for line in out.splitlines():
            parts = line.split("\t")
            if len(parts) == 4 and parts[1].startswith("ii"):
                result[parts[0]] = (parts[2], int(parts[3] or 0) if parts[3].isdigit() else 0)
        return result

    # Sorties d'apt analysées : LC_ALL=C et non LANG=C, que LC_ALL de la
    # session (/etc/default/locale) emportait ; apt écrivait alors « Candidat : »
    # et les comptes créés après l'installation n'avaient aucun logiciel Ubuntu
    # (#2235).
    def upgradable(self):
        code, out = run(["apt", "list", "--upgradable"], 60, env={**os.environ, "LC_ALL": "C"})
        result = {}
        for line in out.splitlines():
            m = re.match(r"^([^/\s]+)/\S+\s+(\S+)", line)
            if m and "upgradable" in line:
                result[m.group(1)] = m.group(2)
        return result

    def candidates(self, pkgs):
        if not pkgs or not have("apt-cache"):
            return {}
        code, out = run(["apt-cache", "policy", *pkgs], 60, env={**os.environ, "LC_ALL": "C"})
        result, pkg = {}, None
        for line in out.splitlines():
            if line and not line.startswith(" ") and line.endswith(":"):
                pkg = line[:-1]
            elif line.strip().startswith("Candidate:") and pkg:
                cand = line.split(":", 1)[1].strip()
                if cand != "(none)":
                    result[pkg] = cand
        return result

    def snap_wrappers(self):
        """Paquets qui dépendent de snapd : de simples lanceurs d'un snap."""
        if not have("apt-cache"):
            return set()
        code, out = run(["apt-cache", "rdepends", "--no-recommends", "--no-suggests", "--no-enhances",
                         "--no-conflicts", "--no-breaks", "--no-replaces", "snapd"], 60,
                        env={**os.environ, "LC_ALL": "C"})
        names, started = set(), False
        for line in out.splitlines():
            if line.startswith("Reverse Depends:"):
                started = True
            elif started and line.strip():
                names.add(line.strip().lstrip("|").strip())
        return names

    def refresh_lists(self):
        """apt-get update en arrière-plan si les listes ont plus de 6 h."""
        lists = Path(ROOT + "/var/lib/apt/lists")
        try:
            age = time.time() - max((p.stat().st_mtime for p in lists.glob("*_Packages*")), default=0)
        except OSError:
            age = 0
        if age > REMOTE_TTL and not OFFLINE and network_up() and (is_root() or (admin(["true"]) or [""])[0] == "winlux-root"):
            run(admin(["apt-get", "-q", "-o", "DPkg::Lock::Timeout=30", "update"]) or ["true"], 600)

    def apps(self, force=False):
        # Système neuf : l'image est livrée sans listes apt
        # (prepare-apt-base.py). Sans elles la Boutique n'avait aucun
        # logiciel des dépôts avant « Actualiser » ; apt-get update est admis
        # sans autorisation par le relais (niveau « user ») (#2184).
        # Pas pendant la première passe, locale et rapide, du rafraîchissement.
        # Listes d'avant 50winlux-appstream, sans fiches AppStream : mises à
        # jour aussi, au plus toutes les 6 h (refresh_lists) (#2185).
        lists = Path(ROOT + "/var/lib/apt/lists")
        if force or (not self.local_only and (not any(lists.glob("*_Packages*"))
                                               or not any(lists.glob("*_dep11_Components-*")))):
            self.refresh_lists()
        if not OFFLINE and not self.local_only:
            dep11_icon_archives(force)
        curated, comps = self.curated(), dep11_index()
        installed, upgradable = self.installed(), self.upgradable()
        cands = self.candidates([p for p in curated if p not in comps])
        self.system_updates = len(upgradable)
        # Paquets de transition vers Snap (thunderbird, firefox, chromium-browser
        # d'Ubuntu) : sans snapd ni systemd leur installation échoue (#1513).
        snap_only = set() if os.path.exists(ROOT + "/run/snapd.socket") else self.snap_wrappers()
        out = []
        for pkg in sorted(set(curated) | set(comps)):
            doc, cur = comps.get(pkg) or {}, curated.get(pkg)
            if not doc and pkg not in cands and pkg not in installed:
                continue  # absent des dépôts configurés
            if pkg in snap_only and pkg not in installed:
                continue
            ver = installed.get(pkg, ("", 0))[0]
            app = App("apt", pkg, (cur["name"] if cur else doc.get("Name")) or pkg,
                      rank=0 if cur and cur["featured"] else (1 if cur else 3),
                      summary=(cur["desc"] if cur else "") or doc.get("Summary", ""),
                      category=cur["cat"] if cur else category_of(doc.get("Categories", [])),
                      publisher=(cur["pub"] if cur else "") or doc.get("DeveloperName", ""),
                      icon=doc.get("icon", ""), featured=bool(cur and cur["featured"]),
                      version=ver, available=upgradable.get(pkg, cands.get(pkg, ver)),
                      state="u" if pkg in upgradable else ("i" if ver else "a"),
                      appstream_id=doc.get("ID", "").removesuffix(".desktop").lower())
            out.append(app)
        return out

    def details(self, app):
        code, out = run(["apt-cache", "show", "--no-all-versions", app.ref], 30, env={**os.environ, "LANG": "C"})
        info, desc, in_desc = {}, [], False
        for line in out.splitlines():
            if in_desc and line.startswith(" "):
                text = line.strip()
                desc.append("" if text == "." else text)
                continue
            in_desc = False
            if ":" in line:
                k, v = line.split(":", 1)
                info[k] = v.strip()
                if k == "Description":
                    in_desc = True
        doc = dep11_index().get(app.ref) or {}
        if doc:
            app.description = doc["description"] or app.description
            app.screenshots = doc["screenshots"]
            app.releases = [tuple(r) for r in doc["releases"]]
            app.license = doc["ProjectLicense"]
            app.homepage = doc["homepage"]
        if not app.description:
            paras = " ".join(desc).split("  ")
            app.description = [p.strip() for p in re.split(r"\s{2,}|\n", "\n".join(desc)) if p.strip()] or paras
        app.homepage = app.homepage or info.get("Homepage", "")
        app.publisher = app.publisher or info.get("Maintainer", "").split("<")[0].strip()
        app.available = app.available or info.get("Version", "")
        if info.get("Installed-Size", "").isdigit():
            app.size_kb = int(info["Installed-Size"])
        if not app.license:
            app.license = self.copyright(app.ref)
        if not app.releases:
            app.releases = self.changelog(app.ref)
        return app

    def more_screenshots(self, app):
        """Captures de screenshots.debian.net pour les paquets sans AppStream."""
        data = fetch(f"https://screenshots.debian.net/json/package/{urllib.parse.quote(app.ref)}", 8)
        try:
            shots = json.loads(data or b"{}").get("screenshots", [])
            return [s.get("large_image_url") or s.get("small_image_url") for s in shots][:5]
        except (ValueError, AttributeError):
            return []

    def copyright(self, pkg):
        try:
            text = Path(f"{ROOT}/usr/share/doc/{pkg}/copyright").read_text(errors="replace")
        except OSError:
            return ""
        m = re.search(r"^License:\s*(\S.*)$", text, re.M)
        return m.group(1).strip() if m else ""

    def changelog(self, pkg):
        path = Path(f"{ROOT}/usr/share/doc/{pkg}/changelog.Debian.gz")
        try:
            text = gzip.decompress(path.read_bytes()).decode("utf-8", "replace")
        except (OSError, EOFError):
            return []
        out = []
        for m in re.finditer(r"^\S+ \(([^)]+)\)[^\n]*\n(.*?)^ -- [^\n]*?(\w{3}, \d+ \w{3} \d{4})", text, re.M | re.S):
            items = [l.strip(" *-") for l in m.group(2).splitlines() if l.strip().startswith("*")]
            out.append((m.group(1), m.group(3), " ; ".join(items)[:300]))
            if len(out) >= 5:
                break
        return out

    def apt(self, args, progress):
        return self.watch(lambda w: admin(["apt-get", "-y", "-q", "-o", "DPkg::Lock::Timeout=120", "-o",
                                           "Dpkg::Use-Pty=0", "-o", f"APT::Status-Fd={w}", *args]), progress)

    def watch(self, build, progress):
        """Lance la commande rendue par build(fd) et suit l'avancement qu'apt
        écrit sur ce descripteur (APT::Status-Fd)."""
        r, w = os.pipe()
        cmd = build(w)
        if cmd is None:
            os.close(r)
            os.close(w)
            return 126
        if os.path.basename(cmd[0]) in ("winlux-root", "pkexec"):
            # Une demande d'autorisation peut s'ouvrir avant la première ligne
            # d'apt : le dire plutôt qu'un pourcentage figé (#2199).
            progress(None, tr("ed_authorize"))
        env = {**os.environ, "DEBIAN_FRONTEND": "noninteractive", "LC_ALL": "C.UTF-8"}
        with open(STORE_RUN / "store.log", "ab") as log:
            try:
                proc = subprocess.Popen(cmd, stdout=log, stderr=log, stdin=subprocess.DEVNULL,
                                        pass_fds=(w,), env=env)
            except OSError:
                os.close(r)
                os.close(w)
                return 127
            os.close(w)
            with os.fdopen(r, "r", errors="replace") as status:
                for line in status:
                    parts = line.rstrip("\n").split(":", 3)
                    if len(parts) == 4 and parts[0] in ("dlstatus", "pmstatus"):
                        try:
                            pct = int(float(parts[2]))
                        except ValueError:
                            pct = 0
                        if parts[0] == "pmstatus" and re.match(TRIGGERS, parts[3].strip()):
                            # Déclencheurs de dpkg : sans avancement mesurable,
                            # dit tel quel plutôt qu'un 99 % figé (#2186).
                            progress(None, apt_message(parts[0], parts[3]))
                        else:
                            progress(pct // 2 if parts[0] == "dlstatus" else 50 + pct // 2, apt_message(parts[0], parts[3]))
            return proc.wait()

    def install(self, ref, progress):
        before = set(self.installed())
        # Paquets compagnons (#2075) : sans les recommandations d'apt,
        # virt-manager et Boxes arrivaient sans QEMU ni pilote libvirt. Dans le
        # même appel qu'eux : un second apt-get redemandait l'autorisation
        # administrateur une fois les 5 minutes de la première passées (#2199).
        # Un compagnon déjà installé n'est pas nommé, pour ne pas changer sa marque.
        extras = [c for c in apt_companions(ref) if c not in before]
        code = self.apt(["install", "--no-install-recommends", "--", ref, *extras], progress)
        if code == 0:
            # Ce que cette installation a apporté, pour le retirer avec elle
            # (#2189), et les compagnons qu'elle a installés (#2199).
            state = load_json(STATE, {})
            state.setdefault("apt", {})[ref] = sorted(set(self.installed()) - before - {ref})
            state.setdefault("apt_companions", {})[ref] = extras
            save_state(state)
        return code

    def purge_set(self, refs):
        """Paquets qu'« apt-get purge refs » retirerait (simulation, sans droits)."""
        code, out = run(["apt-get", "-s", "-o", "Debug::NoLocking=1", "purge", "--", *refs], 120,
                        env={**os.environ, "LC_ALL": "C"})
        return {m.group(1) for m in re.finditer(r"^(?:Purg|Remv) (\S+)", out, re.M)} if code == 0 else None

    def own_companions(self, ref, state, installed):
        """Compagnons installés par ref (#2199), qui partent avec lui : ni
        compagnon d'un autre logiciel du catalogue installé, ni dépendance
        d'un autre paquet (sa purge en retirerait d'autres)."""
        owners = {}
        for p, cs in all_companions().items():
            if p in installed and p != ref:
                for c in cs:
                    owners.setdefault(c, p)
        mine = [c for c in state.get("apt_companions", {}).get(ref, []) if c in installed]
        # Compagnon d'un autre logiciel installé (traductions de LibreOffice
        # partagées par Writer et Calc) : il reste, et passe à ce logiciel pour
        # partir avec lui plus tard.
        for c in [c for c in mine if c in owners]:
            kept = state.setdefault("apt_companions", {}).setdefault(owners[c], [])
            if c not in kept:
                kept.append(c)
        mine = [c for c in mine if c not in owners]
        alone = self.purge_set([ref]) if mine else None
        if alone is None:
            return []
        keep = []
        for c in mine:
            gone = self.purge_set([ref, c])
            if gone is not None and not gone - alone - {c}:
                keep.append(c)
        return keep

    def removal_blocker(self, ref):
        """Paquet essentiel ou protégé (winlux-desktop) qui dépend de ref : apt
        refuserait de le retirer (code 100) et la Boutique n'affichait que
        « Échec (100) » (#2234). Simulation sans droits, donc avant toute
        demande d'autorisation ; "" si rien ne bloque ou si l'on ne sait pas."""
        try:
            out = subprocess.run(["apt-get", "-s", "-q", "purge", "--autoremove", "--", ref],
                                 stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=120,
                                 stdin=subprocess.DEVNULL, env={**os.environ, "LC_ALL": "C"})
        except (OSError, subprocess.SubprocessError):
            return ""
        if out.returncode == 0:
            return ""
        # apt nomme le paquet qui perdrait sa dépendance (« winlux-desktop :
        # Depends: espeak-ng but it is not going to be installed ») ou liste
        # les paquets essentiels qu'il faudrait retirer.
        named = re.findall(r"^\s*(\S+) : (?:Pre-)?Depends:", out.stdout, re.M)
        warn = re.search(r"essential packages will be removed\.?\n((?:\s+\S.*\n?)+)", out.stdout)
        if warn:
            named += warn.group(1).split()
        if not named:
            return ""
        code, info = run(["dpkg-query", "-W", "-f", "${Package}\t${Essential}\t${Protected}\n", *dict.fromkeys(named)],
                         30, env={**os.environ, "LC_ALL": "C"})
        for line in info.splitlines():
            parts = line.split("\t")
            if len(parts) == 3 and "yes" in (parts[1], parts[2]):
                return parts[0]
        return ""

    def remove(self, ref, progress):
        self.blocker = self.removal_blocker(ref)
        if self.blocker:
            return SYSTEM_PART
        # Désinstaller sans trace, comme Windows : fichiers de configuration du
        # paquet et dépendances installées pour lui seul partent aussi (apt
        # remove laissait 10 bibliothèques et les réglages de Démineur).
        state = load_json(STATE, {})
        companions = self.own_companions(ref, state, self.installed())
        code = self.apt(["purge", "--", ref, *companions], progress)
        if code != 0:
            return code
        brought = set(state.get("apt", {}).pop(ref, []))
        state.get("apt_companions", {}).pop(ref, None)
        save_state(state)
        installed = self.installed()
        # Compagnons des logiciels du catalogue encore installés : jamais
        # retirés (purge --autoremove de Knights emportait le QEMU de
        # virt-manager), et remis s'il en manque (#2189).
        protected = {c for p, cs in all_companions().items() if p in installed for c in cs}
        # Devenu inutile : ce qu'apt retirerait d'office, plus ce que cette
        # installation a apporté et que seule une suggestion retient
        # (systemd-container, suggéré par systemd) (#2189).
        unneeded = self.autoremovable() | (self.autoremovable(suggests=False) & brought)
        unneeded -= protected
        if unneeded:
            self.apt(["purge", "--", *sorted(unneeded)], progress)
            installed = self.installed()
        missing = sorted(c for c in protected if c not in installed)
        if missing:
            self.apt(["install", "--no-install-recommends", "--mark-auto", "--", *missing], progress)
        return code

    def autoremovable(self, suggests=True):
        """Paquets qu'« apt-get autoremove » retirerait (simulation, sans droits)."""
        cmd = ["apt-get", "-s", "-o", "Debug::NoLocking=1", "autoremove"]
        if not suggests:
            cmd[2:2] = ["-o", "APT::AutoRemove::SuggestsImportant=false"]
        code, out = run(cmd, 120, env={**os.environ, "LC_ALL": "C"})
        return {m.group(1) for m in re.finditer(r"^Remv (\S+)", out, re.M)} if code == 0 else set()

    def update(self, refs, progress):
        return self.apt(["install", "--only-upgrade", "--", *refs], progress)

    def update_all(self, progress):
        return self.apt(["upgrade"], progress)


class Flatpak(Source):
    name, label = "flatpak", "Flathub"

    def remotes(self):
        code, out = run(["flatpak", "remotes", "--columns=name,options"], 20)
        names = [l.split("\t")[0].strip() for l in out.splitlines() if l.strip() and "disabled" not in l]
        # Une boutique retirée (Paramètres > Applications) n'est plus proposée,
        # même si son dépôt reste déclaré pour les applications installées.
        offered = {c.get("remote", c["id"]) for c in chosen_catalogs() if c.get("kind") == "flatpak"}
        known = {c.get("remote", c["id"]) for c in catalog_defs() if c.get("kind") == "flatpak"}
        return [n for n in names if n not in known or n in offered]

    def available(self):
        return have("flatpak") and bool(self.remotes())

    def user_remotes(self):
        """Boutiques Flatpak choisies : le dépôt vérifié par winlux-store-catalogs
        (/etc/winlux/store-repos) est déclaré pour ce compte, sans réseau ; les
        logiciels s'installent alors sans droits administrateur (--user)."""
        if not have("flatpak"):
            return
        code, out = run(["flatpak", "remotes", "--user", "--columns=name"], 20)
        present = {l.strip() for l in out.splitlines() if l.strip()}
        for c in chosen_catalogs():
            remote = c.get("remote", c["id"])
            repo = Path(ROOT + f"/etc/winlux/store-repos/{c['id']}.flatpakrepo")
            if c.get("kind") != "flatpak" or remote in present or not repo.is_file():
                continue
            if run(["flatpak", "remote-add", "--user", "--if-not-exists", "--from", remote, str(repo)], 60)[0] == 0 \
                    and not OFFLINE:
                run(["flatpak", "update", "--user", "--appstream", "-y", "--noninteractive", remote], 300)

    def appstream_dirs(self, remote):
        for base in (Path(ROOT + "/var/lib/flatpak"), DATA / "flatpak"):
            d = base / "appstream" / remote / "x86_64" / "active"
            if d.is_dir():
                yield d

    def installed(self):
        code, out = run(["flatpak", "list", "--app", "--columns=application,version,origin"], 30)
        res = {}
        for line in out.splitlines():
            p = line.split("\t")
            if p and p[0]:
                res[p[0]] = p[1] if len(p) > 1 and p[1] else tr("installed_version")
        return res

    def updates(self):
        code, out = run(["flatpak", "remote-ls", "--updates", "--app", "--columns=application,version"], 60)
        return {p[0]: (p[1] if len(p) > 1 else "") for p in (l.split("\t") for l in out.splitlines()) if p and p[0]}

    def apps(self, force=False):
        if force and not OFFLINE:
            run(["flatpak", "update", "--appstream", "-y", "--noninteractive"], 300)
        installed, updates = self.installed(), self.updates()
        out, seen = [], set()
        for remote in self.remotes():
            for d in self.appstream_dirs(remote):
                xmlf = next((p for p in (d / "appstream.xml.gz", d / "appstream.xml") if p.exists()), None)
                if xmlf is None:
                    continue
                for c in appstream_xml(xmlf.read_bytes()):
                    if c["ref"] in seen:
                        continue
                    seen.add(c["ref"])
                    icon = ""
                    for h, name in sorted(c["icons"].get("cached", []), reverse=True):
                        p = d / "icons" / f"{h}x{h}" / name
                        if p.is_file():
                            icon = str(p)
                            break
                    if not icon:
                        icon = next((n for _, n in c["icons"].get("remote", [])), "")
                    ver = installed.get(c["ref"], "")
                    latest = c["releases"][0][0] if c["releases"] else ""
                    app = App("flatpak", c["ref"], c["name"], summary=c["summary"], description=c["description"],
                              category=category_of(c["categories"]), publisher=c["publisher"],
                              license=c["license"], homepage=c["homepage"], icon=icon,
                              screenshots=c["screenshots"], releases=c["releases"],
                              version=ver, available=updates.get(c["ref"]) or latest or ver,
                              state="u" if c["ref"] in updates else ("i" if ver else "a"),
                              appstream_id=c["id"].removesuffix(".desktop").lower())
                    app.remote = remote
                    out.append(app)
        return out

    def flatpak(self, args, progress):
        progress(5, "Flatpak...")
        with open(STORE_RUN / "store.log", "ab") as log:
            try:
                proc = subprocess.Popen(["flatpak", *args, "-y", "--noninteractive"], stdout=subprocess.PIPE,
                                        stderr=log, stdin=subprocess.DEVNULL)
            except OSError:
                return 127
            for raw in iter(lambda: proc.stdout.readline(), b""):
                text = raw.decode("utf-8", "replace").strip()
                m = re.search(r"(\d{1,3})%", text)
                if m:
                    progress(min(99, int(m.group(1))), text[:120])
                log.write(raw)
            return proc.wait()

    def commit(self, remote, ref):
        """Révision (somme SHA-256 OSTree signée) que le dépôt sert pour ref."""
        for scope in (["--user"], []):
            code, out = run(["flatpak", "remote-info", *scope, "--cached", "--show-commit", remote, ref], 30)
            commit = out.strip().splitlines()[-1].strip() if code == 0 and out.strip() else ""
            if re.fullmatch(r"[0-9a-f]{64}", commit):
                return commit
        return ""

    def install(self, ref, progress):
        self.user_remotes()
        remote = next(iter(self.remotes()), "flathub")
        app = next((a for a in self.apps() if a.ref == ref), None)
        commit = self.commit(remote, ref)
        if app is None or not commit:
            return 2
        # Confirmation avant tout téléchargement, Annuler par défaut (#1678) :
        # la révision montrée est celle installée, puis vérifiée.
        progress(None, tr("ed_waiting"))
        if not confirm({"name": app.name, "publisher": app.publisher or "Flathub", "licence": ""},
                       {"version": app.available or "?", "source": f"Flathub ({remote}) https://flathub.org/apps/{ref}",
                        "commit": commit},
                       notes=("fp_linux",)):
            return 9
        # Installation du compte : ni mot de passe ni service système requis.
        code = self.flatpak(["install", "--user", remote, ref], progress)
        if code == 0:
            got = run(["flatpak", "info", "--user", "--show-commit", ref], 30)[1].strip()
            if got != commit:
                # Le dépôt a avancé entre la confirmation et le téléchargement :
                # revenir à la révision confirmée.
                code = self.flatpak(["update", "--user", f"--commit={commit}", ref], progress)
        return code

    def remove(self, ref, progress):
        return self.flatpak(["uninstall", ref], progress)

    def update(self, refs, progress):
        return self.flatpak(["update", *refs], progress)

    def update_all(self, progress):
        return self.flatpak(["update"], progress)


class SnapdClient(http.client.HTTPConnection):
    def __init__(self, path):
        super().__init__("localhost", timeout=20)
        self.path = path

    def connect(self):
        self.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.sock.settimeout(20)
        self.sock.connect(self.path)


class Snap(Source):
    name, label = "snap", "Snap Store"
    SOCKET = ROOT + "/run/snapd.socket"
    SECTIONS = ["featured", "productivity", "development", "games", "photo-and-video",
                "music-and-audio", "utilities", "art-and-design"]

    def available(self):
        return have("snap") and os.path.exists(self.SOCKET)

    def api(self, path):
        try:
            conn = SnapdClient(self.SOCKET)
            conn.request("GET", path)
            data = json.loads(conn.getresponse().read() or b"{}")
            conn.close()
            return data.get("result")
        except (OSError, ValueError, http.client.HTTPException):
            return None

    def apps(self, force=False):
        cache = CACHE / "remote" / "snap.json"
        found = load_json(cache, {}) if cache.exists() else {}
        if force or not found or time.time() - cache.stat().st_mtime > REMOTE_TTL:
            fresh = {}
            for section in self.SECTIONS:
                for s in self.api(f"/v2/find?section={section}") or []:
                    s["_section"] = section
                    fresh.setdefault(s.get("name"), s)
            if fresh:
                found = fresh
                atomic_write(cache, json.dumps(found))
        installed = {s.get("name"): s for s in self.api("/v2/snaps") or []}
        code, out = run(["snap", "refresh", "--list"], 60)
        updates = {l.split()[0]: l.split()[1] for l in out.splitlines()[1:] if len(l.split()) > 1}
        out_apps = []
        for name, s in {**found, **{k: v for k, v in installed.items() if k not in found}}.items():
            if not name or s.get("type", "app") != "app":
                continue
            medias = s.get("media") or []
            ver = (installed.get(name) or {}).get("version", "")
            app = App("snap", name, s.get("title") or name, summary=s.get("summary", ""),
                      description=[p for p in (s.get("description") or "").split("\n") if p.strip()],
                      category=category_of([s.get("_section", "")] + [c.get("name", "") for c in s.get("categories") or []]),
                      publisher=(s.get("publisher") or {}).get("display-name", ""), license=s.get("license", ""),
                      homepage=s.get("website", "") or s.get("store-url", ""),
                      icon=next((m["url"] for m in medias if m.get("type") == "icon"), ""),
                      screenshots=[m["url"] for m in medias if m.get("type") == "screenshot"][:6],
                      version=ver, available=updates.get(name) or s.get("version", ""),
                      size_kb=int(s.get("download-size", 0) or 0) // 1024,
                      state="u" if name in updates else ("i" if ver else "a"),
                      featured=s.get("_section") == "featured")
            app.classic = s.get("confinement") == "classic"
            out_apps.append(app)
        return out_apps

    def snap(self, args, progress):
        cmd = admin(["snap", *args])
        if cmd is None:
            return 126
        progress(10, "Snap Store...")
        with open(STORE_RUN / "store.log", "ab") as log:
            try:
                return subprocess.run(cmd, stdout=log, stderr=log, stdin=subprocess.DEVNULL, timeout=1800).returncode
            except (OSError, subprocess.SubprocessError):
                return 127

    def install(self, ref, progress):
        cached = load_json(CACHE / "remote" / "snap.json", {}).get(ref, {})
        return self.snap(["install", ref] + (["--classic"] if cached.get("confinement") == "classic" else []), progress)

    def remove(self, ref, progress):
        return self.snap(["remove", ref], progress)

    def update(self, refs, progress):
        return self.snap(["refresh", *refs], progress)

    def update_all(self, progress):
        return self.snap(["refresh"], progress)


class AppImage(Source):
    """Catalogue AppImageHub ; les AppImage vont dans ~/Applications."""
    name, label = "appimage", "AppImage"
    FEED = "https://appimage.github.io/feed.json"
    MEDIA = "https://appimage.github.io/database/"

    def __init__(self):
        self.feed = None

    def load(self, force=False):
        if self.feed is None or force:
            data = cached_fetch(os.environ.get("WINLUX_APPIMAGE_FEED", self.FEED), "appimage.json", force=force)
            try:
                self.feed = json.loads(data).get("items", []) if data else []
            except ValueError:
                self.feed = []
        return self.feed

    def enabled(self):
        # AppImageHub n'examine ni ne signe rien (docs/BOUTIQUES.md) : son
        # catalogue n'est lu que pour un compte qui en a déjà installé une.
        return bool(load_json(STATE, {}).get("appimage")) or os.environ.get("WINLUX_STORE_APPIMAGEHUB") == "1"

    def available(self):
        return self.enabled() and bool(self.load())

    def apps(self, force=False):
        state = load_json(STATE, {}).get("appimage", {})
        out = []
        for item in self.load(force) if self.enabled() else []:
            name = item.get("name", "")
            github = next((l.get("url") for l in item.get("links") or [] if l.get("type") == "GitHub"), "")
            if not name or not github:
                continue
            ref = re.sub(r"[^A-Za-z0-9._-]", "_", name)
            ver = (state.get(ref) or {}).get("version", "")
            icons = item.get("icons") or []
            app = App("appimage", ref, name, summary=(item.get("description") or "").split(".")[0][:140],
                      description=[item.get("description", "")], category=category_of(item.get("categories") or []),
                      publisher=", ".join(a.get("name", "") for a in item.get("authors") or []),
                      license=item.get("license") or "", homepage=f"https://github.com/{github}",
                      icon=self.MEDIA + icons[0] if icons else "",
                      screenshots=[self.MEDIA + s for s in item.get("screenshots") or []][:5],
                      version=ver, state="i" if ver else "a")
            app.github = github
            out.append(app)
        return out

    def latest(self, github):
        data = fetch(f"https://api.github.com/repos/{github}/releases/latest", 20)
        try:
            rel = json.loads(data or b"{}")
        except ValueError:
            return None, None
        for asset in rel.get("assets") or []:
            n = asset.get("name", "")
            if n.lower().endswith(".appimage") and not re.search(r"(arm|aarch64|i386|i686)", n, re.I):
                return rel.get("tag_name", ""), asset.get("browser_download_url")
        return None, None

    def details(self, app):
        if getattr(app, "github", "") and not app.available:
            app.available = self.latest(app.github)[0] or ""
        return app

    def install(self, ref, progress):
        app = next((a for a in self.apps() if a.ref == ref), None)
        if app is None:
            return 2
        progress(5, tr("latest"))
        tag, url = self.latest(app.github)
        if not url:
            return 3
        data = fetch(url, 300, 2 << 30)
        if not data or not data[:4] == b"\x7fELF":
            return 4
        dest = HOME / "Applications" / f"{ref}.AppImage"
        dest.parent.mkdir(parents=True, exist_ok=True)
        tmp = dest.with_suffix(".part")
        tmp.write_bytes(data)
        tmp.chmod(0o755)
        os.replace(tmp, dest)
        icon = media(app.icon, "icons")
        desktop = DATA / "applications" / f"winlux-appimage-{ref}.desktop"
        desktop.parent.mkdir(parents=True, exist_ok=True)
        desktop.write_text(f"[Desktop Entry]\nType=Application\nName={app.name}\nExec=\"{dest}\"\n"
                           f"Icon={icon}\nTerminal=false\nCategories=Utility;\nX-Winlux-Store={app.key}\n")
        state = load_json(STATE, {})
        state.setdefault("appimage", {})[ref] = {"version": tag, "path": str(dest)}
        save_state(state)
        return 0

    def remove(self, ref, progress):
        state = load_json(STATE, {})
        entry = state.get("appimage", {}).pop(ref, None)
        if entry is None:
            return 2
        for p in (Path(entry.get("path", "")), DATA / "applications" / f"winlux-appimage-{ref}.desktop"):
            if p.is_file():
                p.unlink()
        save_state(state)
        return 0

    def update(self, refs, progress):
        return max((self.install(r, progress) for r in refs), default=0)

    def update_all(self, progress):
        return self.update(list(load_json(STATE, {}).get("appimage", {})), progress)


# ---------------------------------------------------------------------------
# Logiciels publiés pour Linux par leur éditeur (Claude, ChatGPT, Spotify…)
# ---------------------------------------------------------------------------

EDITEURS = Path(os.environ.get("WINLUX_STORE_EDITEURS", ROOT + "/usr/share/winlux/store-editeurs.json"))
# Programmes .exe installés et utilisés sur le banc de Winlux (#1515) : livré
# avec le système, chaque fichier épinglé (adresse officielle, version, SHA-256).
VALIDES = Path(os.environ.get("WINLUX_STORE_VALIDES", ROOT + "/usr/share/winlux/store-windows-valides.json"))
# Fenêtre de confirmation (produit, version, éditeur, source, empreinte ;
# Annuler par défaut) : rien n'est téléchargé sans elle (#1056).
CONFIRM = os.environ.get("WINLUX_STORE_CONFIRM", "/usr/lib/winlux/winlux-store-confirm")
REPOS_TOOL = "winlux-store-repos"
# Code de winlux-root quand le Contrôle de compte d'utilisateur est refusé
# (ERROR_CANCELLED 1223, modulo 256).
DENIED = 1223 % 256
DEB_NAME = re.compile(r"[a-z0-9][a-z0-9+.-]{0,127}")
DEB_VERSION = re.compile(r"[A-Za-z0-9.+:~_-]{1,128}")


def editeur_defs():
    """Entrées valides du catalogue des éditeurs ; une entrée « deb » sans
    version ni empreinte épinglées reste masquée."""
    out = []
    for e in load_json(EDITEURS, {}).get("apps", []):
        if not isinstance(e, dict) or not re.fullmatch(r"[a-z0-9][a-z0-9-]{0,40}", str(e.get("id", ""))):
            continue
        if not DEB_NAME.fullmatch(str(e.get("package", ""))):
            continue
        if e.get("kind") == "index" and str(e.get("base", "")).startswith(("https://", "file:")) and e.get("index"):
            out.append(e)
        elif e.get("kind") == "deb" and str(e.get("url", "")).startswith(("https://", "file:")) \
                and re.fullmatch(r"[0-9a-f]{64}", str(e.get("sha256", ""))) and DEB_VERSION.fullmatch(str(e.get("version", ""))):
            out.append(e)
    return out


def compare_versions(a, op, b):
    try:
        return subprocess.run(["dpkg", "--compare-versions", a, op, b], timeout=10).returncode == 0
    except (OSError, subprocess.SubprocessError):
        return a != b if op == "ne" else False


def index_select(data, package):
    """Paquet amd64 (ou all) le plus récent d'un index Packages d'éditeur :
    nom de fichier, version et empreinte contrôlés avant tout usage."""
    if data[:2] == b"\x1f\x8b":
        data = gzip.decompress(data)
    best = None
    for stanza in data.decode("utf-8", "replace").split("\n\n"):
        f = dict(l.split(": ", 1) for l in stanza.splitlines() if ": " in l and not l.startswith(" "))
        if f.get("Package") != package or f.get("Architecture") not in ("amd64", "all"):
            continue
        name = f.get("Filename", "")
        if ".." in name.split("/") or name.startswith("/") or not re.fullmatch(r"[A-Za-z0-9_+~./:%-]+\.deb", name):
            continue
        if not re.fullmatch(r"[0-9a-f]{64}", f.get("SHA256", "")) or not DEB_VERSION.fullmatch(f.get("Version", "")):
            continue
        if best is None or compare_versions(f["Version"], "gt", best["Version"]):
            best = f
    return best


def editeur_url(entry, filename):
    """Adresse du paquet : relative à la racine du dépôt, y compris pour un
    dépôt « plat » (Sublime Text : files/… sous download.sublimetext.com)."""
    url = urllib.parse.urljoin(entry["base"], filename.removeprefix("./"))
    host = urllib.parse.urlparse(url).hostname or ""
    if url.startswith("file:") and entry["base"].startswith("file:"):
        return url
    return url if url.startswith("https://") and host in entry.get("hosts", []) else ""


def editeur_info(entry, force=False):
    """Version, adresse, empreinte et taille de ce que le Store installerait."""
    if entry["kind"] == "deb":
        return {"version": entry["version"], "source": entry["url"], "sha256": entry["sha256"],
                "size": str(entry.get("size", ""))}
    url = urllib.parse.urljoin(entry["base"], entry["index"])
    data = fetch(url, 20) if force else cached_fetch(url, f"editeur-{entry['id']}.Packages")
    if not data:
        return {}
    try:
        f = index_select(data, entry["package"])
    except (OSError, EOFError, ValueError):
        return {}
    if not f:
        return {}
    source = editeur_url(entry, f["Filename"])
    if not source:
        return {}
    return {"version": f["Version"], "source": source, "sha256": f["SHA256"],
            "size": f.get("Size", "") if f.get("Size", "").isdigit() else ""}


def confirmation_text(entry, info, update=False, notes=("ed_repo",)):
    """(titre, texte) montrés avant le téléchargement, dans la langue de l'interface."""
    size = str(info.get("size", ""))
    lines = [tr("ed_publisher", publisher=entry["publisher"]), tr("ed_version", version=info["version"]),
             tr("ed_source", source=info["source"])]
    if size.isdigit():
        lines.append(tr("ed_size", size=max(1, round(int(size) / 1_000_000))))
    if entry.get("licence"):
        lines.append(tr("ed_licence_free" if entry.get("licence") == "libre" else "ed_licence_owner"))
    if info.get("commit"):
        lines.append(tr("fp_commit", commit=info["commit"]))
    elif info.get("sha512"):
        lines.append(tr("ed_sha512", sha=info["sha512"]))
    else:
        lines.append(tr("ed_sha", sha=info["sha256"]))
    lines += [tr(n) for n in notes]
    return tr("ed_update_title" if update else "ed_title", name=entry["name"]), "\n".join(lines)


def confirm(entry, info, update=False, notes=("ed_repo",)):
    """True seulement si la personne a cliqué « Installer » ; Annuler, fermer
    la fenêtre ou l'absence d'affichage valent refus."""
    title, text = confirmation_text(entry, info, update, notes)
    try:
        return subprocess.run([sys.executable, "-I", CONFIRM, "--title", title, "--text", text,
                               "--ok", tr("ed_ok_update" if update else "ed_ok"), "--cancel", tr("ed_cancel")]
                              if CONFIRM.endswith(".py") else
                              [CONFIRM, "--title", title, "--text", text,
                               "--ok", tr("ed_ok_update" if update else "ed_ok"), "--cancel", tr("ed_cancel")],
                              timeout=3600).returncode == 0
    except (OSError, subprocess.SubprocessError):
        return False


def sha256_file(path):
    digest = hashlib.sha256()
    with open(path, "rb") as stream:
        for chunk in iter(lambda: stream.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


class Editeur(Source):
    """Paquet .deb de l'éditeur : index lu chez lui, confirmation, empreinte
    vérifiée, puis apt-get sur le fichier ; désinstallation par purge, et le
    dépôt que le paquet de l'éditeur a ajouté est retiré."""
    name = "editeur"

    @property
    def label(self):
        return tr("ed_label")

    def available(self):
        return have("dpkg-query") and have("apt-get") and bool(editeur_defs())

    def entry(self, ref):
        return next((e for e in editeur_defs() if e["id"] == ref), None)

    def installed(self, package):
        code, out = run(["dpkg-query", "-W", "-f", "${db:Status-Abbrev}\t${Version}", package], 15)
        status, _, version = out.partition("\t")
        return version.strip() if code == 0 and status.startswith("ii") else ""

    def apps(self, force=False):
        out, defs, infos = [], editeur_defs(), {}
        def read(e):
            infos[e["id"]] = editeur_info(e, False)
        # Index des éditeurs lus en parallèle : un dépôt lent n'attend pas les autres.
        threads = [threading.Thread(target=read, args=(e,), daemon=True) for e in ([] if OFFLINE else defs)]
        for t in threads:
            t.start()
        for t in threads:
            t.join(60)
        for e in defs:
            info = dict(infos.get(e["id"]) or {})
            ver = self.installed(e["package"])
            latest = info.get("version", "")
            update = bool(ver and latest and compare_versions(latest, "gt", ver))
            desc = e.get("desc", {})
            app = App("editeur", e["id"], e["name"], summary=desc.get(LANG) or desc.get("fr", ""),
                      category=known_category(e.get("category", "")), publisher=e["publisher"],
                      license=tr("ed_licence_free" if e.get("licence") == "libre" else "ed_licence_owner"),
                      homepage=e.get("site", ""), version=ver, available=latest or ver,
                      state="u" if update else ("i" if ver else "a"), rank=1)
            if info.get("size", "").isdigit():
                app.size_kb = int(info["size"]) // 1024
            out.append(app)
        return out

    def details(self, app):
        e = self.entry(app.ref)
        if e:
            desc = e.get("desc", {})
            info = editeur_info(e, False)
            app.description = [desc.get(LANG) or desc.get("fr", "")]
            if info:
                app.description.append(tr("ed_source", source=info["source"]))
                app.description.append(tr("ed_sha", sha=info["sha256"]))
            app.description.append(tr("ed_repo"))
        return app

    def fetch_deb(self, e, info, progress):
        """Téléchargement dans un dossier neuf et vide ; version, nom du paquet
        et empreinte contrôlés. Rend le chemin du fichier ou un code d'erreur."""
        CACHE.mkdir(parents=True, exist_ok=True)
        work = Path(tempfile.mkdtemp(prefix="editeur-", dir=CACHE))
        path = work / f"{e['package']}.deb"
        size = int(info["size"]) if str(info.get("size", "")).isdigit() else 0
        progress(0 if size else None, tr("download", name=e["name"]))
        try:
            proc = subprocess.Popen(["curl", "--fail", "--location", "--silent", "--show-error", "--proto", "=https,file",
                                     "--connect-timeout", "15", "--speed-limit", "1024", "--speed-time", "120",
                                     "--retry", "3", "--max-filesize", "1073741824", "--output", str(path),
                                     info["source"]], stdin=subprocess.DEVNULL)
        except OSError:
            shutil.rmtree(work, ignore_errors=True)
            return 7
        # Avancement réel : octets reçus sur la taille annoncée par l'index
        # (0 à 50 %, apt fait le reste). Sans taille connue, aucun pourcentage.
        deadline, shown = time.monotonic() + 7200, -1
        while True:
            try:
                code = proc.wait(timeout=0.5)
                break
            except subprocess.TimeoutExpired:
                pass
            if time.monotonic() > deadline:
                proc.kill()
                proc.wait()
                code = -1
                break
            try:
                got = path.stat().st_size
            except OSError:
                got = 0
            pct = min(50, got * 50 // size) if size else None
            if pct != shown or not size:
                shown = pct
                progress(pct, tr("download", name=e["name"]) + " "
                         + tr("ed_mb", got=got // 1_000_000, total=max(1, size // 1_000_000) if size else "?"))
        if code != 0:
            shutil.rmtree(work, ignore_errors=True)
            return 7
        if sha256_file(path) != info["sha256"]:
            shutil.rmtree(work, ignore_errors=True)
            return 5
        try:
            fields = subprocess.run(["dpkg-deb", "-f", str(path), "Package", "Version"], capture_output=True,
                                    text=True, timeout=60).stdout
        except (OSError, subprocess.SubprocessError):
            fields = ""
        got = dict(l.split(": ", 1) for l in fields.splitlines() if ": " in l)
        if got.get("Package") != e["package"] or got.get("Version") != info["version"]:
            shutil.rmtree(work, ignore_errors=True)
            return 10
        return path

    def install(self, ref, progress, update=False):
        e = self.entry(ref)
        if e is None:
            return 2
        progress(None, tr("latest"))
        info = editeur_info(e, True)
        if not info:
            return 7
        progress(None, tr("ed_waiting"))
        if not confirm(e, info, update):
            return 9
        # Autorisation d'un administrateur avant de télécharger (#1451). Elle
        # laisse au relais un accord à usage unique pour ce logiciel et cette
        # empreinte (#1453) : un téléchargement de plus de 5 minutes ne la
        # redemande pas, et l'accord n'ouvre rien d'autre que ce paquet-là.
        cmd = admin([REPOS_TOOL, "grant", e["id"], info["sha256"]])
        if cmd is None:
            return 126
        progress(None, tr("ed_authorize"))
        code = run(cmd, 3600)[0]
        if code == DENIED:
            return DENIED
        if code:
            return code
        handed = False
        try:
            path = self.fetch_deb(e, info, progress)
            if isinstance(path, int):
                return path
            try:
                handed = True
                return self.install_deb(e, info, path, progress)
            finally:
                shutil.rmtree(path.parent, ignore_errors=True)
        finally:
            if not handed:
                # Annulé ou échoué avant l'installation : l'accord est retiré.
                revoke = admin([REPOS_TOOL, "revoke", e["id"]])
                if revoke:
                    run(revoke, 30)

    def install_deb(self, e, info, path, progress):
        """Installation en administrateur par winlux-store-repos, qui recopie
        le paquet hors de portée du compte et revérifie son empreinte avant apt."""
        return SOURCE_BY_NAME["apt"].watch(
            lambda w: admin([REPOS_TOOL, "install", e["id"], info["sha256"], str(path), f"APT::Status-Fd={w}"]),
            progress)

    def remove(self, ref, progress):
        e = self.entry(ref)
        if e is None:
            return 2
        code = SOURCE_BY_NAME["apt"].apt(["purge", "--autoremove", "--", e["package"]], progress)
        if code == 0:
            # Le paquet de l'éditeur a pu déclarer son dépôt et sa clé : partis aussi.
            cmd = admin([REPOS_TOOL, "clean", e["id"]])
            if cmd:
                run(cmd, 120)
        return code

    def update(self, refs, progress):
        code = 0
        for ref in refs:
            code = self.install(ref, progress, update=True) or code
        return code


class WindowsCatalog:
    """Fournisseur de catalogue Windows interchangeable.

    Chaque fichier JSON de store-sources.d déclare une source :
      {"id": "winlux", "name": "Catalogue Winlux", "format": "winlux",
       "url": "https://.../catalog.json"}   (ou "file": "/chemin/catalog.json")
    Formats livrés : « winlux » (docs/STORE.md) et « scoop » (archive .tar.gz
    d'un dépôt de manifestes Scoop). D'autres formats s'ajoutent en
    enregistrant un adaptateur dans FORMATS (octets -> fiches au format
    winlux), sans toucher au reste du Store.
    """
    FORMATS = {}

    def __init__(self, conf):
        self.id = re.sub(r"[^a-z0-9_-]", "", str(conf.get("id", "")).lower()) or "catalogue"
        self.name = conf.get("name", self.id)
        self.conf = conf

    def raw(self, force=False):
        if self.conf.get("file"):
            try:
                return Path(self.conf["file"]).read_bytes()
            except OSError:
                return None
        if self.conf.get("url"):
            return cached_fetch(self.conf["url"], f"windows-{self.id}.data", force=force)
        return None

    def entries(self, force=False):
        adapter = self.FORMATS.get(self.conf.get("format", "winlux"))
        if adapter is None:
            return []
        data = self.raw(force)
        if not data:
            return []
        # Les fiches converties sont gardées tant que le catalogue ne change pas.
        digest = hashlib.sha256(data).hexdigest()[:16]
        memo = CACHE / "remote" / f"windows-{self.id}.entries.json"
        cached = load_json(memo, None)
        if isinstance(cached, dict) and cached.get("digest") == digest:
            return cached.get("apps", [])
        try:
            apps = [a for a in adapter(data) if valid_windows_entry(a)]
        except (ValueError, TypeError, AttributeError, KeyError, OSError, EOFError, tarfile.TarError):
            return []
        if self.conf.get("category"):
            for a in apps:
                a["category"] = known_category(self.conf["category"])  # boutique de jeux : tout en Jeux
        memo.parent.mkdir(parents=True, exist_ok=True)
        atomic_write(memo, json.dumps({"digest": digest, "apps": apps}, ensure_ascii=False))
        return apps


INSTALLER_TYPES = ("exe", "msi", "zip", "portable")

def valid_windows_entry(a):
    """Une fiche sans empreinte SHA-256 (ou SHA-512) n'est jamais installée."""
    inst = a.get("installer") if isinstance(a, dict) else None
    if not (isinstance(inst, dict) and a.get("id") and a.get("name") and inst.get("url")):
        return False
    if inst.get("type", "exe") not in INSTALLER_TYPES:
        return False
    return bool(re.fullmatch(r"[0-9a-fA-F]{64}", inst.get("sha256", ""))
                or re.fullmatch(r"[0-9a-fA-F]{128}", inst.get("sha512", "")))

def winlux_format(data):
    """Format Winlux : {"apps": [{id, name, version, installer: {url, sha256}}...]}."""
    return json.loads(data).get("apps", [])

WindowsCatalog.FORMATS["winlux"] = winlux_format

WORDS = ((("browser", "navigateur", "web browser", "ftp", "ssh", "torrent", "messenger", "chat client",
           "email client", "remote desktop", "download manager"), "internet"),
         (("game", "emulator", "jeu ", "chess", "minecraft"), "jeux"),
         (("editor for code", "code editor", "ide", "developer", "programming", "git ", "git client",
           "compiler", "debugger", "database", "sql", "api ", "json", "regex", "hex editor"), "developpement"),
         (("screen reader", "magnifier", "on-screen keyboard", "accessib"), "accessibilite"),
         (("math", "astronom", "chemi", "physics", "statistic", "circuit", "gis "), "sciences"),
         (("learn", "typing tutor", "education", "flashcard", "vocabulary"), "education"),
         (("image", "photo", "paint", "drawing", "graphic", "3d", "cad ", "vector", "icon editor"), "graphisme"),
         (("video", "audio", "music", "media", "player", "recorder", "podcast", "stream"), "multimedia"),
         (("office", "pdf", "document", "spreadsheet", "note", "markdown", "ebook", "e-book",
           "text editor", "writer", "calendar", "mail", "email"), "bureautique"),
         (("partition", "disk usage", "system monitor", "process", "file manager", "terminal", "driver",
           "registry", "uninstall"), "systeme"))

def category_from_text(text):
    text = f" {text.lower()} "
    for words, cat in WORDS:
        if any(w in text for w in words):
            return cat
    return "utilitaires"

def scoop_format(data):
    """Dépôt Scoop (archive .tar.gz de manifestes JSON), applications
    graphiques 64 bits seulement : un fichier .zip, .msi ou .exe portable
    avec empreinte, et sans script PowerShell d'installation."""
    out = []
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:*") as tar:
        for count, member in enumerate(tar):
            if count > 20000:
                break
            if not (member.isfile() and member.name.endswith(".json") and "/bucket/" in member.name
                    and member.size < 512 * 1024):
                continue
            try:
                m = json.loads(tar.extractfile(member).read().decode("utf-8-sig"))
            except (ValueError, UnicodeError, AttributeError):
                continue
            entry = scoop_entry(Path(member.name).stem, m)
            if entry:
                out.append(entry)
    return out

def scoop_entry(app_id, m):
    if not isinstance(m, dict):
        return None
    arch = (m.get("architecture") or {}).get("64bit")
    if not isinstance(arch, dict):
        return None  # le runtime Winlux n'exécute que des programmes 64 bits

    def get(key):
        return arch.get(key, m.get(key))

    if any(get(k) for k in ("installer", "pre_install", "depends", "uninstaller")):
        return None  # scripts PowerShell non exécutés
    url, digest, shortcuts = get("url"), get("hash"), get("shortcuts")
    if isinstance(url, list):
        if len(url) != 1:
            return None
        url, digest = url[0], digest[0] if isinstance(digest, list) else digest
    if not (isinstance(url, str) and isinstance(digest, str) and isinstance(shortcuts, list) and shortcuts):
        return None
    kind, algo = digest.split(":", 1) if ":" in digest else ("sha256", digest)
    if kind not in ("sha256", "sha512"):
        return None
    name_part = url.split("#/")[-1].split("?")[0]
    ext = name_part.rsplit(".", 1)[-1].lower() if "." in name_part.rsplit("/", 1)[-1] else ""
    if get("innosetup"):
        return None  # installateurs Inno Setup 32 bits
    itype = {"zip": "zip", "msi": "msi", "exe": "portable"}.get(ext)
    if not itype:
        return None
    first = shortcuts[0] if isinstance(shortcuts[0], list) else []
    name = first[1] if len(first) > 1 and isinstance(first[1], str) else app_id
    license_ = m.get("license")
    if isinstance(license_, dict):
        license_ = license_.get("identifier", "")
    desc = str(m.get("description", ""))
    homepage = str(m.get("homepage", ""))
    parsed = urllib.parse.urlparse(homepage)
    publisher = parsed.hostname or ""
    if publisher in ("github.com", "gitlab.com", "codeberg.org", "sourceforge.net"):
        parts = [p for p in parsed.path.split("/") if p]
        publisher = parts[1] if publisher == "sourceforge.net" and len(parts) > 1 else (parts[0] if parts else publisher)
    return {
        "id": app_id, "name": name, "version": str(m.get("version", "")),
        "summary": desc[:160], "description": [desc] if desc else [],
        "category": category_from_text(f"{name} {desc}"),
        "publisher": publisher.removeprefix("www."), "license": str(license_ or ""),
        "homepage": homepage,
        "releases": [{"version": str(m.get("version", ""))}],
        "installer": {
            "url": url.split("#")[0], kind: algo.lower(), "type": itype,
            "file": Path(name_part).name or f"{app_id}.{ext}",
            "extract_dir": str(get("extract_dir") or ""),
            "shortcuts": [s[:3] for s in shortcuts if isinstance(s, list) and len(s) >= 2
                          and all(isinstance(x, str) for x in s[:3])][:8],
        },
    }

WindowsCatalog.FORMATS["scoop"] = scoop_format


def pe_is_64bit(path):
    """Vrai pour un exécutable PE32+ x86-64 (le seul que le runtime exécute)."""
    try:
        with open(path, "rb") as f:
            head = f.read(4096)
        off = int.from_bytes(head[0x3C:0x40], "little")
        return head[:2] == b"MZ" and head[off:off + 4] == b"PE\0\0" and head[off + 4:off + 6] == b"\x64\x86"
    except (OSError, ValueError):
        return False

def write_shortcut(path, target, args="", workdir=""):
    """Raccourci .lnk minimal (lu par l'Explorateur et winlux-applications)."""
    flags = 0x08 | 0x80 | (0x10 if workdir else 0) | (0x20 if args else 0)
    head = struct.pack("<I16sIIQQQIiIHHII", 0x4C,
                       bytes.fromhex("0114020000000000C000000000000046"),
                       flags, 0x20, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0)
    body = b""
    for s in (target, workdir, args):
        if s:
            raw = s.encode("utf-16-le")
            body += struct.pack("<H", len(raw) // 2) + raw
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(head + body)

def windows_path(path):
    drive_c = Path(os.environ.get("WINLUX_DRIVE_C", HOME))
    try:
        return "C:\\" + str(path.relative_to(drive_c)).replace("/", "\\")
    except ValueError:
        return "Z:" + str(path).replace("/", "\\")

DRIVE_C = Path(os.environ.get("WINLUX_DRIVE_C", HOME))
START_MENU = DRIVE_C / "AppData/Roaming/Microsoft/Windows/Start Menu/Programs"

def safe_name(name):
    return re.sub(r'[<>:"/\\|?*\x00-\x1f]', "_", name).strip(". ") or "Application"


class Windows(Source):
    name, label = "windows", "Windows"

    def providers(self):
        found, seen = [], set()
        for d in CONFIG_DIRS:
            for f in sorted(d.glob("*.json")) if d.is_dir() else []:
                conf = load_json(f, None)
                if isinstance(conf, dict) and conf.get("enabled", True):
                    found.append(WindowsCatalog(conf))
                    seen.add(found[-1].id)
        if VALIDES.is_file() and "valides" not in seen:
            found.append(WindowsCatalog({"id": "valides", "name": tr("win_tested_name"), "format": "winlux",
                                         "file": str(VALIDES)}))
            seen.add("valides")
        # Boutiques Windows choisies par l'utilisateur (winlux-store-catalogs,
        # docs/BOUTIQUES.md) : aucune n'est active sans ce choix.
        for conf in chosen_catalogs():
            if conf.get("kind") == "windows" and conf["id"] not in seen:
                found.append(WindowsCatalog(conf))
                seen.add(conf["id"])
        return found

    def available(self):
        return have("winlux") and any(p.entries() for p in self.providers())

    def apps(self, force=False):
        state = load_json(STATE, {}).get("windows", {})
        programs = None
        out = []
        for prov in self.providers():
            for a in prov.entries(force):
                ref = f"{prov.id}/{re.sub(r'[^A-Za-z0-9._-]', '_', a['id'])}"
                ver = (state.get(ref) or {}).get("version", "")
                latest = str(a.get("version", ""))
                # Installé hors de la Boutique (#2890) : le programme inscrit
                # dans « Applications installées » compte comme installé.
                # La version inscrite l'emporte sur celle que la Boutique
                # avait notée : l'application a pu être réinstallée ou mise à
                # jour sans elle depuis (#2999).
                registered = ""
                if programs is None:
                    programs = registered_programs()
                found = next((p for p in programs if program_matches(a["name"], p[1])), None)
                if found:
                    registered, ver = found[0], found[2] or ver or "?"
                app = App("windows", ref, a["name"], summary=a.get("summary", ""),
                          description=a.get("description") if isinstance(a.get("description"), list)
                          else [a.get("description", "")],
                          category=known_category(a["category"]) if a.get("category") else category_of(a.get("categories") or []),
                          publisher=a.get("publisher", ""), license=a.get("license", ""),
                          homepage=a.get("homepage", ""), icon=a.get("icon", ""),
                          screenshots=a.get("screenshots", [])[:6],
                          releases=[(r.get("version", ""), r.get("date", ""), r.get("notes", ""))
                                    for r in a.get("releases", []) if isinstance(r, dict)][:8],
                          version=ver, available=latest, size_kb=int(a.get("size_kb", 0) or 0),
                          state="u" if ver and latest and newer(latest, ver) else ("i" if ver else "a"),
                          featured=bool(a.get("featured")))
                app.installer, app.provider = a["installer"], prov.name
                app.registered = registered
                app.tested = prov.id == "valides"
                out.append(app)
        return out

    def install(self, ref, progress):
        app = next((a for a in self.apps() if a.ref == ref), None)
        if app is None:
            return 2
        inst = app.installer
        # Confirmation avant tout téléchargement, Annuler par défaut (#1517).
        progress(None, tr("ed_waiting"))
        notes = ("win_tested", "win_runtime") if getattr(app, "tested", False) else ("win_runtime",)
        if not confirm({"name": app.name, "publisher": app.publisher or app.provider, "licence": ""},
                       {"version": app.available or "?", "source": inst["url"], "sha256": inst.get("sha256", ""),
                        "sha512": inst.get("sha512", ""), "size": inst.get("size", "")},
                       update=bool(app.version), notes=notes):
            return 9
        progress(5, tr("download", name=app.name))
        data = fetch(inst["url"], 600, 4 << 30)
        if inst.get("sha512"):
            ok = data is not None and hashlib.sha512(data).hexdigest() == inst["sha512"].lower()
        else:
            ok = data is not None and hashlib.sha256(data).hexdigest() == inst.get("sha256", "").lower()
        if not ok:
            progress(0, tr("sha"))
            return 5 if data is not None else 7
        kind = inst.get("type", "exe")
        ext = {"msi": ".msi", "zip": ".zip"}.get(kind, ".exe")
        if kind == "exe" and inst["url"].lower().endswith(".msi"):
            kind, ext = "msi", ".msi"
        path = CACHE / "installers" / f"{ref.replace('/', '_')}{ext}"
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
        state = load_json(STATE, {})
        old = state.get("windows", {}).get(ref)
        if old and old.get("files"):
            remove_files(old)  # mise à jour d'une application portable
        entry = {"version": app.available, "name": app.name}
        if kind in ("zip", "portable"):
            code = install_portable(app, path, kind, entry, progress)
        else:
            before = install_traces()
            args = [str(x) for x in inst.get("args", [])]
            code = install_windows_file(path, progress, args, entry)
            # Seulement un installateur à interface : c'est l'utilisateur qui
            # l'a fermé ; une installation silencieuse (/S…) n'a rien à annuler.
            if code == 0 and path.suffix.lower() != ".msi" and not silent_flag(args):
                # Code 0 ne suffit pas : SumatraPDF fermé par la croix rend 0
                # sans rien installer (#152). Il faut une clé Uninstall ou un
                # raccourci nouveaux, ou le programme inscrit sous son nom.
                keys, links = install_traces()
                found = next((p for p in registered_programs() if program_matches(app.name, p[1])), None)
                if found:
                    entry["registered"] = found[0]
                elif not app.version and not (keys - before[0]) and not (links - before[1]):
                    progress(0, tr("nothing_installed"))
                    return NOTHING_INSTALLED
        if code == 0:
            state = load_json(STATE, {})
            state.setdefault("windows", {})[ref] = entry
            save_state(state)
        return code

    def remove(self, ref, progress):
        state = load_json(STATE, {})
        entry = state.get("windows", {}).get(ref)
        uninstaller = (entry or {}).get("uninstaller")
        if entry is None or not (entry.get("msi") or entry.get("files")
                                 or (uninstaller and Path(uninstaller).is_file())):
            # Installé hors de la Boutique (#2890), ou par un installateur
            # .exe dont la Boutique n'a noté aucun désinstalleur (#153) : son
            # propre désinstalleur inscrit au registre, par le runtime, comme
            # dans « Applications installées ». Avant, l'entrée était oubliée
            # sans rien lancer, et « désinstallé » s'affichait.
            app = next((a for a in self.apps() if a.ref == ref), None)
            key = getattr(app, "registered", "") if app is not None else ""
            key = key or (entry or {}).get("registered", "")
            if not key:
                if entry is None:
                    return 2
                state["windows"].pop(ref, None)
                save_state(state)
                return 0
            code = run(["winlux", "--setup", "--remove", key], 1800)[0]
            if code == 0:
                if entry is not None:
                    state = load_json(STATE, {})
                    state.get("windows", {}).pop(ref, None)
                    save_state(state)
                if have("winlux-applications"):
                    run(["winlux-applications", "refresh"], 120)
            return code
        if entry.get("msi"):
            code = run(["winlux", "--msiexec", "/x", entry["msi"], "/qn"], 1800)[0]
            if code not in (0, 1605 & 0xFF):
                return code
        elif entry.get("files"):
            remove_files(entry)
        else:
            uninstaller = entry.get("uninstaller")
            if uninstaller and Path(uninstaller).is_file():
                code = run(["winlux", uninstaller], 1800)[0]
                if code != 0:
                    return code
        state["windows"].pop(ref, None)
        save_state(state)
        if have("winlux-applications"):
            run(["winlux-applications", "refresh"], 120)
        return 0

    def update(self, refs, progress):
        return max((self.install(r, progress) for r in refs), default=0)

    def update_all(self, progress):
        apps = [a.ref for a in self.apps() if a.state == "u"]
        return self.update(apps, progress) if apps else 0


def version_parts(text):
    return tuple(int(n) for n in re.findall(r"\d+", text or ""))


def newer(candidate, installed):
    """Vrai si `candidate` est plus récente que `installed` (#2890) : jamais
    de « mise à jour » vers une version plus ancienne. Versions illisibles :
    seule une différence compte, comme avant."""
    a, b = version_parts(candidate), version_parts(installed)
    if not a or not b:
        return candidate != installed and installed != "?"
    return a > b


def registered_programs():
    """Programmes inscrits dans le registre de Windows (clés Uninstall), lus
    par le runtime comme pour « Applications installées » :
    [(clé, nom, version, éditeur)]."""
    if not have("winlux"):
        return []
    code, out = run(["winlux", "--setup", "--programs"], 30)
    programs = []
    for line in out.splitlines() if code == 0 else []:
        if line.startswith("app="):
            parts = line[4:].split("\t")
            if len(parts) >= 4 and parts[0] and parts[1]:
                programs.append(tuple(parts[:4]))
    return programs


def program_matches(name, display):
    """« Notepad++ (64-bit x64) », « 7-Zip 24.09 (x64) » : le nom affiché du
    programme inscrit commence par le nom du catalogue, suivi de rien ou d'un
    séparateur (pas « VLCPlus » pour « VLC »)."""
    name, display = name.casefold().strip(), display.casefold().strip()
    if not name or not display.startswith(name):
        return False
    rest = display[len(name):]
    return not rest or not rest[0].isalnum()


def remove_files(entry):
    for f in entry.get("shortcuts", []):
        try:
            Path(f).unlink()
        except OSError:
            pass
    target = entry.get("files")
    if target and Path(target).is_dir() and DRIVE_C in Path(target).parents:
        shutil.rmtree(target, ignore_errors=True)

def install_portable(app, path, kind, entry, progress):
    """Application portable (.zip ou .exe) : C:\\Program Files\\<nom> et
    raccourcis du menu Démarrer, sans exécuter d'installateur."""
    inst = app.installer
    dest = DRIVE_C / "Program Files" / safe_name(app.name)
    tmp = dest.with_name(dest.name + ".winlux-tmp")
    shutil.rmtree(tmp, ignore_errors=True)
    tmp.mkdir(parents=True)
    progress(40, tr("installing", name=app.name))
    try:
        if kind == "zip":
            with zipfile.ZipFile(path) as z:
                total = 0
                for info in z.infolist():
                    total += info.file_size
                    target = (tmp / info.filename).resolve()
                    if total > 8 << 30 or tmp.resolve() not in target.parents and target != tmp.resolve():
                        raise ValueError("archive refusée")
                z.extractall(tmp)
            sub = inst.get("extract_dir", "").strip("/\\")
            root = tmp / sub.replace("\\", "/") if sub else tmp
            if not root.is_dir():
                raise ValueError("dossier extract_dir absent")
        else:
            root = tmp
            shutil.copy2(path, tmp / safe_name(inst.get("file") or f"{app.ref.split('/')[-1]}.exe"))
        shortcuts = inst.get("shortcuts") or []
        exes = [root / s[0].replace("\\", "/") for s in shortcuts]
        if exes and not any(pe_is_64bit(e) for e in exes):
            progress(0, tr("win32"))
            return 8
        shutil.rmtree(dest, ignore_errors=True)
        root.rename(dest)
    except (OSError, ValueError, zipfile.BadZipFile) as e:
        progress(0, tr("install_failed", error=e))
        return 1
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    links = []
    for s in inst.get("shortcuts") or []:
        exe = dest / s[0].replace("\\", "/")
        if not exe.is_file():
            continue
        link = START_MENU / f"{safe_name(s[1])}.lnk"
        write_shortcut(link, windows_path(exe), s[2] if len(s) > 2 else "", windows_path(exe.parent))
        links.append(str(link))
    entry.update({"files": str(dest), "shortcuts": links})
    if have("winlux-applications"):
        run(["winlux-applications", "refresh"], 120)
    return 0

# Installation refusée par l'utilisateur (ERROR_INSTALL_USEREXIT), et ce
# même code vu à travers un code de sortie sur 8 bits.
LICENCE_REFUSED = 1602
# Installateur fermé sans rien installer (#152) : code 0, mais ni clé
# Uninstall ni raccourci nouveaux.
NOTHING_INSTALLED = 12


def install_traces():
    """Ce qu'une installation laisse : clés Uninstall du registre et
    raccourcis .lnk du menu Démarrer et du Bureau (compte et commun)."""
    keys = {program[0] for program in registered_programs()}
    links = set()
    for folder in (START_MENU, DRIVE_C / "ProgramData/Microsoft/Windows/Start Menu/Programs",
                   DRIVE_C / "Desktop", DRIVE_C / "Bureau"):
        try:
            links |= {str(path) for path in folder.rglob("*.lnk")}
        except OSError:
            pass
    return keys, links


def silent_flag(args):
    """Option sans interface (`/S`, `/SILENT`, `/VERYSILENT`, `/quiet`,
    `/passive`, `/q…`) : comme sous Windows, la passer vaut acceptation du
    contrat ; même règle que le runtime (setup/license.rs)."""
    for a in args:
        o = a.lower()
        if o.startswith("--"):  # --silent (Squirrel, #1633)
            o = "-" + o[2:]
        if o[:1] in ("/", "-"):
            o = o[1:]
            if o in ("s", "silent", "verysilent", "quiet", "passive") or o.startswith("q"):
                return True
    return False


def accept_licence(path, progress):
    """Contrat de licence du paquet présenté avant une installation sans
    interface (#2129) : la page « Contrat de licence » de l'assistant
    (`winlux-setup-wizard --contrat-seulement`, « Je n'accepte pas » coché
    au départ) rend 0 si le paquet n'a pas de contrat ou si la personne
    l'accepte. Refus, fenêtre fermée ou page impossible à ouvrir : rien
    n'est installé."""
    wizard = os.environ.get("WINLUX_SETUP_WIZARD") or "winlux-setup-wizard"
    env = dict(os.environ)
    runtime = shutil.which("winlux")
    if runtime:
        env["WINLUX_BIN"] = runtime
    progress(None, tr("licence_waiting", name=path.name))
    try:
        code = subprocess.run([wizard, str(path), "--contrat-seulement"], env=env,
                              stdin=subprocess.DEVNULL, timeout=3600).returncode
    except (OSError, subprocess.SubprocessError):
        code = LICENCE_REFUSED
    return code == 0


def install_windows_file(path, progress, args=(), entry=None):
    """Lance un installateur .exe, ou le msiexec intégré au runtime pour un .msi."""
    msi = path.suffix.lower() == ".msi"
    if msi:
        cmd = ["winlux", "--msiexec", "/i", str(path), "/qn", *args]
    else:
        cmd = ["winlux", str(path), *args]
    # Sans interface, l'installateur ne montre pas son contrat : la Boutique
    # le fait accepter d'abord. Avec interface, le runtime le présente lui-même.
    if silent_flag(cmd[2:]) and not accept_licence(path, progress):
        return LICENCE_REFUSED
    progress(15, tr("runtime", name=path.name))
    with open(STORE_RUN / "store.log", "ab") as log:
        try:
            code = subprocess.run(cmd, cwd=str(path.parent), stdout=log, stderr=log,
                                  stdin=subprocess.DEVNULL).returncode
        except OSError:
            code = 127
    if code == LICENCE_REFUSED % 256:
        code = LICENCE_REFUSED  # refus devant la page du contrat ouverte par le runtime
    if code == 0 and msi and entry is not None:
        info = run(["winlux", "--msiexec", "--info", str(path)], 60)
        product = info[1].split("\t")[0].strip() if info[0] == 0 and info[1] else ""
        if product.startswith("{"):
            entry["msi"] = product
    if have("winlux-applications"):
        run(["winlux-applications", "refresh"], 120)
    return code


FLATPAK = Flatpak()
SOURCES = [Apt(), Editeur(), FLATPAK, Snap(), AppImage(), Windows()]
SOURCE_BY_NAME = {s.name: s for s in SOURCES}
PRIORITY = {"apt": 0, "editeur": 0.5, "flatpak": 1, "snap": 2, "appimage": 3, "windows": 4}

# ---------------------------------------------------------------------------
# Index de la bibliothèque
# ---------------------------------------------------------------------------

def norm(name):
    return re.sub(r"[^a-z0-9]", "", name.lower())

def merge(apps):
    """Une entrée par logiciel : l'ID AppStream ou le nom rapprochent les
    sources ; la source installée, sinon la plus intégrée (apt), est choisie."""
    groups = {}
    for a in apps:
        key = a.appstream_id or norm(a.name)
        alias = norm(a.name)
        group = groups.get(key) or groups.get(alias)
        if group is None:
            group = []
        group.append(a)
        groups[key] = groups[alias] = group
    unique, seen = [], set()
    for group in groups.values():
        if id(group) in seen:
            continue
        seen.add(id(group))
        group.sort(key=lambda a: (a.state == "a", PRIORITY.get(a.source, 9)))
        main = group[0]
        main.alternatives = [a.key for a in group[1:]]
        main.featured = any(a.featured for a in group)
        main.rank = min(a.rank for a in group)
        if not main.icon:
            main.icon = next((a.icon for a in group if a.icon), "")
        unique.append(main)
    return unique

def badge(app):
    if app.source == "windows":
        return getattr(app, "provider", "Windows")
    return SOURCE_BY_NAME[app.source].label

def collect(force=False, only_local=False):
    sources = [s for s in SOURCES if (not only_local or s.name in ("apt", "flatpak")) and s.available()]
    SOURCE_BY_NAME["apt"].local_only = only_local
    apps = []
    for s in sources:
        try:
            apps += s.apps(force)
        except Exception as exc:  # une source défaillante ne bloque pas les autres
            with open(STORE_RUN / "store.log", "a") as log:
                log.write(f"source {s.name}: {exc}\n")
    return sources, merge(apps)

def local_icon(app, download):
    icon = app.icon
    if icon.startswith("/"):
        return icon if icon.lower().endswith(".png") and os.path.exists(icon) else ""
    if icon.startswith("http"):
        digest = hashlib.sha256(icon.encode()).hexdigest()[:24]
        path = CACHE / "icons" / f"{digest}.png"
        if path.exists():
            return str(path)
        return media(icon, "icons") if download else ""
    return ""

def write_index(sources, apps, refreshing, download=False):
    apps.sort(key=lambda a: (not a.featured, a.state == "a", not a.icon, a.name.lower()))
    apps = apps[:MAX_INDEX]
    if download:
        todo = [a for a in apps if a.icon.startswith("http")][:400]
        lock = threading.Lock()
        def worker():
            while True:
                with lock:
                    if not todo:
                        return
                    a = todo.pop(0)
                local_icon(a, True)
        threads = [threading.Thread(target=worker) for _ in range(8)]
        for t in threads:
            t.start()
        for t in threads:
            t.join()
    apt = SOURCE_BY_NAME["apt"]
    lines = [f"sources={','.join(s.name for s in sources)}", f"refreshing={int(refreshing)}",
             f"updated={int(time.time())}",
             f"updates={sum(1 for a in apps if a.state == 'u')}",
             f"system_updates={getattr(apt, 'system_updates', 0)}"]
    for a in sorted(apps, key=lambda a: (0 if a.featured else a.rank, a.state == "a" and not local_icon(a, False),
                                         a.name.lower())):
        lines.append("app=" + "|".join(field(v, 160) for v in (
            a.key, a.category, a.name, a.summary, a.publisher, a.state, a.version, a.available,
            a.size_kb, local_icon(a, False), badge(a), int(a.featured), ",".join(a.alternatives))))
    apps_dir = DATA / "applications"
    for desktop in sorted(apps_dir.glob("winlux-pe-*.desktop")) if apps_dir.is_dir() else []:
        text = desktop.read_text(errors="replace")
        name = re.search(r"^Name=(.*)$", text, re.M)
        exe = re.search(r"^X-Winlux-Executable=(.*)$", text, re.M)
        if name:
            lines.append(f"win={field(name.group(1))}|{field(exe.group(1) if exe else '')}")
    atomic_write(STORE_RUN / "store.txt", "\n".join(lines) + "\n")
    atomic_write(CACHE / "index.json", json.dumps([a.__dict__ for a in apps], default=str))

def refresh(force=False):
    lock = STORE_RUN / "store-refresh.lock"
    try:
        lock.mkdir(parents=True)
    except FileExistsError:
        if time.time() - lock.stat().st_mtime < 900:
            return 0
    try:
        try:
            FLATPAK.user_remotes()
        except Exception:
            pass
        # 1. Sources locales tout de suite, 2. tout (réseau, vignettes) ensuite.
        sources, apps = collect(False, only_local=True)
        write_index(sources, apps, True)
        sources, apps = collect(force)
        write_index(sources, apps, True, download=True)
        write_index(sources, apps, False)
    finally:
        lock.rmdir()
    return 0

# ---------------------------------------------------------------------------
# Fiche détaillée et opérations
# ---------------------------------------------------------------------------

def find(key):
    """Logiciel d'après sa clé : depuis l'index en cache (rapide), sinon en
    interrogeant la source."""
    source, _, ref = key.partition(":")
    src = SOURCE_BY_NAME.get(source)
    if src is None or not ref:
        return None, None
    for entry in load_json(CACHE / "index.json", []):
        if entry.get("source") == source and entry.get("ref") == ref:
            app = App(source, ref, entry.get("name", ref))
            app.__dict__.update(entry)
            return src, app
    if not src.available():
        return None, None
    return src, next((a for a in src.apps() if a.ref == ref), None)

def details(key):
    src, app = find(key)
    if app is None:
        atomic_write(STORE_RUN / "store-detail.txt", f"key={field(key)}\nerror=1\n")
        return 2
    app = src.details(app)
    index = {a.get("source") + ":" + a.get("ref"): a for a in load_json(CACHE / "index.json", [])}
    alts = index.get(key, {}).get("alternatives", [])
    lines = [f"key={field(app.key)}", f"name={field(app.name)}", f"summary={field(app.summary)}",
             f"publisher={field(app.publisher)}", f"license={field(app.license)}",
             f"version={field(app.version)}", f"available={field(app.available)}",
             f"size_kb={int(app.size_kb or 0)}", f"homepage={field(app.homepage)}",
             f"source={field(badge(app))}", f"state={app.state}", f"category={app.category}",
             f"icon={local_icon(app, True)}"]
    # Description facultative (docs/STORE.md) : absente ou vide, le résumé
    # la remplace plutôt qu'une section « Description » vide (#2892).
    paras = [p for p in app.description if isinstance(p, str) and p.strip()] or (
        [app.summary] if app.summary else [])
    for p in paras[:14]:
        lines.append(f"desc={field(p, 700)}")
    lines += [f"release={field(v, 40)}|{field(d, 20)}|{field(t, 300)}" for v, d, t in app.releases[:6]]
    for alt in alts:
        s = SOURCE_BY_NAME.get(alt.split(":", 1)[0])
        lines.append(f"alt={field(alt)}|{s.label if s else alt}")
    # Fiche affichée tout de suite ; les captures (réseau) suivent.
    atomic_write(STORE_RUN / "store-detail.txt", "\n".join(lines + ["partial=1"]) + "\n")
    urls = app.screenshots or (src.more_screenshots(app) if hasattr(src, "more_screenshots") else [])
    shots = [m for m in (media(u, "shots") for u in urls[:5]) if m]
    atomic_write(STORE_RUN / "store-detail.txt", "\n".join(lines + [f"shot={s}" for s in shots]) + "\n")
    return 0

class Progress:
    def __init__(self, op, target, hook=None):
        self.op, self.target, self.hook = op, target, hook

    def __call__(self, percent, message, state="running"):
        # percent None : étape sans avancement mesurable (attente d'une
        # autorisation, recherche) ; la boutique n'affiche alors aucun
        # pourcentage plutôt qu'un chiffre figé (#1455).
        shown = "" if percent is None else max(0, min(100, int(percent)))
        atomic_write(STORE_RUN / "store-progress.txt",
                     f"op={self.op}\ntarget={field(self.target)}\nstate={state}\n"
                     f"percent={shown}\nmessage={field(message, 200)}\n")
        if self.hook:
            self.hook(0 if percent is None else shown)

# Paquet nécessaire au système : rien n'est retiré, la Boutique dit pourquoi (#2234).
SYSTEM_PART = 11

MESSAGES = {126: "admin", 7: "offline", 8: "win32", 5: "sha", 9: "ed_cancelled", 10: "ed_mismatch",
            LICENCE_REFUSED: "licence_refused", NOTHING_INSTALLED: "nothing_installed",
            1223 % 256: "denied"}

def apt_candidate(name):
    """Le paquet existe dans les dépôts APT configurés (version candidate)."""
    if not re.fullmatch(r"[a-z0-9][a-z0-9+.-]+", name) or not shutil.which("apt-cache"):
        return False
    try:
        # LC_ALL=C : sous la session en français, apt écrit « Candidat : ».
        out = subprocess.run(["apt-cache", "policy", name], capture_output=True, text=True, timeout=30,
                             env={**os.environ, "LC_ALL": "C"}).stdout
    except (OSError, subprocess.SubprocessError):
        return False
    return any(line.strip().startswith("Candidate:") and "(none)" not in line for line in out.splitlines())


def store_lock_stale(lock):
    """Le verrou d'installation appartient à un Store qui n'existe plus (#1038).

    Un Store arrêté par SIGTERM ou SIGKILL (session fermée, `timeout`) ne
    passe pas par son `finally` : sans ce contrôle, toute installation suivante
    répondait « déjà en cours » jusqu'au redémarrage."""
    try:
        pid = int((lock / "pid").read_text().split()[0])
    except (OSError, ValueError, IndexError):
        # Verrou sans propriétaire (ancien format, ou pid pas encore écrit) :
        # périmé seulement s'il n'est plus tout jeune.
        try:
            return time.time() - lock.stat().st_mtime > 30
        except OSError:
            return False
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return True
    except PermissionError:
        pass  # vivant, à un autre compte
    try:
        # PID repris par un autre programme depuis.
        return b"winlux-store" not in Path(f"/proc/{pid}/cmdline").read_bytes()
    except OSError:
        return False


def store_lock_held(lock=None):
    lock = lock or RUN / "store.lock"
    return lock.exists() and not store_lock_stale(lock)


def take_store_lock(lock):
    """Prend le verrou d'installation, en reprenant un verrou périmé."""
    for attempt in range(2):
        try:
            lock.mkdir(parents=True)
        except FileExistsError:
            if attempt or not store_lock_stale(lock):
                return False
            shutil.rmtree(lock, ignore_errors=True)
            continue
        try:
            (lock / "pid").write_text(f"{os.getpid()}\n")
        except OSError:
            pass
        return True
    return False


def operate(action, target, hook=None, reindex=True, known=""):
    progress = Progress(action, target, hook)
    lock = RUN / "store.lock"
    if not take_store_lock(lock):
        progress(0, tr("busy"), "error")
        return 1
    try:
        progress(0, tr("preparing"))
        if action == "install-file":
            code = install_file(target, progress)
            name = os.path.basename(target.replace("\\", "/"))
        elif action == "update-all":
            code, name = 0, tr("all_software")
            for s in SOURCES:
                if s.available():
                    code = s.update_all(progress) or code
        else:
            src, app = find(target)
            if app is None and not known and action == "install" and target.startswith("apt:") and apt_candidate(target[4:]):
                # Composant demandé par un outil Winlux (police d'emojis, moteur
                # de reconnaissance de texte) : un paquet Ubuntu réel hors du
                # catalogue s'installe comme les autres. Avant : « Logiciel
                # inconnu », et Win+. ou Win+Maj+T ne pouvaient rien télécharger.
                known = target[4:]
            if app is None and known and action == "install":
                # Paquet hors de l'index (logiciels courants de Bienvenue) : la
                # source l'installe directement d'après sa référence.
                src = SOURCE_BY_NAME.get(target.partition(":")[0])
                app = App(src.name, target.partition(":")[2], known) if src else None
            if app is None:
                progress(0, tr("unknown", target=target), "error")
                return 2
            name = app.name
            fn = {"install": src.install, "remove": src.remove}.get(action)
            code = fn(app.ref, progress) if fn else src.update([app.ref], progress)
        done = {"install": "installed", "remove": "removed", "update": "updated",
                "update-all": "all_updated", "install-file": "installed"}.get(action)
        # Index à jour avant l'état final : la Boutique le relit dès « done »
        # et affichait encore « Obtenir » pour le logiciel tout juste installé.
        if reindex:
            try:
                sources, apps = collect(False)
                write_index(sources, apps, False)
                reindex = False
            except Exception:
                pass
        if code == 0:
            progress(100, tr(done, name=name) if done else name, "done")
        elif code == SYSTEM_PART and action == "remove" and getattr(src, "blocker", ""):
            progress(0, tr("system_part", name=name, blocker=src.blocker), "error")
        elif code in MESSAGES:
            progress(0, tr(MESSAGES[code]), "error")
        elif not network_up():
            # apt, flatpak ou un installateur sans réseau : le dire simplement.
            progress(0, tr("offline"), "error")
        else:
            progress(0, tr("failed", code=code, log=STORE_RUN / "store.log"), "error")
        return code
    finally:
        shutil.rmtree(lock, ignore_errors=True)
        try:
            if reindex:
                sources, apps = collect(False)
                write_index(sources, apps, False)
        except Exception:
            pass

def linux_path(path):
    if re.match(r"^[A-Za-z]:", path):
        letter, rest = path[0].upper(), path[2:].replace("\\", "/").lstrip("/")
        base = "/" if letter == "Z" else os.environ.get("WINLUX_DRIVE_C", str(HOME))
        return Path(base) / rest
    return Path(path)

def install_file(target, progress):
    path = linux_path(target)
    if not path.is_file():
        progress(0, tr("not_found", path=path), "error")
        return 2
    ext = path.suffix.lower()
    if ext in (".exe", ".msi"):
        return install_windows_file(path, progress)
    if ext == ".deb":
        return SOURCE_BY_NAME["apt"].apt(["install", "--", str(path)], progress)
    if ext == ".appimage":
        dest = HOME / "Applications" / path.name
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(path, dest)
        dest.chmod(0o755)
        return 0
    if ext == ".flatpakref" and have("flatpak"):
        return SOURCE_BY_NAME["flatpak"].flatpak(["install", "--from", str(path)], progress)
    return 6

# ---------------------------------------------------------------------------
# Logiciels courants (appli Bienvenue) : installation groupée avec reprise
# ---------------------------------------------------------------------------

# Identifiant Bienvenue -> clés candidates, dans l'ordre de préférence. Un
# logiciel sans aucune clé utilisable sur la machine n'est pas proposé.
# Aucun produit Microsoft ici (règle Winlux).
STARTER = [
    ("firefox", ["apt:firefox", "flatpak:org.mozilla.firefox", "apt:firefox-esr"]),
    ("libreoffice", ["apt:libreoffice", "flatpak:org.libreoffice.LibreOffice"]),
    ("vlc", ["apt:vlc", "flatpak:org.videolan.VLC"]),
    ("thunderbird", ["apt:thunderbird", "flatpak:org.mozilla.Thunderbird"]),
    ("gimp", ["apt:gimp", "flatpak:org.gimp.GIMP"]),
    ("7zip", ["apt:7zip", "apt:p7zip-full"]),
    ("keepassxc", ["apt:keepassxc", "flatpak:org.keepassxc.KeePassXC"]),
    ("geany", ["apt:geany", "flatpak:org.geany.Geany"]),
    ("obs", ["apt:obs-studio", "flatpak:com.obsproject.Studio"]),
    ("notepadpp", ["windows:scoop-extras/notepadplusplus"]),
]
STARTER_IDS = [ident for ident, _ in STARTER]
STARTER_NAMES = {"firefox": "Firefox", "libreoffice": "LibreOffice", "vlc": "VLC", "thunderbird": "Thunderbird",
                 "gimp": "GIMP", "7zip": "7-Zip", "keepassxc": "KeePassXC", "geany": "Geany",
                 "obs": "OBS Studio", "notepadpp": "Notepad++"}
STARTER_QUEUE = DATA / "winlux/starter-queue.txt"


def starter_resolve():
    """Clé retenue et état (i installé, a disponible) de chaque logiciel."""
    apt, fp, win = SOURCE_BY_NAME["apt"], SOURCE_BY_NAME["flatpak"], SOURCE_BY_NAME["windows"]
    apt_ok = apt.available()
    # Système neuf : l'image est livrée sans listes apt (prepare-apt-base.py).
    # Sans elles, l'appli Bienvenue n'offrait aucun logiciel courant, même en
    # ligne (« Aucun logiciel disponible ») : les mettre à jour d'abord.
    if apt_ok and not any(Path(ROOT + "/var/lib/apt/lists").glob("*_Packages*")):
        apt.refresh_lists()
    apt_inst = apt.installed() if apt_ok else {}
    pkgs = [k[4:] for _, keys in STARTER for k in keys if k.startswith("apt:")]
    cands = apt.candidates([p for p in pkgs if p not in apt_inst]) if apt_ok else {}
    fp_ok = have("flatpak") and fp.available()
    fp_inst = fp.installed() if fp_ok else {}
    remotes = fp.remotes() if fp_ok else []
    win_state = load_json(STATE, {}).get("windows", {})
    win_refs = None

    def installed(key):
        source, _, ref = key.partition(":")
        return (source == "apt" and ref in apt_inst or source == "flatpak" and ref in fp_inst
                or source == "windows" and bool((win_state.get(ref) or {}).get("version")))

    def available(key):
        nonlocal win_refs
        source, _, ref = key.partition(":")
        if source == "apt":
            # Paquet de transition vers Snap (firefox d'Ubuntu) : inutile sans snapd.
            cand = cands.get(ref, "")
            return bool(cand) and ("snap" not in cand or have("snap"))
        if source == "flatpak" and fp_ok:
            return any(run(["flatpak", "remote-info", "--cached", remote, ref], 20)[0] == 0
                       for remote in remotes)
        if source == "windows":
            if win_refs is None:
                try:
                    win_refs = {a.ref for a in win.apps()} if win.available() else set()
                except Exception:
                    win_refs = set()
            return ref in win_refs
        return False

    icons = {}
    for entry in load_json(CACHE / "index.json", []):
        icon = entry.get("icon", "")
        if icon.startswith("/") and icon.lower().endswith(".png") and os.path.exists(icon):
            icons[f"{entry.get('source')}:{entry.get('ref')}"] = icon
    result = {}
    for ident, keys in STARTER:
        key = next((k for k in keys if installed(k)), None)
        state = "i"
        if key is None:
            key, state = next((k for k in keys if available(k)), None), "a"
        if key:
            result[ident] = (key, state, icons.get(key, ""))
    return result


def starter_queue():
    try:
        return [l.strip() for l in STARTER_QUEUE.read_text().splitlines() if l.strip() in STARTER_IDS]
    except OSError:
        return []


def starter_save_queue(queue):
    if queue:
        atomic_write(STARTER_QUEUE, "\n".join(queue) + "\n")
    elif STARTER_QUEUE.exists():
        STARTER_QUEUE.unlink()


def starter_failed():
    try:
        return set((RUN / "starter-failed.txt").read_text().split())
    except OSError:
        return set()


def starter_worker_alive():
    try:
        pid = int((RUN / "starter.lock" / "pid").read_text())
        return pid == os.getpid() or os.path.exists(f"/proc/{pid}")
    except (OSError, ValueError):
        return False


def starter_write(resolved, current="", percent=0):
    """État relu par l'appli Bienvenue (Z:\\run\\winlux\\starter.txt) :
    app=<id>|<i installé, a disponible, w en attente, r en cours, f échec>|<%>|<icône>|<source>."""
    queue, failed = starter_queue(), starter_failed()
    lines = [f"busy={int(bool(current) or bool(queue) and starter_worker_alive())}"]
    for ident in STARTER_IDS:
        if ident not in resolved:
            continue
        key, state, icon = resolved[ident]
        pct = 100 if state == "i" else 0
        if state != "i":
            if ident == current:
                state, pct = "r", percent
            elif ident in queue:
                state = "w"
            elif ident in failed:
                state = "f"
        source = SOURCE_BY_NAME[key.split(":", 1)[0]].label
        lines.append(f"app={ident}|{state}|{pct}|{field(icon, 250)}|{source}")
    atomic_write(RUN / "starter.txt", "\n".join(lines) + "\n")


def starter_run():
    """Installe la file d'attente une application à la fois. La file vit dans
    le dossier de l'utilisateur : fermée ou interrompue (fin de session), elle
    reprend à la session suivante (« starter --resume »)."""
    lock = RUN / "starter.lock"
    while True:
        try:
            lock.mkdir(parents=True)
        except FileExistsError:
            if starter_worker_alive():
                return 0  # un autre processus traite déjà la file
            shutil.rmtree(lock, ignore_errors=True)
            continue
        (lock / "pid").write_text(str(os.getpid()))
        installed_any = False
        try:
            resolved = starter_resolve()
            starter_write(resolved)
            while True:
                queue = starter_queue()
                if not queue:
                    break
                ident = queue[0]
                entry = resolved.get(ident)
                if entry and entry[1] != "i":
                    # Le Store installe déjà autre chose : on attend son tour.
                    waited = 0
                    while store_lock_held() and waited < 3600:
                        time.sleep(3)
                        waited += 3
                    starter_write(resolved, ident, 0)
                    code = operate("install", entry[0], hook=lambda pct, i=ident: starter_write(resolved, i, pct),
                                   reindex=False, known=STARTER_NAMES.get(ident, ident))
                    failed = starter_failed()
                    if code == 0:
                        failed.discard(ident)
                        installed_any = True
                    else:
                        failed.add(ident)
                    atomic_write(RUN / "starter-failed.txt", " ".join(sorted(failed)) + "\n")
                starter_save_queue([i for i in starter_queue() if i != ident])
                resolved = starter_resolve()
                starter_write(resolved)
        finally:
            shutil.rmtree(lock, ignore_errors=True)
        # Une demande arrivée pendant la libération du verrou est reprise.
        if not starter_queue():
            break
    starter_write(starter_resolve())
    if installed_any:
        try:
            sources, apps = collect(False)
            write_index(sources, apps, False)
        except Exception:
            pass
    return 0


def starter(args):
    if args == ["--list"]:
        if not starter_worker_alive():
            starter_write(starter_resolve())
        return 0
    if args != ["--resume"]:
        queue = starter_queue()
        queue += [i for i in args if i in STARTER_IDS and i not in queue]
        starter_save_queue(queue)
        failed = starter_failed() - set(args)
        atomic_write(RUN / "starter-failed.txt", " ".join(sorted(failed)) + "\n")
    if not starter_queue():
        return 0
    return starter_run()

def main(argv):
    try:
        RUN.mkdir(parents=True, exist_ok=True)
    except OSError:
        pass
    STORE_RUN.mkdir(parents=True, exist_ok=True)
    action = argv[1] if len(argv) > 1 else "refresh"
    target = argv[2] if len(argv) > 2 else ""
    if action == "refresh":
        return refresh("--force" in argv)
    if action == "details":
        return details(target)
    if action == "starter":
        return starter(argv[2:])
    if action == "sources":
        for s in SOURCES:
            print(f"{s.name}\t{int(s.available())}")
        return 0
    if action in ("install", "remove", "update", "install-file") and target or action == "update-all":
        return operate(action, target)
    print(__doc__, file=sys.stderr)
    return 2

if __name__ == "__main__":
    sys.exit(main(sys.argv))
