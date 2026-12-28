#!/usr/bin/python3
"""Launch explicit per-user XDG startup applications once per session."""
import os
from pathlib import Path
import os
import shutil
from gi.repository import Gio, GLib

# Son de démarrage « Éveil » (#605) : activé par défaut, se coupe dans Paramètres > Son. Lancé
# en premier et en arrière-plan : il attend le serveur son sans rien retarder.
if shutil.which("winlux-startup-sound"):
    try:Gio.Subprocess.new(["winlux-startup-sound","play"],
                           Gio.SubprocessFlags.STDOUT_SILENCE|Gio.SubprocessFlags.STDERR_SILENCE)
    except GLib.Error as error:print(f"winlux-startup-sound: {error}")

# Bureau de la session : « Winlux » (#799), plus XFCE.
DESKTOPS=set(filter(None,os.environ.get("XDG_CURRENT_DESKTOP","Winlux").split(":"))) or {"Winlux"}
for path in sorted((Path.home()/".config/autostart").glob("*.desktop")):
    try:
        key=GLib.KeyFile();key.load_from_file(str(path),GLib.KeyFileFlags.NONE)
        def field(name):
            try:return key.get_string("Desktop Entry",name)
            except GLib.Error:return ""
        if field("Hidden").lower()=="true" or field("X-GNOME-Autostart-enabled").lower()=="false":continue
        if field("TryExec") and not shutil.which(field("TryExec")):continue
        if field("OnlyShowIn") and not DESKTOPS.intersection(field("OnlyShowIn").split(";")):continue
        if DESKTOPS.intersection(field("NotShowIn").split(";")):continue
        app=Gio.DesktopAppInfo.new_from_filename(str(path))
        if app:app.launch([],None)
    except (GLib.Error,OSError) as error:print(f"{path.name}: {error}")

# Services Windows en démarrage automatique (#17) : Winlux n'a pas systemd,
# la session démarre ceux qu'un installateur a inscrits avec Start = 2.
if shutil.which("winlux"):
    try:Gio.Subprocess.new(["winlux","--services","autostart"],Gio.SubprocessFlags.STDOUT_SILENCE)
    except GLib.Error as error:print(f"winlux --services: {error}")

# Arrêt anormal de la session précédente : « Signaler un problème » propose
# un rapport (une seule fois par arrêt, réglage Paramètres > Signalement).
if shutil.which("winlux-report"):
    try:Gio.Subprocess.new(["winlux-report","--system"],Gio.SubprocessFlags.NONE)
    except GLib.Error as error:print(f"winlux-report: {error}")

# Envoi automatique des plantages (#438) : attend 2 minutes, priorité
# minimale, aucune fenêtre ; ne fait rien si l'envoi est coupé dans Paramètres.
if shutil.which("winlux-report"):
    # Depuis son bytecode en cache (#3107) : le service attend des heures.
    command=["winlux-report","--background"]
    if os.access("/usr/lib/winlux/winlux-python",os.X_OK):command=["/usr/lib/winlux/winlux-python",shutil.which("winlux-report"),"--background"]
    try:Gio.Subprocess.new(command,
                           Gio.SubprocessFlags.STDOUT_SILENCE|Gio.SubprocessFlags.STDERR_SILENCE)
    except GLib.Error as error:print(f"winlux-report: {error}")

# Certificats d'entreprise ou d'école ajoutés dans Paramètres : aussi dans la
# base NSS du compte (Chrome, Edge, Brave…), Firefox les a par sa politique.
if shutil.which("winlux-certificates"):
    try:Gio.Subprocess.new(["winlux-certificates","sync-user"],Gio.SubprocessFlags.STDOUT_SILENCE)
    except GLib.Error as error:print(f"winlux-certificates: {error}")
