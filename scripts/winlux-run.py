#!/usr/bin/python3
"""Boîte « Exécuter » (Windows + R) et menu d'accès rapide (Windows + X).

    winlux-run              boîte Exécuter
    winlux-run menu         menu d'accès rapide (menu « pipe » d'openbox)
    winlux-run desktop-menu menu du bureau, Windows + F10 (menu « pipe »)
    winlux-run place-menu [left|center] [TAILLE]
                            place ce menu au-dessus du bouton Démarrer
    winlux-run resolve TEXTE   commande lancée pour TEXTE (tests)

La boîte comprend les noms courants de Windows (cmd, notepad, control,
taskmgr, regedit, msinfo32, appwiz.cpl…), les adresses Internet, les
dossiers et fichiers (chemins Linux, ~, C:\\Users\\<compte>\\…, Z:\\…) et
les commandes du système. Les 20 dernières saisies sont proposées.
"""
import html
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import sys


def _interface_lang():
    code = os.environ.get("WINLUX_LANG", "")
    if not code:
        try:
            with open("/etc/winlux/locale.conf", encoding="utf-8") as conf:
                for line in conf:
                    if line.startswith("LANG="): code = line[5:].strip()
        except OSError:
            pass
    code = (code or os.environ.get("LANG", "fr"))[:2].lower()
    return code if code in ("fr", "en", "es", "de") else ("en" if code.isalpha() and code not in ("c", "po") else "fr")


_LANG = _interface_lang()
_COL = {"en": 0, "es": 1, "de": 2}
_TR = {
    'Exécuter': ('Run', 'Ejecutar', 'Ausführen'),
    'Entrez le nom d’un programme, dossier, document ou ressource Internet, et Winlux l’ouvrira pour vous.':
        ('Type the name of a program, folder, document or Internet resource, and Winlux will open it for you.',
         'Escriba el nombre de un programa, carpeta, documento o recurso de Internet y Winlux lo abrirá.',
         'Geben Sie den Namen eines Programms, Ordners, Dokuments oder einer Internetressource an. Winlux öffnet es für Sie.'),
    'Ouvrir :': ('Open:', 'Abrir:', 'Öffnen:'),
    'OK': ('OK', 'Aceptar', 'OK'),
    'Annuler': ('Cancel', 'Cancelar', 'Abbrechen'),
    'Parcourir…': ('Browse…', 'Examinar…', 'Durchsuchen…'),
    'Winlux ne trouve pas « {name} ». Vérifiez que le nom est correctement écrit et réessayez.':
        ('Winlux cannot find “{name}”. Make sure you typed the name correctly, and then try again.',
         'Winlux no encuentra «{name}». Asegúrese de que el nombre está bien escrito e inténtelo de nuevo.',
         '„{name}“ wurde nicht gefunden. Überprüfen Sie die Schreibweise und versuchen Sie es erneut.'),
    'Applications installées': ('Installed apps', 'Aplicaciones instaladas', 'Installierte Apps'),
    'Options d’alimentation': ('Power options', 'Opciones de energía', 'Energieoptionen'),
    'Observateur d’événements': ('Event viewer', 'Visor de eventos', 'Ereignisanzeige'),
    'Système': ('System', 'Sistema', 'System'),
    'Gestionnaire de périphériques': ('Device manager', 'Administrador de dispositivos', 'Geräte-Manager'),
    'Connexions réseau': ('Network connections', 'Conexiones de red', 'Netzwerkverbindungen'),
    'Terminal': ('Terminal', 'Terminal', 'Terminal'),
    'Gestionnaire des tâches': ('Task manager', 'Administrador de tareas', 'Task-Manager'),
    'Paramètres': ('Settings', 'Configuración', 'Einstellungen'),
    'Explorateur de fichiers': ('File explorer', 'Explorador de archivos', 'Explorer'),
    'Rechercher': ('Search', 'Buscar', 'Suchen'),
    'Arrêter ou se déconnecter': ('Shut down or sign out', 'Apagar o cerrar sesión', 'Herunterfahren oder abmelden'),
    'Verrouiller': ('Lock', 'Bloquear', 'Sperren'),
    'Redémarrer': ('Restart', 'Reiniciar', 'Neu starten'),
    'Arrêter': ('Shut down', 'Apagar', 'Herunterfahren'),
    'Bureau': ('Desktop', 'Escritorio', 'Desktop'),
    # Menu du bureau (Windows + F10, clic droit sur la racine, #787).
    'Ouvrir l’Explorateur de fichiers': ('Open File Explorer', 'Abrir el Explorador de archivos', 'Datei-Explorer öffnen'),
    'Fichiers et périphériques': ('Files and devices', 'Archivos y dispositivos', 'Dateien und Geräte'),
    'Ouvrir le terminal': ('Open Terminal', 'Abrir el terminal', 'Terminal öffnen'),
    'Coller': ('Paste', 'Pegar', 'Einfügen'),
    'Nouveau': ('New', 'Nuevo', 'Neu'),
    'Dossier': ('Folder', 'Carpeta', 'Ordner'),
    'Document texte': ('Text document', 'Documento de texto', 'Textdokument'),
    'Actualiser': ('Refresh', 'Actualizar', 'Aktualisieren'),
    'Personnaliser le bureau': ('Personalize the desktop', 'Personalizar el escritorio', 'Desktop anpassen'),
    'Écran de veille : tuyaux 3D': ('Screen saver: 3D Pipes', 'Protector de pantalla: tuberías 3D', 'Bildschirmschoner: 3D-Rohre'),
    'Réglages de l’écran de veille': ('Screen saver settings', 'Configuración del protector de pantalla', 'Bildschirmschoner-Einstellungen'),
    'Paramètres Linux et Windows': ('Linux and Windows settings', 'Configuración de Linux y Windows', 'Linux- und Windows-Einstellungen'),
}


def _t(text):
    row = _TR.get(text)
    return row[_COL[_LANG]] if row and _LANG in _COL else text


# Noms de Windows → commandes Winlux (sans .exe, en minuscules).
SETTINGS = ["winlux-shell-app", "settings"]
ALIASES = {
    "cmd": ["winlux-terminal"], "powershell": ["winlux-terminal"], "pwsh": ["winlux-terminal"], "wt": ["winlux-terminal"],
    "control": SETTINGS, "ms-settings:": SETTINGS, "explorer": ["winlux-shell-app", "explorer"],
    "taskmgr": ["winlux-shell-app", "taskmgr"], "regedit": ["winlux", "--regedit"], "regedt32": ["winlux", "--regedit"],
    "eventvwr": ["winlux-shell-app", "eventviewer"], "eventvwr.msc": ["winlux-shell-app", "eventviewer"],
    "msinfo32": ["winlux-shell-app", "msinfo32"], "taskschd.msc": ["winlux-shell-app", "taskschd"],
    "wf.msc": ["winlux-shell-app", "firewall"], "firewall.cpl": ["winlux-shell-app", "firewall"],
    "notepad": ["winlux-shell-app", "editor"], "write": ["winlux-shell-app", "editor"],
    "appwiz.cpl": SETTINGS + ["39"], "ncpa.cpl": SETTINGS + ["2"], "desk.cpl": SETTINGS + ["8"],
    "mmsys.cpl": SETTINGS + ["16"], "powercfg.cpl": SETTINGS + ["23"], "sysdm.cpl": SETTINGS + ["9"],
    "timedate.cpl": SETTINGS + ["14"], "main.cpl": SETTINGS + ["4"], "devmgmt.msc": SETTINGS + ["34"],
    "winver": SETTINGS + ["9"], "certmgr.msc": SETTINGS + ["36"], "intl.cpl": SETTINGS + ["14"],
}


def windows_path(text, home):
    """C:\\Users\\<compte>\\… → dossier personnel ; Z:\\… → racine ; sinon None."""
    match = re.fullmatch(r"([A-Za-z]):[\\/]*(.*)", text)
    if not match: return None
    drive, rest = match.group(1).lower(), [part for part in re.split(r"[\\/]+", match.group(2)) if part]
    if drive == "z": return Path("/", *rest)
    if drive == "c":
        if len(rest) >= 2 and rest[0].lower() == "users": return Path(home, *rest[2:])
        return Path(home, *rest)
    return None


def resolve(text, home=None, which=shutil.which):
    """Commande (liste d'arguments) pour la saisie, ou None si rien ne correspond."""
    text = text.strip()
    if not text: return None
    home = str(home or Path.home())
    lowered = text.casefold()
    if re.match(r"^(https?|ftp)://", lowered) or re.match(r"^www\.[^\s]+\.[a-z]{2,}", lowered):
        return ["xdg-open", text if "://" in text else "https://" + text]
    if lowered.startswith("ms-settings:"): return SETTINGS
    # Chemins Windows : les \ ne sont pas des échappements.
    try: words = shlex.split(text, posix="\\" not in text)
    except ValueError: words = text.split()
    words = [word[1:-1] if len(word) >= 2 and word[0] == word[-1] and word[0] in "\"'" else word for word in words]
    name = words[0].casefold() if words else ""
    base = name[:-4] if name.endswith(".exe") else name
    if base in ALIASES:
        command = list(ALIASES[base])
        rest = words[1:]
        if base == "explorer" and rest:
            target = windows_path(rest[0], home) or Path(os.path.expanduser(rest[0]))
            return command + [str(target)]
        return command + rest if base in ("notepad", "write") else command
    if text in ("~", ".") or text.startswith(("/", "~/", "~")) or windows_path(text, home):
        path = windows_path(text, home) or Path(os.path.expanduser(text))
        if path.is_dir(): return ["winlux-shell-app", "explorer", str(path)]
        if path.is_file():
            if path.suffix.lower() in (".exe", ".msi", ".bat", ".cmd"): return ["winlux-launch-exe", "desktop", str(path)]
            return ["xdg-open", str(path)]
        return None
    if words and which(words[0]): return words
    if words and which(base): return [base] + words[1:]
    return None


HISTORY = Path.home() / ".config/winlux/run-history"


def history():
    try: return [line for line in HISTORY.read_text(encoding="utf-8").splitlines() if line.strip()][:20]
    except OSError: return []


def remember(text):
    entries = [text] + [line for line in history() if line != text]
    try:
        HISTORY.parent.mkdir(parents=True, exist_ok=True)
        HISTORY.write_text("\n".join(entries[:20]) + "\n", encoding="utf-8")
    except OSError:
        pass


def launch(command):
    subprocess.Popen(command, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                     start_new_session=True, cwd=str(Path.home()))


def run_dialog():
    import gi
    gi.require_version("Gtk", "3.0")
    from gi.repository import Gtk
    dialog = Gtk.Dialog(title=_t("Exécuter"))
    dialog.set_role("winlux-run")
    dialog.set_resizable(False)
    dialog.set_keep_above(True)
    dialog.set_position(Gtk.WindowPosition.NONE)
    area = dialog.get_content_area()
    area.set_spacing(12)
    area.set_border_width(16)
    row = Gtk.Box(spacing=12)
    icon = Gtk.Image.new_from_icon_name("system-run", Gtk.IconSize.DIALOG)
    row.pack_start(icon, False, False, 0)
    intro = Gtk.Label(label=_t("Entrez le nom d’un programme, dossier, document ou ressource Internet, et Winlux l’ouvrira pour vous."),
                      xalign=0, wrap=True, max_width_chars=48)
    row.pack_start(intro, True, True, 0)
    area.pack_start(row, False, False, 0)
    line = Gtk.Box(spacing=8)
    line.pack_start(Gtk.Label(label=_t("Ouvrir :")), False, False, 0)
    combo = Gtk.ComboBoxText.new_with_entry()
    for entry in history(): combo.append_text(entry)
    entry = combo.get_child()
    entry.set_activates_default(True)
    entry.set_width_chars(40)
    if history():
        entry.set_text(history()[0])
        entry.select_region(0, -1)
    line.pack_start(combo, True, True, 0)
    area.pack_start(line, False, False, 0)
    error = Gtk.Label(xalign=0, wrap=True, max_width_chars=56)
    error.get_style_context().add_class("error")
    area.pack_start(error, False, False, 0)
    browse = dialog.add_button(_t("Parcourir…"), 2)
    dialog.add_button(_t("Annuler"), Gtk.ResponseType.CANCEL)
    ok = dialog.add_button(_t("OK"), Gtk.ResponseType.OK)
    ok.get_style_context().add_class("suggested-action")
    dialog.set_default_response(Gtk.ResponseType.OK)
    entry.connect("changed", lambda *_: ok.set_sensitive(bool(entry.get_text().strip())))
    ok.set_sensitive(bool(entry.get_text().strip()))
    browse.set_can_default(False)
    dialog.show_all()
    error.hide()
    # En bas à gauche, au-dessus de la barre des tâches, comme Windows.
    screen = dialog.get_screen()
    monitor = screen.get_display().get_monitor_at_window(dialog.get_window()) if dialog.get_window() else None
    if monitor is not None:
        work = monitor.get_workarea()
        _, height = dialog.get_size()
        dialog.move(work.x + 12, work.y + work.height - height - 12)
    while True:
        response = dialog.run()
        if response == 2:
            chooser = Gtk.FileChooserNative.new(_t("Parcourir…"), dialog, Gtk.FileChooserAction.OPEN, None, None)
            chooser.set_current_folder(str(Path.home()))
            if chooser.run() == Gtk.ResponseType.ACCEPT: entry.set_text(chooser.get_filename() or "")
            chooser.destroy()
            continue
        if response != Gtk.ResponseType.OK: return 0
        text = entry.get_text().strip()
        command = resolve(text)
        if command is None:
            error.set_text(_t("Winlux ne trouve pas « {name} ». Vérifiez que le nom est correctement écrit et réessayez.").format(name=text))
            error.show()
            entry.grab_focus()
            continue
        remember(text)
        launch(command)
        return 0


def quick_entries():
    """Windows + X : entrées du menu d'accès rapide, dans l'ordre de Windows 11."""
    return [
        {"label": "Applications installées", "command": "winlux-shell-app settings 39", "icon": "system-software-install"},
        {"label": "Options d’alimentation", "command": "winlux-shell-app settings 23", "icon": "battery"},
        {"label": "Observateur d’événements", "command": "winlux-shell-app eventviewer", "icon": "dialog-information"},
        {"label": "Système", "command": "winlux-shell-app settings 9", "icon": "computer"},
        {"label": "Gestionnaire de périphériques", "command": "winlux-shell-app settings 34", "icon": "drive-harddisk"},
        {"label": "Connexions réseau", "command": "winlux-shell-app settings 2", "icon": "network-wired"},
        {"separator": True},
        {"label": "Terminal", "command": "winlux-terminal", "icon": "utilities-terminal"},
        {"label": "Gestionnaire des tâches", "command": "winlux-shell-app taskmgr", "icon": "utilities-system-monitor"},
        {"label": "Paramètres", "command": "winlux-shell-app settings", "icon": "preferences-system"},
        {"label": "Explorateur de fichiers", "command": "winlux-shell-app explorer", "icon": "system-file-manager"},
        {"label": "Rechercher", "command": "winlux-start-menu", "icon": "system-search"},
        {"label": "Exécuter", "command": "winlux-run", "icon": "system-run"},
        {"separator": True},
        {"label": "Arrêter ou se déconnecter", "icon": "system-shutdown", "items": [
            {"label": "Verrouiller", "command": "winlux-lock now", "icon": "system-lock-screen"},
            {"label": "Redémarrer", "command": "winlux-power ask reboot", "icon": "system-reboot"},
            {"label": "Arrêter", "command": "winlux-power ask shutdown", "icon": "system-shutdown"},
        ]},
        {"label": "Bureau", "action": "show-desktop", "icon": "user-desktop"},
    ]


def desktop_entries():
    """Menu du bureau (Windows + F10, clic droit sur la racine)."""
    return [
        {"label": "Ouvrir l’Explorateur de fichiers", "command": "winlux-shell-app explorer", "icon": "system-file-manager"},
        {"label": "Fichiers et périphériques", "command": "winlux-system-tools files", "icon": "drive-harddisk"},
        {"label": "Ouvrir le terminal", "command": "winlux-terminal", "icon": "utilities-terminal"},
        {"separator": True},
        {"label": "Coller", "command": "winlux-desktop-action paste", "icon": "edit-paste"},
        {"label": "Nouveau", "icon": "document-new", "items": [
            {"label": "Dossier", "command": "winlux-desktop-action folder", "icon": "folder-new"},
            {"label": "Document texte", "command": "winlux-desktop-action text", "icon": "text-x-generic"},
        ]},
        {"label": "Actualiser", "command": "winlux-desktop-action refresh", "icon": "view-refresh"},
        {"label": "Personnaliser le bureau", "command": "winlux-shell-app settings 21", "icon": "preferences-desktop-wallpaper"},
        {"separator": True},
        {"label": "Écran de veille : tuyaux 3D", "command": "winlux-desktop-action screensaver", "icon": "preferences-desktop-screensaver"},
        {"label": "Réglages de l’écran de veille", "command": "winlux-desktop-action screensaver-settings", "icon": "preferences-desktop-screensaver"},
        {"label": "Paramètres Linux et Windows", "command": "winlux-shell-app settings", "icon": "preferences-system"},
    ]


def translated(entries):
    """Copie des entrées, libellés dans la langue de l'interface."""
    out = []
    for entry in entries:
        entry = dict(entry)
        if "label" in entry: entry["label"] = _t(entry["label"])
        if "items" in entry: entry["items"] = translated(entry["items"])
        out.append(entry)
    return out


def pipe_menu(entries, menu_id):
    """Menu d'openbox (pipe menu) : gardé pour les comptes dont le rc.xml
    appelle encore winlux-quick-link ou winlux-desktop-menu."""
    lines = []
    for n, entry in enumerate(translated(entries)):
        label = html.escape(entry.get("label", ""))
        if entry.get("separator"):
            lines.append('<separator/>')
        elif "items" in entry:
            lines.append(f'<menu id="{menu_id}-{n}" label="{label}">')
            lines.append(pipe_menu(entry["items"], f"{menu_id}-{n}").replace('<openbox_pipe_menu>\n', '').replace('\n</openbox_pipe_menu>', ''))
            lines.append('</menu>')
        elif entry.get("action") == "show-desktop":
            lines.append(f'<item label="{label}"><action name="ToggleShowDesktop"/></item>')
        else:
            lines.append(f'<item label="{label}"><action name="Execute"><command>'
                         f'{html.escape(entry["command"])}</command></action></item>')
    return "\n".join(['<openbox_pipe_menu>', *lines, '</openbox_pipe_menu>'])


def quick_menu():
    """Windows + X, ancien menu d'openbox (comptes non migrés)."""
    print(pipe_menu(quick_entries(), "winlux-quick-link-sub"))
    return 0


def desktop_menu():
    """Menu du bureau, ancien menu d'openbox (comptes non migrés). L'ancien
    root-menu de ~/.config/openbox/menu.xml restait en français (#787)."""
    print(pipe_menu(desktop_entries(), "winlux-desktop-menu-sub"))
    return 0


def show_menu(name):
    """Menu GTK au style de la session (winlux-menu, Forgejo #824) : Windows + X
    au-dessus du bouton Démarrer, le menu du bureau sous le pointeur."""
    entries = {"quick": quick_entries, "desktop": desktop_entries}.get(name)
    if entries is None: return 2
    command = [os.environ.get("WINLUX_MENU", "winlux-menu")]
    if name == "quick":
        size = int(_panel_size())
        try:
            import gi
            gi.require_version("Gdk", "3.0")
            from gi.repository import Gdk
            display = Gdk.Display.get_default()
            monitor = display.get_primary_monitor() or display.get_monitor(0)
            area = monitor.get_geometry()
            left, bottom, width = area.x, area.y + area.height, area.width
        except (ImportError, ValueError, AttributeError):
            left, bottom, width = 0, 768, 1366
        # Petit écart au-dessus de la barre, comme Démarrer.
        if _alignment() == "center":
            command += ["--at", f"{left + width // 2},{bottom - size - 6}", "--anchor", "bottom-center"]
        else:
            command += ["--at", f"{left + 6},{bottom - size - 6}", "--anchor", "bottom-left"]
    try:
        return subprocess.run(command, input=json.dumps({"items": translated(entries())}), text=True).returncode
    except OSError:
        return 1


def menu_position(alignment, size, side="bottom"):
    """Position openbox du menu Windows + X, au-dessus du bouton Démarrer.

    Sans <position>, openbox ouvre le menu sous le pointeur. Un y négatif
    compte depuis le bas de l'écran jusqu'au bas du menu : -TAILLE le pose
    juste au-dessus de la barre. Barre centrée : le bouton Démarrer est au
    début du groupe centré, le menu est centré au-dessus de la barre."""
    if side in ("left", "right"):
        # Barre verticale (#110) : à côté de la barre, au milieu de la hauteur
        # si elle est centrée, en haut sinon. Un x négatif compte depuis la
        # droite de l'écran.
        y = "center" if alignment == "center" else "0"
        return f"<position><x>{size if side == 'left' else -int(size)}</x><y>{y}</y></position>"
    x = "center" if alignment == "center" else "0"
    if side == "top":
        # Barre en haut : sous la barre, un y positif compte depuis le haut.
        return f"<position><x>{x}</x><y>{size}</y></position>"
    return f"<position><x>{x}</x><y>-{size}</y></position>"


def _side():
    """Position de la barre du compte (POSITION de taskbar.conf, #110)."""
    try:
        conf = Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config") / "winlux/taskbar.conf"
        for line in conf.read_text(encoding="utf-8").splitlines():
            if line.startswith("POSITION=") and line[9:].strip() in ("top", "left", "right"): return line[9:].strip()
    except (OSError, UnicodeDecodeError):
        pass
    return "bottom"


def _panel_size():
    # Taille de la barre (Personnalisation) : panel-size d'appearance.json.
    try:
        value = str(json.loads((Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config")
                                / "winlux/appearance.json").read_text(encoding="utf-8")).get("panel-size", "40"))
    except (OSError, ValueError, AttributeError):
        value = "40"
    return value if value.isdigit() and 16 <= int(value) <= 128 else "40"


def _alignment():
    # Alignement propre au compte (#32), à défaut celui du système.
    try:
        conf = Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config") / "winlux/taskbar.conf"
        for line in conf.read_text(encoding="utf-8").splitlines():
            if line.startswith("ALIGN=") and line[6:].strip() in ("left", "center"): return line[6:].strip()
    except (OSError, UnicodeDecodeError):
        pass
    try:
        for line in Path("/etc/winlux/preferences.conf").read_text(encoding="utf-8").splitlines():
            if line.startswith("TASKBAR_ALIGN="): return line.split("=", 1)[1].strip()
    except OSError:
        pass
    return "left"


def place_menu(alignment=None, size=None, config=None):
    """Réécrit la position du menu Windows + X dans le rc.xml du compte
    (copie figée par compte) et recharge openbox si elle a changé."""
    alignment = alignment or _alignment()
    size = size or _panel_size()
    if alignment not in ("left", "center") or not str(size).isdigit(): return 2
    config = Path(config or os.path.expanduser("~/.config/openbox/rc.xml"))
    try:
        text = config.read_text(encoding="utf-8")
    except OSError:
        return 1
    pattern = re.compile(r'(<keybind key="W-x">\s*<action name="ShowMenu">\s*<menu>winlux-quick-link</menu>)'
                         r'\s*(?:<position>.*?</position>)?(\s*</action>)', re.S)
    side = _side()
    updated = pattern.sub(lambda m: m.group(1) + menu_position(alignment, size, side) + m.group(2), text, count=1)
    if updated == text: return 0
    temp = config.with_name(config.name + ".tmp")
    temp.write_text(updated, encoding="utf-8")
    temp.replace(config)
    if os.environ.get("DISPLAY") and shutil.which("openbox"):
        try:
            subprocess.run(["openbox", "--reconfigure"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=10)
        except (OSError, subprocess.SubprocessError):
            pass
    return 0


def main(argv):
    if len(argv) == 1: return run_dialog()
    if len(argv) == 2 and argv[1] == "menu": return quick_menu()
    if len(argv) == 2 and argv[1] == "desktop-menu": return desktop_menu()
    if len(argv) == 3 and argv[1] == "show-menu": return show_menu(argv[2])
    if 2 <= len(argv) <= 4 and argv[1] == "place-menu": return place_menu(*argv[2:])
    if len(argv) == 3 and argv[1] == "resolve":
        command = resolve(argv[2])
        if command is None: return 1
        print(" ".join(shlex.quote(part) for part in command))
        return 0
    print(__doc__.strip().split("\n\n")[1], file=sys.stderr)
    return 2


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
