#!/usr/bin/python3
"""Assistant d'installation de Winlux (#833) : ce qui s'ouvre au double-clic
sur un installateur Windows (.msi, ou .exe NSIS / Inno Setup reconnu).

Comme l'assistant d'un programme d'installation sous Windows : une page
d'accueil (nom, version, éditeur, dossier d'installation modifiable pour
NSIS et Inno, raccourci sur le Bureau), la progression, puis la fin
(réussite ou erreur avec le journal). Quand le paquet porte un contrat de
licence (.msi, NSIS, Inno Setup, bundle Burn), une page « Contrat de
licence » vient avant l'installation : « Je n'accepte pas » est coché au
départ et rien n'est installé tant que l'utilisateur n'a pas accepté
(#2123 à #2126) ; Annuler rend 1602. Le travail lui-même est fait par le
runtime (actions personnalisées et programmes lancés par l'installateur compris) :
  winlux --setup FICHIER.exe [/D=dossier] [/nodesktop | --desktop]
  winlux --msiexec /i FICHIER.msi /qn

Bundle Burn déjà installé (#1118) : à la place de l'accueil, la page
« Modifier » propose Réparer, Désinstaller ou Fermer, et le runtime répare
(/repair) ou désinstalle (/uninstall) le bundle.

Usage : winlux-setup-wizard FICHIER [--runtime CHEMIN] [--contrat-seulement | --modification-seulement]
--contrat-seulement : seulement la page du contrat, pour une installation
lancée directement (`winlux setup.exe`, `msiexec /i` sans /q) : 0 si
l'utilisateur accepte (le runtime installe alors), 1602 sinon.
--modification-seulement : seulement la page « Modifier », pour un bundle
déjà installé lancé directement : 10 pour Réparer, 11 pour Désinstaller
(le runtime le fait alors), 1602 pour Fermer.
Code de sortie : celui de l'installation, 1602 si l'utilisateur annule.
Installeur web (#896, #2750) : le runtime rend 4 sans `--allow-download` et
décrit le paquet officiel (lignes `download.*`). L'assistant pose alors la
question (paquet, version, éditeur, source, fichier, empreinte SHA-256),
« Annuler » par défaut ; sur « Télécharger et installer » il relance avec
`--allow-download`, sinon rien n'est téléchargé et il rend 1602.
WINLUX_SETUP_WIZARD_AUTO=1 enchaîne les pages sans clic (tests) ; devant un
contrat il annule, sauf avec WINLUX_SETUP_WIZARD_AUTO_LICENCE=accepte ;
devant un téléchargement il refuse, sauf avec
WINLUX_SETUP_WIZARD_AUTO_TELECHARGEMENT=accepte ; devant la page
« Modifier » il ferme, sauf avec WINLUX_SETUP_WIZARD_AUTO_MODIFICATION=reparer
ou =desinstaller.
"""
import os
import subprocess
import sys
import tempfile
import threading
from pathlib import Path

ROOT = os.environ.get("WINLUX_ROOT", "")
CANCELLED = 1602
# Code du runtime : téléchargement à confirmer (runtime/src/setup/web.rs).
NEEDS_CONSENT = 4
# Choix de la page « Modifier » rendus au runtime (runtime/src/setup/burn.rs).
CHOICE_REPAIR = 10
CHOICE_UNINSTALL = 11


def interface_lang():
    """WINLUX_LANG, sinon /etc/winlux/locale.conf (Paramètres > Langue), sinon LANG."""
    code = os.environ.get("WINLUX_LANG", "")
    if not code:
        try:
            for line in Path(ROOT + "/etc/winlux/locale.conf").read_text().splitlines():
                if line.startswith("LANG="): code = line[5:].strip()
        except OSError: pass
    code = (code or os.environ.get("LANG", "fr"))[:2].lower()
    return code if code in ("fr", "en", "es", "de") else ("en" if code.isalpha() and code not in ("c", "po") else "fr")


LANG = interface_lang()
# Texte français -> (anglais, espagnol, allemand).
_TR = {
    "Installation de {name}": ("{name} Setup", "Instalación de {name}", "{name} – Setup"),
    "Bienvenue dans l'assistant d'installation de {name}":
        ("Welcome to the {name} Setup Wizard", "Bienvenido al asistente de instalación de {name}",
         "Willkommen beim Setup-Assistenten von {name}"),
    "Version {version}": ("Version {version}", "Versión {version}", "Version {version}"),
    "Éditeur : {publisher}": ("Publisher: {publisher}", "Editor: {publisher}", "Herausgeber: {publisher}"),
    "Winlux installe ce programme lui-même.":
        ("Winlux installs this program itself.", "Winlux instala este programa por sí mismo.",
         "Winlux installiert dieses Programm selbst."),
    "Dossier d'installation": ("Install location", "Carpeta de instalación", "Installationsordner"),
    "Parcourir…": ("Browse…", "Examinar…", "Durchsuchen…"),
    "Créer un raccourci sur le Bureau": ("Create a desktop shortcut", "Crear un acceso directo en el escritorio",
                                         "Verknüpfung auf dem Desktop erstellen"),
    "Installer": ("Install", "Instalar", "Installieren"),
    "Annuler": ("Cancel", "Cancelar", "Abbrechen"),
    "Terminer": ("Finish", "Finalizar", "Fertigstellen"),
    "Installation en cours…": ("Installing…", "Instalando…", "Installation läuft…"),
    "Veuillez patienter pendant l'installation de {name}.":
        ("Please wait while {name} is being installed.", "Espere mientras se instala {name}.",
         "Bitte warten Sie, während {name} installiert wird."),
    "{name} est installé.": ("{name} has been installed.", "{name} se ha instalado.", "{name} wurde installiert."),
    "Vous le trouverez dans le menu Démarrer.": ("You can find it in the Start menu.",
                                                 "Lo encontrará en el menú Inicio.", "Sie finden es im Startmenü."),
    "L'installation a échoué (code {code}).": ("Setup failed (code {code}).", "La instalación ha fallado (código {code}).",
                                                "Die Installation ist fehlgeschlagen (Code {code})."),
    "L'installation a été arrêtée par le système (signal {signal}).":
        ("Setup was stopped by the system (signal {signal}).",
         "El sistema ha detenido la instalación (señal {signal}).",
         "Die Installation wurde vom System beendet (Signal {signal})."),
    "Le plus souvent, la mémoire disponible ne suffisait pas.":
        ("This usually means there was not enough free memory.",
         "Lo más habitual es que no hubiera suficiente memoria disponible.",
         "Meistens reichte der verfügbare Arbeitsspeicher nicht aus."),
    "Choisir le dossier d'installation": ("Choose the install location", "Elegir la carpeta de instalación",
                                          "Installationsordner auswählen"),
    "Le dossier est choisi par le paquet.": ("The package chooses the location.", "El paquete elige la carpeta.",
                                             "Das Paket legt den Ordner fest."),
    "Programme d'installation inconnu": ("Unknown installer", "Instalador desconocido", "Unbekanntes Installationsprogramm"),
    "Contrat de licence": ("License Agreement", "Contrato de licencia", "Lizenzvertrag"),
    "Lisez le contrat de licence de {name}. Vous devez l'accepter pour installer ce programme.":
        ("Please read the {name} license agreement. You must accept it to install this program.",
         "Lea el contrato de licencia de {name}. Debe aceptarlo para instalar este programa.",
         "Lesen Sie den Lizenzvertrag von {name}. Sie müssen ihn annehmen, um dieses Programm zu installieren."),
    "Le contrat de licence est publié à cette adresse :":
        ("The license agreement is published at this address:",
         "El contrato de licencia está publicado en esta dirección:",
         "Der Lizenzvertrag ist unter dieser Adresse veröffentlicht:"),
    "J'accepte les termes du contrat de licence": ("I accept the terms of the license agreement",
                                                   "Acepto los términos del contrato de licencia",
                                                   "Ich akzeptiere die Bedingungen des Lizenzvertrags"),
    "Je n'accepte pas les termes du contrat de licence": ("I do not accept the terms of the license agreement",
                                                          "No acepto los términos del contrato de licencia",
                                                          "Ich akzeptiere die Bedingungen des Lizenzvertrags nicht"),
    "Suivant": ("Next", "Siguiente", "Weiter"),
    "Téléchargement nécessaire": ("Download required", "Descarga necesaria", "Download erforderlich"),
    "Cet installeur ne contient qu'un téléchargeur, que Winlux ne sait pas encore exécuter.":
        ("This installer only contains a downloader, which Winlux cannot run yet.",
         "Este instalador solo contiene un programa de descarga que Winlux aún no puede ejecutar.",
         "Dieses Installationsprogramm enthält nur einen Downloader, den Winlux noch nicht ausführen kann."),
    "Winlux peut télécharger à la place le paquet officiel complet :":
        ("Winlux can download the official full package instead:",
         "Winlux puede descargar en su lugar el paquete oficial completo:",
         "Winlux kann stattdessen das offizielle vollständige Paket herunterladen:"),
    "{name} {version}, publié par {publisher}":
        ("{name} {version}, published by {publisher}", "{name} {version}, publicado por {publisher}",
         "{name} {version}, veröffentlicht von {publisher}"),
    "Fichier : {file}": ("File: {file}", "Archivo: {file}", "Datei: {file}"),
    "Source : {source} ({size} Mo)": ("Source: {source} ({size} MB)", "Origen: {source} ({size} MB)",
                                      "Quelle: {source} ({size} MB)"),
    "Empreinte SHA-256 attendue : {sha256}": ("Expected SHA-256 fingerprint: {sha256}",
                                              "Huella SHA-256 esperada: {sha256}",
                                              "Erwarteter SHA-256-Fingerabdruck: {sha256}"),
    "Le fichier est vérifié avant l'installation. Sans votre accord, rien n'est téléchargé.":
        ("The file is checked before installation. Nothing is downloaded without your consent.",
         "El archivo se comprueba antes de instalarlo. No se descarga nada sin su consentimiento.",
         "Die Datei wird vor der Installation geprüft. Ohne Ihre Zustimmung wird nichts heruntergeladen."),
    "Télécharger et installer": ("Download and install", "Descargar e instalar", "Herunterladen und installieren"),
    "Précédent": ("Back", "Atrás", "Zurück"),
    "Winlux a sauté {count} étape(s) propre(s) à Windows : des programmes que l'installateur lance sous Windows et que Winlux ne lance pas. Si le programme installé ne fonctionne pas comme prévu, le détail ci-dessous et le journal indiquent lesquelles.":
        ("Winlux skipped {count} Windows-specific step(s): programs the installer runs on Windows that Winlux does not run. If the installed program does not work as expected, the details below and the log show which ones.",
         "Winlux omitió {count} paso(s) propio(s) de Windows: programas que el instalador ejecuta en Windows y que Winlux no ejecuta. Si el programa instalado no funciona como se espera, el detalle de abajo y el registro indican cuáles.",
         "Winlux hat {count} Windows-spezifische(n) Schritt(e) übersprungen: Programme, die das Installationsprogramm unter Windows startet und Winlux nicht. Falls das installierte Programm nicht wie erwartet funktioniert, zeigen die Details unten und das Protokoll, welche."),
    "Étapes sautées": ("Skipped steps", "Pasos omitidos", "Übersprungene Schritte"),
    "Modifier l'installation de {name}": ("Modify {name} setup", "Modificar la instalación de {name}",
                                          "Installation von {name} ändern"),
    "{name} est déjà installé. Vous pouvez le réparer ou le désinstaller.":
        ("{name} is already installed. You can repair or uninstall it.",
         "{name} ya está instalado. Puede repararlo o desinstalarlo.",
         "{name} ist bereits installiert. Sie können es reparieren oder deinstallieren."),
    "Réparer": ("Repair", "Reparar", "Reparieren"),
    "Désinstaller": ("Uninstall", "Desinstalar", "Deinstallieren"),
    "Fermer": ("Close", "Cerrar", "Schließen"),
    "Réparation en cours…": ("Repairing…", "Reparando…", "Reparatur läuft…"),
    "Désinstallation en cours…": ("Uninstalling…", "Desinstalando…", "Deinstallation läuft…"),
    "{name} est réparé.": ("{name} has been repaired.", "{name} se ha reparado.", "{name} wurde repariert."),
    "{name} est désinstallé.": ("{name} has been uninstalled.", "{name} se ha desinstalado.",
                                "{name} wurde deinstalliert."),
}

# Début d'une ligne de journal du runtime pour un programme non lancé
# (SKIPPED_STEP de runtime/src/setup/run.rs, #2895).
SKIPPED_STEP = "setup : étape sautée : "
_COLUMN = {"en": 0, "es": 1, "de": 2}


def tr(text, **values):
    if LANG in _COLUMN and text in _TR:
        text = _TR[text][_COLUMN[LANG]]
    return text.format(**values) if values else text


def failure_message(code):
    """Titre et explication d'un échec (#2327).

    Un statut négatif de subprocess signifie « tué par le signal -code » :
    il n'y a alors pas de code de sortie Windows à montrer. SIGKILL est le
    signal qu'envoie le noyau quand la mémoire manque (OOM killer)."""
    if code < 0:
        title = tr("L'installation a été arrêtée par le système (signal {signal}).",
                   signal=_signal_name(-code))
        if -code == 9:
            return title, tr("Le plus souvent, la mémoire disponible ne suffisait pas.")
        return title, ""
    return tr("L'installation a échoué (code {code}).", code=code), ""


def _signal_name(number):
    try:
        import signal
        return signal.Signals(number).name
    except ValueError:
        return str(number)


def read_info(runtime, path):
    """`winlux --setup --info` : type, nom, version, éditeur, dossier."""
    try:
        out = subprocess.run([runtime, "--setup", "--info", path], capture_output=True, text=True,
                             timeout=120).stdout
    except (OSError, subprocess.TimeoutExpired):
        return None
    # La dernière colonne (dossier) est vide pour un MSI : pas de strip().
    lines = [l for l in out.split("\n") if l.strip()]
    parts = lines[-1].rstrip("\r").split("\t") if lines else []
    if len(parts) < 5:
        return None
    kind, name, version, publisher, folder = parts[:5]
    # Sixième colonne, bundle Burn : « installed » s'il est déjà installé (#1118).
    installed = len(parts) > 5 and parts[5] == "installed"
    return {"kind": kind, "name": name or Path(path).stem, "version": version,
            "publisher": publisher, "folder": folder, "installed": installed}


def download_fields(output):
    """Lignes `download.*` écrites par le runtime (#896), ou None si un champ manque."""
    fields = {}
    for line in output.splitlines():
        if line.startswith("download.") and "=" in line:
            key, value = line[len("download."):].split("=", 1)
            fields.setdefault(key.strip(), value.strip())
    needed = ("name", "version", "publisher", "source", "file", "size_mb", "sha256")
    return fields if all(fields.get(k) for k in needed) else None


def download_text(fields):
    """Texte de la question : ce qui sera téléchargé, par qui et d'où (#2750)."""
    return "\n".join((
        tr("Cet installeur ne contient qu'un téléchargeur, que Winlux ne sait pas encore exécuter."),
        "",
        tr("Winlux peut télécharger à la place le paquet officiel complet :"),
        tr("{name} {version}, publié par {publisher}", name=fields["name"], version=fields["version"],
           publisher=fields["publisher"]),
        tr("Fichier : {file}", file=fields["file"]),
        tr("Source : {source} ({size} Mo)", source=fields["source"], size=fields["size_mb"]),
        tr("Empreinte SHA-256 attendue : {sha256}", sha256=fields["sha256"]),
        "",
        tr("Le fichier est vérifié avant l'installation. Sans votre accord, rien n'est téléchargé."),
    ))


def confirm_download(parent, fields):
    """Accord avant téléchargement (#2750) : True seulement sur « Télécharger
    et installer ». « Annuler » est le bouton par défaut, en couleur d'accent,
    avec son cadre de focus dès l'ouverture : Entrée, Échap ou la croix refusent."""
    import gi
    gi.require_version("Gtk", "3.0")
    from gi.repository import Gtk
    dialog = Gtk.MessageDialog(transient_for=parent, modal=True, message_type=Gtk.MessageType.QUESTION,
                               text=tr("Téléchargement nécessaire"))
    dialog.set_title(tr("Téléchargement nécessaire"))
    dialog.format_secondary_text(download_text(fields))
    for child in dialog.get_message_area().get_children():
        if isinstance(child, Gtk.Label):
            child.set_selectable(True)  # fichier, source et empreinte copiables
    cancel = dialog.add_button(tr("Annuler"), Gtk.ResponseType.CANCEL)
    dialog.add_button(tr("Télécharger et installer"), Gtk.ResponseType.OK)
    dialog.set_default_response(Gtk.ResponseType.CANCEL)
    dialog.set_keep_above(True)
    cancel.get_style_context().add_class("suggested-action")
    cancel.set_can_default(True)
    cancel.grab_default()
    cancel.grab_focus()
    # GTK efface le cadre de focus à l'affichage : reposé au « map ».
    dialog.connect("map", lambda d: d.set_focus_visible(True))
    answer = dialog.run()
    dialog.destroy()
    return answer == Gtk.ResponseType.OK


def with_download(argv):
    """Même commande, téléchargement autorisé (après l'accord seulement)."""
    argv = list(argv)
    argv.insert(argv.index("--setup") + 1, "--allow-download")
    return argv


def read_license(runtime, path):
    """`winlux --setup --license` : texte du contrat porté par le paquet, ou None."""
    try:
        res = subprocess.run([runtime, "--setup", "--license", path], capture_output=True, text=True,
                             timeout=120)
    except (OSError, subprocess.TimeoutExpired):
        return None
    text = res.stdout.strip("\n")
    return text if res.returncode == 0 and text.strip() else None


def license_shown(text):
    """Texte affiché : un contrat publié en ligne (LicenseUrl) est présenté comme tel."""
    one = text.strip()
    if "\n" not in one and one.lower().startswith(("http://", "https://")):
        return tr("Le contrat de licence est publié à cette adresse :") + "\n\n" + one
    return text


def win_to_linux(folder):
    """C:\\Program Files\\App -> chemin Linux (même disposition que le runtime)."""
    if len(folder) >= 2 and folder[1] == ":":
        drive = os.environ.get("WINLUX_DRIVE_C") or os.environ.get("HOME", "")
        return str(Path(drive, *folder[2:].replace("\\", "/").strip("/").split("/")))
    return folder


def linux_to_win(path):
    drive = os.environ.get("WINLUX_DRIVE_C") or os.environ.get("HOME", "")
    try:
        rel = Path(path).resolve().relative_to(Path(drive).resolve())
        return "C:\\" + str(rel).replace("/", "\\") if str(rel) != "." else "C:\\"
    except ValueError:
        return "Z:" + path.replace("/", "\\")


def command(runtime, path, info, folder=None, desktop=True, action=None):
    """Ligne de commande de l'installation silencieuse faite par le runtime.
    `action` : « repair » ou « uninstall » pour un bundle déjà installé (#1118)."""
    if action in ("repair", "uninstall"):
        return [runtime, path, "/" + action, "/quiet", "/norestart"]
    if info["kind"] == "msi":
        return [runtime, "--msiexec", "/i", path, "/qn"]
    if info["kind"] == "burn":
        # Bundle WiX Burn : lancé par le runtime, qui installe sa chaîne.
        return [runtime, path, "/quiet", "/norestart"]
    argv = [runtime, "--setup", path]
    if folder and folder != info["folder"]:
        argv.append("/D=" + folder)
    # La case décide du raccourci du Bureau, dans les deux sens (#2295).
    argv.append("--desktop" if desktop else "/nodesktop")
    return argv


def menu_entries():
    """Lanceurs du menu Démarrer du compte (nom -> date de modification)."""
    base = os.environ.get("XDG_DATA_HOME") or os.path.join(os.path.expanduser("~"), ".local", "share")
    entries = {}
    for root, _dirs, files in os.walk(os.path.join(base, "applications")):
        for name in files:
            if name.endswith(".desktop"):
                full = os.path.join(root, name)
                try:
                    entries[full] = os.stat(full).st_mtime_ns
                except OSError:
                    pass
    return entries


# Code de sortie Windows complet (#2267) : un statut Linux n'en garde que
# 8 bits (3010 devient 194). Le runtime l'écrit dans WINLUX_EXIT_CODE_FILE.
PARENT_CODE_FILE = os.environ.pop("WINLUX_EXIT_CODE_FILE", "")


def code_file():
    fd, name = tempfile.mkstemp(prefix="winlux-code.")
    os.close(fd)
    return name


def full_code(name, status):
    """Code complet écrit par le runtime, sinon le statut Linux."""
    try:
        text = Path(name).read_text(errors="replace").strip()
    except OSError:
        text = ""
    finally:
        try:
            os.unlink(name)
        except OSError:
            pass
    if len(text) == 10 and text.startswith("0x"):
        try:
            return int(text[2:], 16)
        except ValueError:
            pass
    return status


def record_code(code):
    if PARENT_CODE_FILE:
        try:
            Path(PARENT_CODE_FILE).write_text("0x%08X\n" % (code & 0xFFFFFFFF))
        except OSError:
            pass


def main(argv):
    args = [a for a in argv[1:]]
    runtime = os.environ.get("WINLUX_BIN", "/usr/bin/winlux")
    if "--runtime" in args:
        i = args.index("--runtime")
        runtime = args[i + 1]
        del args[i:i + 2]
    only_license = "--contrat-seulement" in args
    if only_license:
        args.remove("--contrat-seulement")
    only_modify = "--modification-seulement" in args
    if only_modify:
        args.remove("--modification-seulement")
    if not args:
        print(__doc__, file=sys.stderr)
        return 2
    path = os.path.abspath(args[0])
    info = read_info(runtime, path)
    # Bundle déjà installé : page « Modifier », pas de contrat (#1118).
    maintenance = info is not None and info.get("installed", False) and not only_license
    if only_modify and not maintenance:
        return CANCELLED
    license = read_license(runtime, path) if info is not None and not maintenance else None
    if only_license:
        if license is None:
            return 0
        if info is None:
            info = {"kind": "", "name": Path(path).stem, "version": "", "publisher": "", "folder": ""}
    import gi
    gi.require_version("Gtk", "3.0")
    from gi.repository import GLib, Gtk, Pango

    auto = os.environ.get("WINLUX_SETUP_WIZARD_AUTO") == "1"
    state = {"code": CANCELLED, "action": None}
    if info is None:
        dialog = Gtk.MessageDialog(message_type=Gtk.MessageType.ERROR, buttons=Gtk.ButtonsType.CLOSE,
                                   text=tr("Programme d'installation inconnu"))
        dialog.format_secondary_text(os.path.basename(path))
        if not auto:
            dialog.run()
        return 1

    win = Gtk.Window(title=tr("Installation de {name}", name=info["name"]))
    win.set_default_size(600, 460 if license else 380)
    win.set_resizable(False)
    win.set_position(Gtk.WindowPosition.CENTER)
    win.set_icon_name("system-software-install")
    stack = Gtk.Stack(transition_type=Gtk.StackTransitionType.SLIDE_LEFT)
    outer = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
    outer.pack_start(stack, True, True, 0)
    buttons = Gtk.Box(spacing=8, margin=16, halign=Gtk.Align.END)
    outer.pack_end(buttons, False, False, 0)
    outer.pack_end(Gtk.Separator(), False, False, 0)
    win.add(outer)

    def page(title):
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=10, margin=24)
        head = Gtk.Box(spacing=14)
        icon = Gtk.Image.new_from_icon_name("system-software-install", Gtk.IconSize.DIALOG)
        head.pack_start(icon, False, False, 0)
        label = Gtk.Label(xalign=0, wrap=True)
        label.set_markup("<span size='x-large' weight='bold'>%s</span>" % GLib.markup_escape_text(title))
        head.pack_start(label, True, True, 0)
        box.pack_start(head, False, False, 0)
        return box

    def text(box, value, dim=False):
        label = Gtk.Label(label=value, xalign=0, wrap=True)
        label.set_line_wrap_mode(Pango.WrapMode.WORD_CHAR)
        if dim:
            label.get_style_context().add_class("dim-label")
        box.pack_start(label, False, False, 0)
        return label

    # Accueil.
    welcome = page(tr("Bienvenue dans l'assistant d'installation de {name}", name=info["name"]))
    if info["version"]:
        text(welcome, tr("Version {version}", version=info["version"]))
    if info["publisher"]:
        text(welcome, tr("Éditeur : {publisher}", publisher=info["publisher"]))
    # Rien sur le code de l'installateur : les actions
    # personnalisées des .msi et les programmes lancés par NSIS tournent.
    text(welcome, tr("Winlux installe ce programme lui-même."), dim=True)
    folder_entry = Gtk.Entry(hexpand=True)
    desktop = Gtk.CheckButton(label=tr("Créer un raccourci sur le Bureau"), active=True)
    frame = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6, margin_top=8)
    frame.pack_start(Gtk.Label(label=tr("Dossier d'installation"), xalign=0), False, False, 0)
    if info["kind"] in ("msi", "burn") or not info["folder"]:
        frame.pack_start(Gtk.Label(label=tr("Le dossier est choisi par le paquet."), xalign=0), False, False, 0)
    else:
        row = Gtk.Box(spacing=6)
        folder_entry.set_text(info["folder"])
        row.pack_start(folder_entry, True, True, 0)
        browse = Gtk.Button(label=tr("Parcourir…"))

        def choose(_button):
            chooser = Gtk.FileChooserDialog(title=tr("Choisir le dossier d'installation"), transient_for=win,
                                            action=Gtk.FileChooserAction.SELECT_FOLDER)
            chooser.add_buttons(tr("Annuler"), Gtk.ResponseType.CANCEL, "OK", Gtk.ResponseType.OK)
            parent = Path(win_to_linux(folder_entry.get_text())).parent
            if parent.is_dir():
                chooser.set_current_folder(str(parent))
            if chooser.run() == Gtk.ResponseType.OK and chooser.get_filename():
                name = Path(win_to_linux(info["folder"])).name
                folder_entry.set_text(linux_to_win(os.path.join(chooser.get_filename(), name)))
            chooser.destroy()
        browse.connect("clicked", choose)
        row.pack_start(browse, False, False, 0)
        frame.pack_start(row, False, False, 0)
        frame.pack_start(desktop, False, False, 0)
    welcome.pack_start(frame, False, False, 0)
    stack.add_named(welcome, "welcome")

    # Contrat de licence : « Je n'accepte pas » coché au départ.
    accept = Gtk.RadioButton.new_with_label(None, tr("J'accepte les termes du contrat de licence"))
    refuse = Gtk.RadioButton.new_with_label_from_widget(accept, tr("Je n'accepte pas les termes du contrat de licence"))
    refuse.set_active(True)
    if license:
        license_page = page(tr("Contrat de licence"))
        text(license_page, tr("Lisez le contrat de licence de {name}. Vous devez l'accepter pour installer ce programme.",
                              name=info["name"]))
        view = Gtk.TextView(editable=False, cursor_visible=False, wrap_mode=Gtk.WrapMode.WORD_CHAR,
                            left_margin=8, right_margin=8, top_margin=6, bottom_margin=6)
        view.get_buffer().set_text(license_shown(license))
        frame_scroll = Gtk.ScrolledWindow(vexpand=True, shadow_type=Gtk.ShadowType.IN)
        frame_scroll.add(view)
        license_page.pack_start(frame_scroll, True, True, 0)
        license_page.pack_start(accept, False, False, 0)
        license_page.pack_start(refuse, False, False, 0)
        stack.add_named(license_page, "license")

    # Progression.
    progress_page = page(tr("Installation en cours…"))
    text(progress_page, tr("Veuillez patienter pendant l'installation de {name}.", name=info["name"]))
    bar = Gtk.ProgressBar(margin_top=12)
    progress_page.pack_start(bar, False, False, 0)
    status = text(progress_page, "", dim=True)
    # Une seule ligne, coupée par « … » à la largeur de la fenêtre : sans
    # plafond, la largeur naturelle du libellé suivait la ligne d'état et la
    # fenêtre (non redimensionnable) grandissait jusqu'à sortir de l'écran
    # (#2893). Le texte entier reste en infobulle et dans le journal.
    status.set_line_wrap(False)
    status.set_ellipsize(Pango.EllipsizeMode.END)
    status.set_max_width_chars(1)
    stack.add_named(progress_page, "progress")

    # Fin.
    done_page = page("")
    done_title = done_page.get_children()[0].get_children()[1]
    done_text = text(done_page, "")
    log_view = Gtk.TextView(editable=False, monospace=True, wrap_mode=Gtk.WrapMode.WORD_CHAR)
    scroll = Gtk.ScrolledWindow(vexpand=True, no_show_all=True)
    scroll.add(log_view)
    done_page.pack_start(scroll, True, True, 0)
    # Étapes sautées (#2895) : une phrase compréhensible, et chaque ligne du
    # journal à portée d'un clic, jamais supprimée.
    skipped_text = text(done_page, "")
    skipped_text.set_no_show_all(True)
    # Phrase coupée en lignes à la largeur de la fenêtre, sans l'élargir (#2893).
    skipped_text.set_max_width_chars(1)
    skipped_view = Gtk.TextView(editable=False, monospace=True, wrap_mode=Gtk.WrapMode.WORD_CHAR)
    skipped_scroll = Gtk.ScrolledWindow(vexpand=True, min_content_height=80)
    skipped_scroll.add(skipped_view)
    skipped_box = Gtk.Expander(label=tr("Étapes sautées"), no_show_all=True)
    skipped_box.add(skipped_scroll)
    done_page.pack_start(skipped_box, True, True, 0)
    stack.add_named(done_page, "done")

    # Modifier : bundle déjà installé (#1118).
    modify_page = page(tr("Modifier l'installation de {name}", name=info["name"]))
    text(modify_page, tr("{name} est déjà installé. Vous pouvez le réparer ou le désinstaller.", name=info["name"]))
    if info["version"]:
        text(modify_page, tr("Version {version}", version=info["version"]))
    if info["publisher"]:
        text(modify_page, tr("Éditeur : {publisher}", publisher=info["publisher"]))
    stack.add_named(modify_page, "modify")
    progress_title = progress_page.get_children()[0].get_children()[1]

    cancel = Gtk.Button(label=tr("Annuler"))
    back = Gtk.Button(label=tr("Précédent"), no_show_all=True)
    install = Gtk.Button(label=tr("Suivant") if license else tr("Installer"))
    install.get_style_context().add_class("suggested-action")
    finish = Gtk.Button(label=tr("Terminer"), no_show_all=True)
    finish.get_style_context().add_class("suggested-action")
    repair = Gtk.Button(label=tr("Réparer"), no_show_all=True)
    uninstall = Gtk.Button(label=tr("Désinstaller"), no_show_all=True)
    for b in (repair, uninstall, cancel, back, install, finish):
        b.set_size_request(110, -1)
        buttons.pack_start(b, False, False, 0)

    def finished(code, output):
        state["code"] = code
        bar.set_fraction(1.0)
        if code in (0, 3010):
            done = {"repair": "{name} est réparé.", "uninstall": "{name} est désinstallé."}.get(
                state["action"], "{name} est installé.")
            done_title.set_markup("<span size='x-large' weight='bold'>%s</span>"
                                  % GLib.markup_escape_text(tr(done, name=info["name"])))
            # Seulement si l'installation a posé ou refait un lanceur.
            if menu_entries() != state["menu"]:
                done_text.set_text(tr("Vous le trouverez dans le menu Démarrer."))
            skipped = [line.strip()[len(SKIPPED_STEP):] for line in output.splitlines()
                       if line.strip().startswith(SKIPPED_STEP)]
            if skipped:
                summary = tr("Winlux a sauté {count} étape(s) propre(s) à Windows : des programmes que "
                             "l'installateur lance sous Windows et que Winlux ne lance pas. Si le programme "
                             "installé ne fonctionne pas comme prévu, le détail ci-dessous et le journal "
                             "indiquent lesquelles.", count=len(skipped))
                skipped_text.set_text(summary)
                skipped_text.show()
                skipped_view.get_buffer().set_text("\n".join(skipped))
                # no_show_all : show_all() n'aurait aucun effet sur le volet.
                skipped_scroll.show_all()
                skipped_box.show()
                trace_line("fin : " + summary)
                trace_line("détail : %d ligne(s), volet %s" % (
                    len(skipped), "visible" if skipped_box.get_visible() else "caché"))
        else:
            title, cause = failure_message(code)
            # Aussi dans la sortie, donc dans last-launch.log.
            print(" ".join(t for t in (title, cause) if t), flush=True)
            done_title.set_markup("<span size='x-large' weight='bold'>%s</span>"
                                  % GLib.markup_escape_text(title))
            done_text.set_text("\n".join(t for t in (cause, os.path.basename(path)) if t))
            log_view.get_buffer().set_text("\n".join(output.strip().splitlines()[-15:]))
            scroll.show_all()
        stack.set_visible_child_name("done")
        finish.show()
        if auto:
            GLib.timeout_add(300, lambda: finish.clicked() or False)
        return False

    def show_status(line):
        # La ligne d'état ne montre que l'avancement : une étape sautée va au
        # journal et au résumé de fin (#2895).
        if line.startswith(SKIPPED_STEP):
            return False
        status.set_text(line)
        status.set_tooltip_text(line or None)
        trace_line("état : " + line)
        return False

    def work(argv):
        lines = []
        try:
            name = code_file()
            proc = subprocess.Popen(argv, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
                                    cwd=os.path.dirname(path) or None,
                                    env=dict(os.environ, WINLUX_EXIT_CODE_FILE=name))
            for line in proc.stdout:
                lines.append(line)
                # Écrite au fil de l'eau : last-launch.log garde la trace
                # même si l'assistant est tué avant la fin (#2328).
                print(line, end="", flush=True)
                GLib.idle_add(show_status, line.strip())
            code = full_code(name, proc.wait())
        except OSError as e:
            lines.append(str(e))
            print(e, flush=True)
            code = 1
        output = "".join(lines)
        # Installeur web : le runtime attend l'accord de téléchargement (#2750).
        if code == NEEDS_CONSENT and "--setup" in argv and "--allow-download" not in argv:
            fields = download_fields(output)
            if fields:
                GLib.idle_add(ask_download, argv, fields)
                return
        GLib.idle_add(finished, code, output)

    def trace_line(line):
        if os.environ.get("WINLUX_SETUP_WIZARD_TRACE"):
            with open(os.environ["WINLUX_SETUP_WIZARD_TRACE"], "a", encoding="utf-8") as f:
                f.write(line + "\n")

    def trace(argv):
        if os.environ.get("WINLUX_SETUP_WIZARD_TRACE"):
            with open(os.environ["WINLUX_SETUP_WIZARD_TRACE"], "a", encoding="utf-8") as f:
                f.write("\n".join(argv) + "\n")

    def ask_download(argv, fields):
        if auto:
            accepted = os.environ.get("WINLUX_SETUP_WIZARD_AUTO_TELECHARGEMENT") == "accepte"
        else:
            accepted = confirm_download(win, fields)
        if not accepted:
            # Rien n'est téléchargé ni installé : comme Annuler.
            print("Téléchargement refusé : rien n'a été installé.", flush=True)
            state["code"] = CANCELLED
            win.destroy()
            return False
        argv = with_download(argv)
        trace(argv)
        threading.Thread(target=work, args=(argv,), daemon=True).start()
        return False

    def pulse():
        if stack.get_visible_child_name() != "progress":
            return False
        bar.pulse()
        return True

    def start(_button):
        argv = command(runtime, path, info, folder_entry.get_text().strip() or None, desktop.get_active(),
                       state["action"])
        if os.environ.get("WINLUX_SETUP_WIZARD_TRACE"):
            Path(os.environ["WINLUX_SETUP_WIZARD_TRACE"]).write_text("")
        trace(argv)
        state["menu"] = menu_entries()
        install.hide()
        cancel.set_sensitive(False)
        stack.set_visible_child_name("progress")
        GLib.timeout_add(120, pulse)
        threading.Thread(target=work, args=(argv,), daemon=True).start()

    def show_license():
        stack.set_visible_child_name("license")
        install.set_label(tr("Installer"))
        install.set_sensitive(accept.get_active())
        if not only_license:
            back.show()
        if auto:
            if os.environ.get("WINLUX_SETUP_WIZARD_AUTO_LICENCE") == "accepte":
                GLib.timeout_add(300, lambda: accept.set_active(True) or install.clicked() or False)
            else:
                GLib.timeout_add(300, lambda: cancel.clicked() or False)

    def next_page(button):
        if license and stack.get_visible_child_name() == "welcome":
            show_license()
            return
        # Rien n'est installé sans acceptation du contrat (#2123).
        if license and not accept.get_active():
            return
        if only_license:
            # Contrat accepté : le runtime qui a ouvert cette page installe.
            state["code"] = 0
            win.destroy()
            return
        back.hide()
        start(button)

    def modify(action):
        if only_modify:
            # Le runtime qui a ouvert cette page répare ou désinstalle.
            state["code"] = CHOICE_REPAIR if action == "repair" else CHOICE_UNINSTALL
            win.destroy()
            return
        state["action"] = action
        title = "Réparation en cours…" if action == "repair" else "Désinstallation en cours…"
        progress_title.set_markup("<span size='x-large' weight='bold'>%s</span>"
                                  % GLib.markup_escape_text(tr(title)))
        repair.hide()
        uninstall.hide()
        start(None)

    def show_modify():
        stack.set_transition_type(Gtk.StackTransitionType.NONE)
        stack.set_visible_child_name("modify")
        install.hide()
        cancel.set_label(tr("Fermer"))
        repair.show()
        uninstall.show()
        repair.get_style_context().add_class("suggested-action")
        repair.grab_focus()
        if auto:
            choice = os.environ.get("WINLUX_SETUP_WIZARD_AUTO_MODIFICATION", "")
            target = {"reparer": repair, "desinstaller": uninstall}.get(choice, cancel)
            GLib.timeout_add(300, lambda: target.clicked() or False)

    def previous_page(_button):
        stack.set_visible_child_name("welcome")
        install.set_label(tr("Suivant"))
        install.set_sensitive(True)
        back.hide()

    accept.connect("toggled", lambda b: install.set_sensitive(
        stack.get_visible_child_name() != "license" or b.get_active()))
    install.connect("clicked", next_page)
    back.connect("clicked", previous_page)
    repair.connect("clicked", lambda _b: modify("repair"))
    uninstall.connect("clicked", lambda _b: modify("uninstall"))
    cancel.connect("clicked", lambda _b: win.destroy())
    finish.connect("clicked", lambda _b: win.destroy())
    win.connect("destroy", Gtk.main_quit)
    win.show_all()
    if maintenance:
        show_modify()
    elif only_license:
        stack.set_transition_type(Gtk.StackTransitionType.NONE)
        show_license()
    elif auto:
        GLib.timeout_add(300, lambda: install.clicked() or False)
    Gtk.main()
    return state["code"]


if __name__ == "__main__":
    _code = main(sys.argv)
    record_code(_code or 0)
    sys.exit(_code)
