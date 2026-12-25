#!/usr/bin/python3
"""Seed native desktop defaults once; retain personal configuration afterwards."""
from pathlib import Path
import json
import os
import re
import shutil
import subprocess
import pwd
import grp
import sys
import xml.etree.ElementTree as ET
# Période des greffons genmon servis par winlux-tray serve, en ms (#381) : le
# service les fait relire sur changement, la période est un filet de sûreté.
SERVED_PERIOD = 60000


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
    return code if code in ("fr", "en", "es", "de") else "fr"


_LANG = _interface_lang()
_COL = {"en": 0, "es": 1, "de": 2}

# Texte français -> (anglais, espagnol, allemand).
_TR = {
    'Configuration Openbox personnalisée illisible : migration des raccourcis ignorée.': ('Custom Openbox configuration unreadable: shortcut migration skipped.', 'Configuración personalizada de Openbox ilegible: se omite la migración de los atajos.', 'Benutzerdefinierte Openbox-Konfiguration nicht lesbar: Übernahme der Tastenkürzel übersprungen.'),
    'Bureau {n}': ('Desktop {n}', 'Escritorio {n}', 'Desktop {n}'),
}


def _t(text):
    """Texte dans la langue de l'interface (le français sert de clé)."""
    row = _TR.get(text)
    return row[_COL[_LANG]] if row and _LANG in _COL else text


def _append_account_line(path, line, mode):
    """Ajoute une ligne par fichier temporaire + fsync + rename, sous le
    verrou /etc/.pwd.lock que prennent useradd, passwd et chpasswd (lckpwdf),
    puis fsync du dossier pour que le rename survive à une coupure (#399)."""
    import fcntl
    target = Path(path)
    lock = os.open(str(target.parent / ".pwd.lock"), os.O_WRONLY | os.O_CREAT, 0o600)
    try:
        fcntl.lockf(lock, fcntl.LOCK_EX)
        _append_locked(target, line, mode)
    finally:
        os.close(lock)


def _append_locked(target, line, mode):
    try:
        text = target.read_text(encoding="utf-8", errors="surrogateescape")
        info = target.stat()
        mode, owner, group = info.st_mode & 0o7777, info.st_uid, info.st_gid
    except OSError:
        text, owner, group = "", 0, 0
    if text and not text.endswith("\n"):
        text += "\n"
    temporary = target.with_name(f".{target.name}.winlux-{os.getpid()}")
    with open(temporary, "w", encoding="utf-8", errors="surrogateescape") as stream:
        stream.write(text + line)
        stream.flush()
        os.fsync(stream.fileno())
    os.chown(temporary, owner, group)
    os.chmod(temporary, mode)
    os.rename(temporary, target)
    directory = os.open(str(target.parent), os.O_RDONLY)
    try:
        os.fsync(directory)
    finally:
        os.close(directory)


def ensure_system_account(name, first_uid, comment, home):
    """Compte système « name » créé par useradd/groupadd (verrous, shadow,
    nss cohérents) ; /etc/passwd n'est complété à la main qu'en leur absence
    ou s'ils échouent. Rien n'est écrit si le compte existe déjà ; un groupe
    du même nom déjà présent (création interrompue) est réutilisé, et l'UID
    choisi est libre à la fois comme UID et comme GID."""
    try: return pwd.getpwnam(name)
    except KeyError: pass
    used = {entry.pw_uid for entry in pwd.getpwall()} | {entry.gr_gid for entry in grp.getgrall()}
    try:
        gid = grp.getgrnam(name).gr_gid
    except KeyError:
        gid = None
    if gid is not None and gid not in {entry.pw_uid for entry in pwd.getpwall()}:
        uid = gid
    else:
        uid = first_uid
        while uid in used: uid += 1
    if shutil.which("groupadd") and shutil.which("useradd"):
        try:
            if gid is None:
                subprocess.run(["groupadd", "--gid", str(uid), name], check=True)
                gid = uid
            subprocess.run(["useradd", "--system", "--uid", str(uid), "--gid", str(gid), "--no-create-home",
                            "--home-dir", home, "--shell", "/bin/false", "--comment", comment, name], check=True)
            return pwd.getpwnam(name)
        except (subprocess.CalledProcessError, OSError, KeyError) as error:
            print(f"winlux-native-config : useradd {name} : {error} ; ajout direct", file=sys.stderr)
            try: gid = grp.getgrnam(name).gr_gid
            except KeyError: gid = None
    if gid is None:
        gid = uid
        _append_account_line("/etc/group", f"{name}:x:{gid}:\n", 0o644)
    _append_account_line("/etc/passwd", f"{name}:!:{uid}:{gid}:{comment}:{home}:/bin/false\n", 0o644)
    return pwd.getpwnam(name)


def ensure_account_or_log(name, first_uid, comment, home):
    """Compte annexe : un échec est journalisé, il ne bloque jamais la session."""
    try:
        return ensure_system_account(name, first_uid, comment, home)
    except Exception as error:
        print(f"winlux-native-config : compte {name} impossible ({error}) ; suite sans lui", file=sys.stderr)
        return None


if os.geteuid() == 0:
    # Fichiers de comptes abîmés par un arrêt brutal : réparés d'abord
    # (l'init le fait aussi ; ici pour une session lancée autrement).
    if shutil.which("winlux-accounts-repair"):
        subprocess.run(["winlux-accounts-repair"], check=False)
    bus_user = ensure_account_or_log("messagebus", 990, "D-Bus", "/nonexistent")
    helper=Path("/usr/lib/dbus-1.0/dbus-daemon-launch-helper")
    if bus_user and helper.is_file():
        os.chown(helper,0,bus_user.pw_gid)
        helper.chmod(0o4754)
    policy_user = ensure_account_or_log("polkitd", 980, "PolicyKit", "/nonexistent")
    policy_state=Path("/var/lib/polkit-1")
    policy_state.mkdir(parents=True,exist_ok=True)
    if policy_user:
        os.chown(policy_state,policy_user.pw_uid,policy_user.pw_gid)
    policy_state.chmod(0o700)
    # Comptes que créent les scripts des paquets (absents : paquets extraits
    # sans postinst) : dnsmasq du point d'accès sans fil mobile et OpenVPN de
    # NetworkManager quittent root pour eux (#660).
    ensure_account_or_log("dnsmasq", 970, "dnsmasq", "/var/lib/misc")
    ensure_account_or_log("nm-openvpn", 975, "NetworkManager OpenVPN", "/var/lib/openvpn/chroot")
    for directory in ("/var/lib/NetworkManager","/var/lib/bluetooth","/var/lib/udisks2","/etc/NetworkManager/dnsmasq-shared.d"):
        Path(directory).mkdir(parents=True,exist_ok=True)
    saver = ensure_account_or_log("winlux-saver", 1002, "Winlux screensaver", "/home/winlux-saver")
    if saver:
        directory = Path(saver.pw_dir)
        directory.mkdir(parents=True, exist_ok=True)
        directory.chmod(0o700)
        os.chown(directory, saver.pw_uid, saver.pw_gid)

home = Path.home()
# WINLUX_NATIVE_SOURCE : dossier du dépôt pour les tests (test-campaign.py).
source = Path(os.environ.get("WINLUX_NATIVE_SOURCE", "/usr/share/winlux/native"))
reset_panel = "--reset-panel" in sys.argv
for path in (source / "config").rglob("*"):
    if path.is_file():
        target = home / ".config" / path.relative_to(source / "config")
        target.parent.mkdir(parents=True, exist_ok=True)
        if not target.exists() or (reset_panel and path.name == "xfce4-panel.xml"):
            shutil.copyfile(path, target)


def migrate_picom(shipped, target):
    """Remplace un picom.conf livré par une version précédente de Winlux.

    Les fenêtres agrandies gardaient leurs coins arrondis et laissaient voir le
    fond d'écran aux quatre coins (#582) : la règle _WINLUX_MAXIMIZED manquait.
    Les fenêtres GTK à décorations côté client avaient une double ombre (#583) :
    la règle _WINLUX_CSD manquait. Un picom.conf personnel (qui ne commence pas par l'en-tête Winlux) est
    toujours laissé tel quel.
    """
    try:
        current = target.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        return
    outdated = "_WINLUX_MAXIMIZED" not in current or "_WINLUX_CSD" not in current
    if current.startswith("# Compositeur de la session Winlux") and outdated and shipped.is_file():
        shutil.copyfile(shipped, target)


migrate_picom(source / "config/picom/picom.conf", home / ".config/picom/picom.conf")
# Raccourcis clavier : xfsettingsd applique ceux d'XFCE et les saisit avant
# openbox. Windows+E ouvrait Thunar sur « / », Windows+R/P et Ctrl+Alt+L
# visaient des programmes absents de l'image. Une valeur restée celle d'XFCE
# devient l'équivalent Winlux ; un choix personnel est conservé.
XFCE_SHORTCUTS = {
    "<Super>e": ("thunar", "winlux-shell-app explorer"),
    "<Primary><Alt>f": ("thunar", "winlux-shell-app explorer"),
    "<Super>r": ("xfce4-appfinder -c", "winlux-run"),
    "<Alt>F1": ("xfce4-popup-applicationsmenu", "winlux-start-menu"),
    "<Alt>F2": ("xfce4-appfinder --collapsed", "winlux-start-menu"),
    "<Alt>F3": ("xfce4-appfinder", "winlux-start-menu"),
    "<Super>p": ("xfce4-display-settings --minimal", "winlux-shell-app settings 8"),
    "XF86Display": ("xfce4-display-settings --minimal", "winlux-shell-app settings 8"),
    "<Primary><Alt>l": ("xflock4", "winlux-lock now"),
    "<Primary><Alt>Delete": ("xfce4-session-logout", "winlux-system-tools tasks"),
    "<Primary><Shift>Escape": ("xfce4-taskmanager", "winlux-system-tools tasks"),
    "Print": ("xfce4-screenshooter", None),
    "<Alt>Print": ("xfce4-screenshooter -w", None),
    "<Shift>Print": ("xfce4-screenshooter -r", None),
    "<Alt><Super>s": ("orca", None),
    # Ctrl+Alt+T est tenu par openbox (actif dès l'apparition du bureau).
    "<Primary><Alt>t": ("exo-open --launch TerminalEmulator", None),
}


# Valeurs livrées par une version précédente de Winlux, remplacées elles aussi :
# Windows + R ouvrait le menu Démarrer avant la boîte Exécuter (#474).
PREVIOUS_SHORTCUTS = {"<Super>r": "winlux-start-menu"}


def winlux_shortcuts(path):
    """Remplace dans le canal xfce4-keyboard-shortcuts les commandes XFCE par défaut."""
    try:
        tree = ET.parse(path) if path.is_file() else ET.ElementTree(ET.Element("channel", {"name": "xfce4-keyboard-shortcuts", "version": "1.0"}))
    except (ET.ParseError, OSError):
        return
    root = tree.getroot()

    def child(parent, name):
        found = next((item for item in parent if item.get("name") == name), None)
        if found is None:
            found = ET.SubElement(parent, "property", {"name": name, "type": "empty"})
        return found

    custom = child(child(root, "commands"), "custom")
    existing = {item.get("name"): item for item in custom}
    if len(existing) <= 1:
        # Canal pas encore créé par xfsettingsd : sans liste personnelle, il
        # recopierait les défauts d'XFCE ; garder ceux qui restent utiles.
        for key, command in (("<Primary>Escape", "xfdesktop --menu"),
                             ("<Primary><Alt>Escape", "xkill"), ("XF86WWW", "exo-open --launch WebBrowser"),
                             ("HomePage", "exo-open --launch WebBrowser"), ("XF86Mail", "exo-open --launch MailReader")):
            if key not in existing:
                existing[key] = ET.SubElement(custom, "property", {"name": key, "type": "string", "value": command})
        for key, (_, command) in XFCE_SHORTCUTS.items():
            if command and key not in existing:
                existing[key] = ET.SubElement(custom, "property", {"name": key, "type": "string", "value": command})
    changed = not path.is_file()
    for key, (stock, command) in XFCE_SHORTCUTS.items():
        item = existing.get(key)
        if item is None or item.get("value") not in (stock, PREVIOUS_SHORTCUTS.get(key)):
            continue
        if item.get("value") == command:
            continue
        if command is None:
            custom.remove(item)
        else:
            item.set("value", command)
            for extra in list(item):
                item.remove(extra)
        changed = True
    override = existing.get("override")
    if override is None:
        ET.SubElement(custom, "property", {"name": "override", "type": "bool", "value": "true"})
        changed = True
    if changed:
        path.parent.mkdir(parents=True, exist_ok=True)
        temporary = path.with_name(path.name + ".tmp")
        tree.write(temporary, encoding="UTF-8", xml_declaration=True)
        temporary.replace(path)


winlux_shortcuts(home / ".config/xfce4/xfconf/xfce-perchannel-xml/xfce4-keyboard-shortcuts.xml")
# Système installé : le lanceur « Installer Winlux » copié depuis le live
# restait sur le bureau.
if Path("/etc/winlux/install-config.json").is_file():
    try:
        (home / "Bureau/winlux-installer.desktop").unlink()
    except OSError:
        pass
# Corbeille vide d'un nouveau profil : sans ces dossiers (créés d'habitude au
# premier envoi), l'Explorateur affichait « Ce dossier est introuvable ».
for directory in ("files", "info"):
    trash = home / ".local/share/Trash" / directory
    trash.mkdir(parents=True, exist_ok=True)
(home / ".local/share/Trash").chmod(0o700)
# Zone de notification des programmes Windows (Shell_NotifyIcon) : ajoutée une
# fois aux panneaux déjà configurés, juste avant les icônes réseau/son/batterie.
panel_config = home / ".config/xfce4/xfconf/xfce-perchannel-xml/xfce4-panel.xml"
if panel_config.is_file():
    try:
        tree = ET.parse(panel_config)
        root = tree.getroot()
        plugins = next((item for item in root if item.get("name") == "plugins"), None)
        panel = next((item for top in root if top.get("name") == "panels" for item in top if item.get("name") == "panel-1"), None)
        ids = next((item for item in panel if item.get("name") == "plugin-ids"), None) if panel is not None else None
        if plugins is not None and ids is not None and not any(item.get("value") == "systray" for item in plugins):
            used = [int(item.get("name")[7:]) for item in plugins if (item.get("name") or "").startswith("plugin-") and item.get("name")[7:].isdigit()]
            number = max(used + [0]) + 1
            tray = ET.SubElement(plugins, "property", {"name": f"plugin-{number}", "type": "string", "value": "systray"})
            ET.SubElement(tray, "property", {"name": "square-icons", "type": "bool", "value": "true"})
            ET.SubElement(tray, "property", {"name": "icon-size", "type": "uint", "value": "16"})
            genmon = {item.get("name")[7:] for item in plugins if item.get("value") == "genmon"}
            values = list(ids)
            position = next((index for index, item in enumerate(values) if item.get("value") in genmon), len(values) - 1 if values else 0)
            ids.insert(position, ET.Element("value", {"type": "int", "value": str(number)}))
            tree.write(panel_config, encoding="UTF-8", xml_declaration=True)
    except (ET.ParseError, OSError, ValueError, TypeError):
        pass
# Icône nm-applet masquée : elle doublait l'icône réseau Winlux, en anglais.
# nm-applet reste lancé pour demander les mots de passe Wi-Fi.
if panel_config.is_file():
    try:
        tree = ET.parse(panel_config)
        plugins = next((item for item in tree.getroot() if item.get("name") == "plugins"), None)
        changed = False
        for plugin in list(plugins) if plugins is not None else []:
            if plugin.get("value") != "systray":
                continue
            hidden = next((item for item in plugin if item.get("name") == "hidden-items"), None)
            if hidden is None:
                hidden = ET.SubElement(plugin, "property", {"name": "hidden-items", "type": "array"})
            if not any(value.get("value") == "nm-applet" for value in hidden):
                ET.SubElement(hidden, "value", {"type": "string", "value": "nm-applet"})
                changed = True
        if changed:
            tree.write(panel_config, encoding="UTF-8", xml_declaration=True)
    except (ET.ParseError, OSError):
        pass
# Horloge : le greffon « clock » d'XFCE prenait la couleur de texte du thème
# (gris foncé en Adwaita clair, illisible sur la barre noire) et ouvrait un
# calendrier GTK brut. Il devient un genmon winlux-clock (texte clair fixé,
# clic = calendrier et notifications façon Windows 11), même numéro de greffon
# pour que winlux-control align-left/center garde l'ordre de la barre.
if panel_config.is_file():
    try:
        tree = ET.parse(panel_config)
        plugins = next((item for item in tree.getroot() if item.get("name") == "plugins"), None)
        changed = False
        for plugin in list(plugins) if plugins is not None else []:
            name = plugin.get("name") or ""
            if plugin.get("value") != "clock" or not name[7:].isdigit():
                continue
            plugin.set("value", "genmon")
            for child in list(plugin):
                plugin.remove(child)
            for key, kind, value in [("command", "string", "/usr/bin/winlux-clock"), ("use-label", "bool", "false"),
                                     ("text", "string", ""), ("update-period", "int", "2000"),
                                     ("font", "string", "DejaVu Sans 10")]:
                ET.SubElement(plugin, "property", {"name": key, "type": kind, "value": value})
            rc = home / ".config/xfce4/panel" / f"genmon-{name[7:]}.rc"
            rc.parent.mkdir(parents=True, exist_ok=True)
            rc.write_text("Command=/usr/bin/winlux-clock\nUseLabel=0\nText=\nUpdatePeriod=2000\nFont=DejaVu Sans 10\n", encoding="utf-8")
            changed = True
        if changed:
            tree.write(panel_config, encoding="UTF-8", xml_declaration=True)
    except (ET.ParseError, OSError, ValueError, TypeError):
        pass
# Couleurs de la barre (bloc « Winlux panel » de gtk.css) : remis à jour à
# chaque session, le reste du fichier (personnalisation) n'est pas touché.
panel_css_source = source / "config/gtk-3.0/gtk.css"
panel_css = home / ".config/gtk-3.0/gtk.css"
if panel_css_source.is_file() and panel_css.is_file():
    try:
        start, end = "/* Winlux panel */", "/* End Winlux panel */"
        shipped = panel_css_source.read_text(encoding="utf-8")
        if start in shipped and end in shipped:
            block = shipped[shipped.index(start):shipped.index(end) + len(end)]
            current = panel_css.read_text(encoding="utf-8")
            if start in current and end in current[current.index(start):]:
                updated = current[:current.index(start)] + block + current[current.index(end, current.index(start)) + len(end):]
            else:
                updated = current.rstrip("\n") + "\n" + block + "\n"
            if updated != current:
                temporary = panel_css.with_suffix(".css.tmp")
                temporary.write_text(updated, encoding="utf-8")
                temporary.replace(panel_css)
    except (OSError, UnicodeDecodeError, ValueError):
        pass
# Barre « Petite » (#58) : le bloc compact de winlux-personalize (boutons sans
# marge verticale) suit la taille enregistrée, avant le lancement de la barre.
if panel_css.is_file():
    try:
        size = str(json.loads((home / ".config/winlux/appearance.json").read_text(encoding="utf-8")).get("panel-size", ""))
    except (OSError, UnicodeDecodeError, ValueError, AttributeError):
        size = ""
    try:
        start, end = "/* Winlux compact panel */", "/* End Winlux compact panel */"
        current = panel_css.read_text(encoding="utf-8")
        updated = re.sub(r"\n?" + re.escape(start) + r".*?" + re.escape(end) + r"\n?", "\n", current, flags=re.S).rstrip("\n")
        if size == "32":
            updated += "\n" + start + "\n.xfce4-panel button { margin-top: 0; margin-bottom: 0; padding-top: 0; padding-bottom: 0; } .xfce4-panel label { font-size: 8pt; }\n" + end
        updated += "\n"
        if updated != current:
            temporary = panel_css.with_suffix(".css.tmp")
            temporary.write_text(updated, encoding="utf-8")
            temporary.replace(panel_css)
    except (OSError, UnicodeDecodeError):
        pass
# xfce4-genmon-plugin 4.2+ (Ubuntu 26.04) lit sa configuration dans xfconf
# (/plugins/plugin-N/command...) et ignore les anciens genmon-N.rc : sans ces
# propriétés, les icônes réseau, son, batterie et notifications de la barre
# des tâches restent vides. Reporter chaque genmon-N.rc une fois.
if panel_config.is_file():
    try:
        tree = ET.parse(panel_config)
        plugins = next((item for item in tree.getroot() if item.get("name") == "plugins"), None)
        changed = False
        for plugin in list(plugins) if plugins is not None else []:
            name = plugin.get("name") or ""
            if plugin.get("value") != "genmon" or not name[7:].isdigit():
                continue
            if any(child.get("name") == "command" for child in plugin):
                continue
            rc = home / ".config/xfce4/panel" / f"genmon-{name[7:]}.rc"
            if not rc.is_file():
                continue
            values = dict(line.split("=", 1) for line in rc.read_text(encoding="utf-8").splitlines() if "=" in line)
            if not values.get("Command"):
                continue
            for key, kind, value in [("command", "string", values["Command"]),
                                     ("use-label", "bool", "true" if values.get("UseLabel") == "1" else "false"),
                                     ("text", "string", values.get("Text", "")),
                                     ("update-period", "int", str(int(values.get("UpdatePeriod", "3000") or 3000))),
                                     ("font", "string", values.get("Font", "DejaVu Sans 10"))]:
                ET.SubElement(plugin, "property", {"name": key, "type": kind, "value": value})
            changed = True
        if changed:
            tree.write(panel_config, encoding="UTF-8", xml_declaration=True)
    except (ET.ParseError, OSError, ValueError, TypeError):
        pass
# Greffons servis par winlux-tray serve (#381) : il les fait relire dès que
# leur sortie change, la période de genmon n'est plus qu'un filet de sûreté.
# Avec 2 à 5 s, genmon redécodait leur image (glycin) sans arrêt : environ
# 9 % d'un cœur pour une barre immobile. Les barres déjà configurées passent
# à la période longue ; une période déjà plus longue est gardée.
SERVED_KINDS = ("balance", "status", "search", "notifications", "osk")


def served_periods(panel_config, rc_folder):
    """Période longue pour les greffons servis ; vrai si quelque chose a changé."""
    if not panel_config.is_file():
        return False
    changed = False
    try:
        tree = ET.parse(panel_config)
        plugins = next((item for item in tree.getroot() if item.get("name") == "plugins"), None)
        for plugin in list(plugins) if plugins is not None else []:
            name = plugin.get("name") or ""
            if plugin.get("value") != "genmon" or not name[7:].isdigit():
                continue
            command = next((child.get("value") for child in plugin if child.get("name") == "command"), "") or ""
            words = command.split()
            if len(words) != 2 or not words[0].endswith("/winlux-tray") or words[1] not in SERVED_KINDS:
                continue
            period = next((child for child in plugin if child.get("name") == "update-period"), None)
            if period is None:
                ET.SubElement(plugin, "property", {"name": "update-period", "type": "int", "value": str(SERVED_PERIOD)})
                changed = True
            elif int(period.get("value") or 0) < SERVED_PERIOD:
                period.set("value", str(SERVED_PERIOD))
                changed = True
            rc = rc_folder / f"genmon-{name[7:]}.rc"
            if rc.is_file():
                text = rc.read_text(encoding="utf-8")
                updated = re.sub(r"^UpdatePeriod=(\d*)$",
                                 lambda match: match.group(0) if int(match.group(1) or 0) >= SERVED_PERIOD
                                 else f"UpdatePeriod={SERVED_PERIOD}", text, flags=re.M)
                if updated != text:
                    rc.write_text(updated, encoding="utf-8")
                    changed = True
        if changed:
            tree.write(panel_config, encoding="UTF-8", xml_declaration=True)
    except (ET.ParseError, OSError, ValueError, TypeError, UnicodeDecodeError):
        pass
    return changed


served_periods(panel_config, home / ".config/xfce4/panel")
# Barre des tâches : un bouton par fenêtre. Regroupées, deux fenêtres de
# l'Explorateur ne se rouvraient plus d'un clic (menu de choix à la place).
# Migration unique du réglage livré auparavant.
grouping_marker = home / ".config/winlux/taskbar-ungrouped"
if panel_config.is_file() and not grouping_marker.exists():
    try:
        tree = ET.parse(panel_config)
        plugins = next((item for item in tree.getroot() if item.get("name") == "plugins"), None)
        for plugin in list(plugins) if plugins is not None else []:
            if plugin.get("value") != "tasklist": continue
            for child in plugin:
                if child.get("name") == "grouping" and child.get("value") == "1":
                    child.set("value", "0")
        tree.write(panel_config, encoding="UTF-8", xml_declaration=True)
        grouping_marker.parent.mkdir(parents=True, exist_ok=True)
        grouping_marker.touch()
    except (ET.ParseError, OSError):
        pass
# Barre des tâches comme Windows 11 (#459, #461) : boutons « Rechercher » et
# « Vue des tâches » juste après Démarrer, et seulement les fenêtres du bureau virtuel en cours. Écrit
# avant le lancement de la barre (un xfce4-panel lancé ne charge pas un greffon
# ajouté ensuite) ; une seule fois, pour qu'un bouton retiré ne revienne pas.
TASKBAR_BUTTONS = (("search", "/usr/share/applications/winlux-search.desktop"),
                   ("taskview", "/usr/share/applications/winlux-taskview.desktop"))


def add_taskbar_buttons(panel_config, marker_folder):
    """Ajoute les boutons livrés après Démarrer (greffon 1) ; numéros libres de 14 à 29."""
    if not panel_config.is_file(): return False
    try:
        tree = ET.parse(panel_config)
        root = tree.getroot()
        plugins = next((item for item in root if item.get("name") == "plugins"), None)
        panel = next((item for top in root if top.get("name") == "panels" for item in top if item.get("name") == "panel-1"), None)
        ids = next((item for item in panel if item.get("name") == "plugin-ids"), None) if panel is not None else None
        if plugins is None or ids is None: return False
        changed = False
        for name, desktop in TASKBAR_BUTTONS:
            marker = marker_folder / f"taskbar-{name}-added"
            if marker.exists(): continue
            present = any(value.get("value") == desktop for plugin in plugins for items in plugin
                          if items.get("name") == "items" for value in items)
            # Depuis #703, la recherche est un genmon `winlux-tray search`.
            present = present or (name == "search" and any(
                child.get("name") == "command" and (child.get("value") or "").endswith("winlux-tray search")
                for plugin in plugins for child in plugin))
            if not present:
                used = {item.get("name") for item in plugins}
                number = next((n for n in range(14, 30) if f"plugin-{n}" not in used), None)
                if number is None: continue
                launcher = ET.SubElement(plugins, "property", {"name": f"plugin-{number}", "type": "string", "value": "launcher"})
                items = ET.SubElement(launcher, "property", {"name": "items", "type": "array"})
                ET.SubElement(items, "value", {"type": "string", "value": desktop})
                ET.SubElement(launcher, "property", {"name": "show-label", "type": "bool", "value": "false"})
                values = [item.get("value") for item in ids]
                position = values.index("1") + 1 if "1" in values else 0
                # Dans l'ordre de Windows 11 : Démarrer, Rechercher, Vue des tâches.
                earlier = [desktop for other, desktop in TASKBAR_BUTTONS[:[n for n, _ in TASKBAR_BUTTONS].index(name)]]
                for index, value in enumerate(values):
                    plugin = next((item for item in plugins if item.get("name") == f"plugin-{value}"), None)
                    shown = [entry.get("value") for items in (plugin if plugin is not None else []) if items.get("name") == "items" for entry in items]
                    if any(item in earlier for item in shown): position = max(position, index + 1)
                ids.insert(position, ET.Element("value", {"type": "int", "value": str(number)}))
                changed = True
            marker_folder.mkdir(parents=True, exist_ok=True)
            marker.touch()
        workspaces_marker = marker_folder / "taskbar-current-desktop"
        if not workspaces_marker.exists():
            for plugin in plugins:
                if plugin.get("value") != "tasklist": continue
                for child in plugin:
                    if child.get("name") == "all-workspaces" and child.get("value") == "true":
                        child.set("value", "false")
                        changed = True
            marker_folder.mkdir(parents=True, exist_ok=True)
            workspaces_marker.touch()
        if changed:
            temporary = panel_config.with_name(panel_config.name + ".tmp")
            tree.write(temporary, encoding="UTF-8", xml_declaration=True)
            temporary.replace(panel_config)
        return changed
    except (ET.ParseError, OSError, ValueError, TypeError):
        return False


add_taskbar_buttons(panel_config, home / ".config/winlux")


# Barre des tâches redessinée (#703), une fois par compte, avant le lancement
# de la barre (un xfce4-panel lancé ne charge pas un greffon modifié) et dans
# l'ordre exact que produit `winlux-control align-*`, pour que la remise en
# ordre de l'ouverture de session ne relance pas la barre :
# - réseau, son et batterie : un seul genmon `winlux-tray status` (celui du
#   réseau), ceux du son et de la batterie disparaissent ;
# - le lanceur « Rechercher » devient le genmon `winlux-tray search` (zone de
#   recherche ou loupe, au choix dans Personnalisation) ;
# - l'heure passe avant la cloche, comme Windows 11.
def _plugin_command(plugin, rc_folder):
    command = next((child.get("value") for child in plugin if child.get("name") == "command"), None)
    if command is None:
        rc = rc_folder / f"genmon-{(plugin.get('name') or '')[7:]}.rc"
        try:
            command = next((line[8:] for line in rc.read_text(encoding="utf-8").splitlines() if line.startswith("Command=")), None)
        except (OSError, UnicodeDecodeError):
            command = None
    return command or ""


def _set_genmon(plugin, rc_folder, command, period):
    plugin.set("value", "genmon")
    for child in list(plugin):
        plugin.remove(child)
    for key, kind, value in [("command", "string", command), ("use-label", "bool", "false"), ("text", "string", ""),
                             ("update-period", "int", str(period)), ("font", "string", "DejaVu Sans 10")]:
        ET.SubElement(plugin, "property", {"name": key, "type": kind, "value": value})
    rc = rc_folder / f"genmon-{(plugin.get('name') or '')[7:]}.rc"
    rc_folder.mkdir(parents=True, exist_ok=True)
    rc.write_text(f"Command={command}\nUseLabel=0\nText=\nUpdatePeriod={period}\nFont=DejaVu Sans 10\n", encoding="utf-8")


def redesign_taskbar(panel_config, marker_folder, rc_folder):
    """Migration unique de la barre (#703) ; True si le fichier a changé."""
    marker = marker_folder / "taskbar-703"
    if marker.exists() or not panel_config.is_file():
        return False
    try:
        tree = ET.parse(panel_config)
        root = tree.getroot()
        plugins = next((item for item in root if item.get("name") == "plugins"), None)
        panel = next((item for top in root if top.get("name") == "panels" for item in top if item.get("name") == "panel-1"), None)
        ids = next((item for item in panel if item.get("name") == "plugin-ids"), None) if panel is not None else None
        if plugins is None or ids is None:
            return False
        changed, removed = False, set()
        clock = bell = None
        for plugin in list(plugins):
            name = plugin.get("name") or ""
            number = name[7:]
            if not number.isdigit():
                continue
            if plugin.get("value") == "genmon":
                command = _plugin_command(plugin, rc_folder)
                if command.endswith("winlux-tray network"):
                    _set_genmon(plugin, rc_folder, "/usr/bin/winlux-tray status", SERVED_PERIOD)
                    changed = True
                elif command.endswith("winlux-tray audio") or command.endswith("winlux-tray battery"):
                    plugins.remove(plugin)
                    removed.add(number)
                    try:
                        (rc_folder / f"genmon-{number}.rc").unlink()
                    except OSError:
                        pass
                    changed = True
                elif command.endswith("winlux-tray notifications"):
                    bell = number
                elif "winlux-clock" in command:
                    clock = number
            elif plugin.get("value") == "launcher":
                items = [entry.get("value") or "" for child in plugin if child.get("name") == "items" for entry in child]
                if any(item.endswith("winlux-search.desktop") for item in items):
                    _set_genmon(plugin, rc_folder, "/usr/bin/winlux-tray search", SERVED_PERIOD)
                    changed = True
        for value in list(ids):
            if value.get("value") in removed:
                ids.remove(value)
        values = [value.get("value") for value in ids]
        if bell in values and clock in values and values.index(clock) == values.index(bell) + 1:
            position = values.index(bell)
            second = list(ids)[position + 1]
            ids.remove(second)
            ids.insert(position, second)
            changed = True
        if changed:
            temporary = panel_config.with_name(panel_config.name + ".tmp")
            tree.write(temporary, encoding="UTF-8", xml_declaration=True)
            temporary.replace(panel_config)
        marker_folder.mkdir(parents=True, exist_ok=True)
        marker.touch()
        return changed
    except (ET.ParseError, OSError, ValueError, TypeError):
        return False


redesign_taskbar(panel_config, home / ".config/winlux", home / ".config/xfce4/panel")


# Repère du bloc de droite (#2467) : genmon 46 d'un pixel juste après le
# séparateur 8, posé avant le lancement de la barre et dans l'ordre exact de
# `winlux-control align-*` (sans quoi la remise en ordre de l'ouverture de
# session relancerait la barre). Le bloc de droite commence souvent par un
# greffon interne sans fenêtre X (bouton de l'assistant) : sans ce repère, le
# contrepoids ne le mesurait pas et le groupe centré tombait à gauche. Barre
# classique seulement (3 suivi du contrepoids 13) ; la flottante n'en a pas.
def add_balance_edge(panel_config, rc_folder):
    """Ajoute le repère 46 après le séparateur 8 ; True si le fichier a changé."""
    if not panel_config.is_file():
        return False
    try:
        tree = ET.parse(panel_config)
        root = tree.getroot()
        plugins = next((item for item in root if item.get("name") == "plugins"), None)
        panel = next((item for top in root if top.get("name") == "panels" for item in top if item.get("name") == "panel-1"), None)
        ids = next((item for item in panel if item.get("name") == "plugin-ids"), None) if panel is not None else None
        if plugins is None or ids is None:
            return False
        values = [value.get("value") for value in ids]
        if "46" in values or "3" not in values or "8" not in values or values[values.index("3") + 1:values.index("3") + 2] != ["13"]:
            return False
        if not any(plugin.get("name") == "plugin-46" for plugin in plugins):
            _set_genmon(ET.SubElement(plugins, "property", {"name": "plugin-46", "type": "string"}), rc_folder,
                        "/usr/bin/winlux-tray edge", 600000)
        ids.insert(values.index("8") + 1, ET.Element("value", {"type": "int", "value": "46"}))
        temporary = panel_config.with_name(panel_config.name + ".tmp")
        tree.write(temporary, encoding="UTF-8", xml_declaration=True)
        temporary.replace(panel_config)
        return True
    except (ET.ParseError, OSError, ValueError, TypeError):
        return False


add_balance_edge(panel_config, home / ".config/xfce4/panel")


# Couleurs de la barre (#703) : elles vivent dans le thème GTK du compte
# (winlux-personalize), que la barre recharge en direct au passage clair ↔
# sombre. Les anciennes lignes de tête de ~/.config/gtk-3.0/gtk.css (barre
# toujours sombre, priorité utilisateur) passeraient au-dessus : retirées.
LEGACY_PANEL_CSS = (
    ".xfce4-panel { background: #1c1b25; color: #f0edf6; border-top: 1px solid #4a365e; }",
    ".xfce4-panel button { border: 0; border-bottom: 2px solid transparent; border-radius: 3px; margin: 2px; padding: 4px; }",
    ".xfce4-panel button:hover { background: #443350; }",
    ".xfce4-panel button:checked { background: #60467b; border-bottom: 2px solid #c3a2ff; }",
)


def drop_legacy_panel_css(style):
    try:
        text = style.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        return False
    lines = text.split("\n")
    kept = [line for line in lines if line.strip() not in LEGACY_PANEL_CSS]
    if kept == lines:
        return False
    temporary = style.with_suffix(".css.tmp")
    temporary.write_text("\n".join(kept), encoding="utf-8")
    temporary.replace(style)
    return True


def refresh_account_theme(home, personalize):
    """Réécrit le thème Winlux-{dark,light}-N du compte avec la barre à jour."""
    import configparser
    import json
    import runpy
    try:
        config = configparser.ConfigParser(interpolation=None)
        config.read(home / ".config/gtk-3.0/settings.ini")
        name = config.get("Settings", "gtk-theme-name", fallback="")
    except (configparser.Error, OSError):
        return False
    if name not in ("Winlux-dark-1", "Winlux-dark-2", "Winlux-light-1", "Winlux-light-2") or not personalize.is_file():
        return False
    css_path = home / ".local/share/themes" / name / "gtk-3.0/gtk.css"
    try:
        current = css_path.read_text(encoding="utf-8")
        module = runpy.run_path(str(personalize), run_name="winlux_personalize")
        try:
            accent = json.loads((home / ".config/winlux/appearance.json").read_text()).get("accent", "#6a3df0")
        except (OSError, ValueError, AttributeError):
            accent = "#6a3df0"
        dark = name.startswith("Winlux-dark")
        start, end = module["MARKER"], module["END_MARKER"]
        if start not in current or end not in current:
            return False
        block = start + "\n" + module["appearance_css"](dark, accent) + "\n" + end
        updated = current[:current.index(start)] + block + current[current.index(end) + len(end):]
        if updated == current:
            return False
        temporary = css_path.with_suffix(".css.tmp")
        temporary.write_text(updated, encoding="utf-8")
        temporary.replace(css_path)
        return True
    except (OSError, UnicodeDecodeError, ValueError, KeyError, SyntaxError):
        return False


def refresh_openbox_theme(home, personalize, source=Path(os.environ.get("WINLUX_OPENBOX_THEME", "/usr/share/themes/Winlux/openbox-3/themerc"))):
    """Réécrit le thème openbox Winlux-user du compte avec les règles à jour
    (poignée basse aux couleurs du mode, #881). Rien si le compte n'en a pas."""
    import json
    import runpy
    target = home / ".local/share/themes/Winlux-user/openbox-3/themerc"
    if not target.is_file() or not source.is_file() or not personalize.is_file():
        return False
    try:
        appearance = json.loads((home / ".config/winlux/appearance.json").read_text())
    except (OSError, ValueError):
        appearance = {}
    if not isinstance(appearance, dict):
        appearance = {}
    current = target.read_text(encoding="utf-8", errors="replace")
    dark = appearance.get("theme", "dark" if "#242a38" in current.split("window.active.title.bg.color:", 1)[-1][:12]
                          else "light") != "light"
    accent = appearance.get("accent", "#6a3df0")
    try:
        module = runpy.run_path(str(personalize), run_name="winlux_personalize")
        updated = module["openbox_themerc"](source.read_text(encoding="utf-8"), dark, accent)
    except (OSError, UnicodeDecodeError, KeyError, SyntaxError, ValueError):
        return False
    if updated == current:
        return False
    temporary = target.with_suffix(".tmp")
    temporary.write_text(updated, encoding="utf-8")
    temporary.replace(target)
    return True


drop_legacy_panel_css(home / ".config/gtk-3.0/gtk.css")
refresh_openbox_theme(home, Path(os.environ.get("WINLUX_PERSONALIZE", "/usr/bin/winlux-personalize")))
refresh_account_theme(home, Path(os.environ.get("WINLUX_PERSONALIZE", "/usr/bin/winlux-personalize")))
# Migrer uniquement le raccourci livré par Winlux, sans toucher aux raccourcis
# personnalisés. Super_L seul absorbe W-Left/W-Right dans Openbox : la touche
# Windows seule est gérée par winlux-super-key (appui-relâché, #605).
openbox_config = home / ".config/openbox/rc.xml"
# Raccourcis ajoutés après coup : recopiés du rc.xml livré s'ils manquent.
ADDED_KEYS = ("W-C-Left", "W-C-Right", "W-S-Left", "W-S-Right", "W-l", "C-A-t",
              "W-period", "W-semicolon", "W-v", "W-z", "W-Tab", "W-C-d", "W-C-F4", "W-w", "W-c",
              "W-C-t", "W-S-c", "W-S-t", "W-h", "W-C-l", "W-C-S-Left", "W-C-S-Right", "W-i", "W-s", "W-r", "W-x", "W-p",
              "XF86AudioRaiseVolume", "XF86AudioLowerVolume", "XF86AudioMute", "XF86AudioMicMute",
              # Tenus par xfsettingsd jusqu'à son retrait de la session (#839).
              "C-A-l", "C-A-Delete", "C-A-f", "XF86Display", "XF86WWW", "XF86HomePage", "XF86Mail",
              "A-F1", "A-F2", "A-F3", "C-A-Escape")
# Raccourcis livrés autrefois en actions openbox simples (moitiés et quarts
# fixes) : remplacés par l'ancrage et les bureaux virtuels façon Windows 11.
# Un raccourci personnel (une commande Execute) n'est pas touché.
REPLACED_KEYS = ("W-Up", "W-Down", "W-Left", "W-Right", "W-C-Left", "W-C-Right", "W-S-Left", "W-S-Right")
OLD_SNAP_ACTIONS = {"Maximize", "UnmaximizeFull", "MoveResizeTo"}
XFCE_MODIFIERS = {"Primary": "C", "Control": "C", "Ctrl": "C", "Alt": "A", "Super": "W", "Shift": "S", "Meta": "M", "Hyper": "H",
                  "Mod4": "W", "Mod1": "A"}


def openbox_key(accelerator):
    """« <Primary><Alt>x » (GTK, canal d'XFCE) → « C-A-x » (openbox) ; None si illisible."""
    modifiers = re.findall(r"<([^>]+)>", accelerator)
    key = re.sub(r"<[^>]+>", "", accelerator).strip()
    if not key or any(name not in XFCE_MODIFIERS for name in modifiers):
        return None
    order = "CAWSMH"
    letters = sorted({XFCE_MODIFIERS[name] for name in modifiers}, key=order.index)
    return "-".join(letters + [key])


def personal_xfce_shortcuts(channel):
    """Raccourcis personnels du canal xfce4-keyboard-shortcuts (ajoutés par
    l'utilisateur, pas ceux d'XFCE ni de Winlux), en clés openbox."""
    try:
        root = ET.parse(channel).getroot()
    except (ET.ParseError, OSError):
        return {}
    stock = {"xfdesktop --menu", "xkill", "exo-open --launch WebBrowser", "exo-open --launch MailReader"}
    for key, (old, new) in XFCE_SHORTCUTS.items():
        stock.update(value for value in (old, new) if value)
    stock.update(PREVIOUS_SHORTCUTS.values())
    found = {}
    for commands in root.iter("property"):
        if commands.get("name") != "commands":
            continue
        for group in commands:
            if group.get("name") != "custom":
                continue
            for item in group:
                command = (item.get("value") or "").strip()
                key = openbox_key(item.get("name") or "")
                if item.get("type") == "string" and command and key and command not in stock:
                    found[key] = command
    return found


def migrate_openbox(openbox_config, default_rc):
    """Raccourcis et clics livrés par Winlux mis à jour dans un rc.xml existant."""
    if openbox_config.is_file():
        namespace = "http://openbox.org/3.4/rc"
        ET.register_namespace("", namespace)
        try:
            tree = ET.parse(openbox_config)
            keyboard = tree.getroot().find(f"{{{namespace}}}keyboard")
            changed = False
            if keyboard is not None:
                keys = {binding.get("key") for binding in keyboard}
                for key, page in [("C-S-Escape", "tasks"), ("W-a", "quick"), ("W-n", "notifications")]:
                    if key not in keys:
                        binding = ET.SubElement(keyboard, f"{{{namespace}}}keybind", key=key)
                        action = ET.SubElement(binding, f"{{{namespace}}}action", name="Execute")
                        ET.SubElement(action, f"{{{namespace}}}command").text = "winlux-system-tools " + page
                        changed = True
                if default_rc.is_file():
                    defaults = ET.parse(default_rc).getroot().find(f"{{{namespace}}}keyboard")
                    if defaults is not None:
                        # Tout raccourci livré que ce compte n'a encore jamais reçu est
                        # ajouté (touches de luminosité…) ; un raccourci déjà proposé puis
                        # supprimé par l'utilisateur ne revient pas.
                        offered_file = openbox_config.with_name("winlux-raccourcis-proposes.txt")
                        try: offered = set(offered_file.read_text().split())
                        except OSError: offered = set()
                        for binding in defaults:
                            key = binding.get("key")
                            if key and key not in keys and (key in ADDED_KEYS or key not in offered):
                                keyboard.append(ET.fromstring(ET.tostring(binding)))
                                keys.add(key)
                                changed = True
                        shipped_keys = {binding.get("key") for binding in defaults if binding.get("key")}
                        if not shipped_keys <= offered:
                            try: offered_file.write_text("\n".join(sorted(offered | shipped_keys)) + "\n")
                            except OSError: pass
                        shipped = {binding.get("key"): binding for binding in defaults if binding.get("key") in REPLACED_KEYS}
                        for binding in list(keyboard):
                            actions = {action.get("name") for action in binding.findall(f"{{{namespace}}}action")}
                            replacement = shipped.get(binding.get("key"))
                            if replacement is not None and actions and actions <= OLD_SNAP_ACTIONS \
                                    and ET.tostring(binding) != ET.tostring(replacement):
                                keyboard.insert(list(keyboard).index(binding), ET.fromstring(ET.tostring(replacement)))
                                keyboard.remove(binding)
                                changed = True
                for binding in list(keyboard):
                    # Alt+Espace livré autrefois vers le menu de fenêtre : rendu aux
                    # applications (#1168). Une liaison personnelle reste.
                    actions = binding.findall(f"{{{namespace}}}action")
                    if binding.get("key") == "A-space" and len(actions) == 1 and actions[0].get("name") == "ShowMenu" \
                            and actions[0].findtext(f"{{{namespace}}}menu") in ("winlux-window-menu", "client-menu"):
                        keyboard.remove(binding)
                        changed = True
                # Alt+Tab livré autrefois en liste d'Openbox sans style : remplacé
                # par la rangée d'icônes livrée (Forgejo #797). Une liaison
                # personnelle (options, autre action) n'est pas touchée.
                if default_rc.is_file():
                    defaults = ET.parse(default_rc).getroot().find(f"{{{namespace}}}keyboard")
                    shipped = {b.get("key"): b for b in (defaults if defaults is not None else []) if b.get("key") in ("A-Tab", "A-S-Tab")}
                    for binding in list(keyboard):
                        actions = binding.findall(f"{{{namespace}}}action")
                        replacement = shipped.get(binding.get("key"))
                        if replacement is not None and len(actions) == 1 and len(actions[0]) == 0 \
                                and actions[0].get("name") in ("NextWindow", "PreviousWindow"):
                            keyboard.insert(list(keyboard).index(binding), ET.fromstring(ET.tostring(replacement)))
                            keyboard.remove(binding)
                            changed = True
                theme = tree.getroot().find(f"{{{namespace}}}theme")
                if theme is not None and default_rc.is_file():
                    places = {font.get("place") for font in theme.findall(f"{{{namespace}}}font")}
                    default_theme = ET.parse(default_rc).getroot().find(f"{{{namespace}}}theme")
                    for font in (default_theme.findall(f"{{{namespace}}}font") if default_theme is not None else []):
                        if font.get("place") in ("ActiveOnScreenDisplay", "InactiveOnScreenDisplay") and font.get("place") not in places:
                            theme.append(ET.fromstring(ET.tostring(font)))
                            changed = True
                for binding in list(keyboard):
                    commands = binding.findall(f"{{{namespace}}}action/{{{namespace}}}command")
                    if binding.get("key") == "Super_L" and len(commands) == 1 and commands[0].text == "winlux-start-menu":
                        keyboard.remove(binding)
                        changed = True
                # Raccourcis personnels gardés par xfsettingsd, qui ne fait plus
                # partie de la session (#839) : repris une fois dans ce rc.xml,
                # sans remplacer une touche déjà prise.
                carried = openbox_config.with_name("winlux-raccourcis-xfce-repris")
                if not carried.exists():
                    channel = openbox_config.parent.parent / "xfce4/xfconf/xfce-perchannel-xml/xfce4-keyboard-shortcuts.xml"
                    keys = {binding.get("key") for binding in keyboard}
                    for key, command in sorted(personal_xfce_shortcuts(channel).items()):
                        if key in keys:
                            continue
                        binding = ET.SubElement(keyboard, f"{{{namespace}}}keybind", key=key)
                        action = ET.SubElement(binding, f"{{{namespace}}}action", name="Execute")
                        ET.SubElement(action, f"{{{namespace}}}command").text = command
                        keys.add(key)
                        changed = True
                    try: carried.write_text("1\n")
                    except OSError: pass
            # Le clic droit sur le bureau ouvrait toujours le menu d'Openbox, même sur
            # un fichier (ni Renommer ni Supprimer) et le bureau n'avait jamais le
            # clavier : remplacer la liaison livrée par celle d'aujourd'hui.
            mouse = tree.getroot().find(f"{{{namespace}}}mouse")
            desktop = next((item for item in mouse if item.get("name") == "Desktop"), None) if mouse is not None else None
            if desktop is not None and default_rc.is_file() and len(desktop) == 1 and desktop[0].get("button") == "Right" \
                    and desktop[0].findtext(f"{{{namespace}}}action/{{{namespace}}}menu") == "root-menu":
                default_mouse = ET.parse(default_rc).getroot().find(f"{{{namespace}}}mouse")
                position = list(mouse).index(desktop)
                mouse.remove(desktop)
                for context in [item for item in default_mouse if item.get("name") in ("Desktop", "Root")][::-1]:
                    mouse.insert(position, ET.fromstring(ET.tostring(context)))
                changed = True
            # Fenêtre glissée au bord : ancrée par winlux-snap (#460), pas envoyée
            # sur le bureau virtuel voisin (défaut d'openbox : 400 ms).
            if mouse is not None and mouse.find(f"{{{namespace}}}screenEdgeWarpTime") is None:
                warp = ET.Element(f"{{{namespace}}}screenEdgeWarpTime")
                warp.text = "0"
                mouse.insert(0, warp)
                changed = True
            # Clic droit sur le bouton Agrandir : dispositions d'ancrage (Windows + Z).
            maximize = next((item for item in mouse if item.get("name") == "Maximize"), None) if mouse is not None else None
            if maximize is not None and default_rc.is_file() and not any(item.get("button") == "Right" for item in maximize):
                default_mouse = ET.parse(default_rc).getroot().find(f"{{{namespace}}}mouse")
                shipped = next((item for item in default_mouse if item.get("name") == "Maximize"), None)
                for item in (shipped if shipped is not None else []):
                    if item.get("button") == "Right":
                        maximize.append(ET.fromstring(ET.tostring(item)))
                        changed = True
            # Croix et Alt+F4 : « … ne répond pas » si le programme reste ouvert
            # (winlux-close-watch) ; clic droit sur la barre de titre : menu de
            # fenêtre Winlux avec « Forcer la fermeture ».
            if default_rc.is_file():
                default_root = ET.parse(default_rc).getroot()
                default_mouse = default_root.find(f"{{{namespace}}}mouse")
                close = next((item for item in mouse if item.get("name") == "Close"), None) if mouse is not None else None
                shipped_close = next((item for item in default_mouse if item.get("name") == "Close"), None) if default_mouse is not None else None
                if close is not None and shipped_close is not None and "winlux-close-watch" not in ET.tostring(close, encoding="unicode") \
                        and [action.get("name") for action in close.iter(f"{{{namespace}}}action")] == ["Close"]:
                    mouse.insert(list(mouse).index(close), ET.fromstring(ET.tostring(shipped_close)))
                    mouse.remove(close)
                    changed = True
                defaults = default_root.find(f"{{{namespace}}}keyboard")
                shipped_f4 = next((item for item in defaults if item.get("key") == "A-F4"), None) if defaults is not None else None
                for binding in list(keyboard) if keyboard is not None else []:
                    if binding.get("key") == "A-F4" and shipped_f4 is not None \
                            and [action.get("name") for action in binding.findall(f"{{{namespace}}}action")] == ["Close"]:
                        keyboard.insert(list(keyboard).index(binding), ET.fromstring(ET.tostring(shipped_f4)))
                        keyboard.remove(binding)
                        changed = True
                for menu_name in mouse.iter(f"{{{namespace}}}menu") if mouse is not None else []:
                    if menu_name.text == "client-menu":
                        menu_name.text = "winlux-window-menu"
                        changed = True
                # Menu du bureau : l'ancien root-menu de ~/.config/openbox/menu.xml
                # est figé en français ; le menu généré suit la langue (#787).
                for section in (mouse, keyboard):
                    for menu_name in section.iter(f"{{{namespace}}}menu") if section is not None else []:
                        if menu_name.text == "root-menu":
                            menu_name.text = "winlux-desktop-menu"
                            changed = True
                menus = tree.getroot().find(f"{{{namespace}}}menu")
                window_menu = "/usr/share/winlux/native/config/openbox/window-menu.xml"
                if menus is not None and window_menu not in [item.text for item in menus.findall(f"{{{namespace}}}file")]:
                    files = menus.findall(f"{{{namespace}}}file")
                    position = list(menus).index(files[-1]) + 1 if files else 0
                    element = ET.Element(f"{{{namespace}}}file")
                    element.text = window_menu
                    menus.insert(position, element)
                    changed = True
            if changed:
                temporary = openbox_config.with_suffix(".xml.tmp")
                tree.write(temporary, encoding="utf-8", xml_declaration=True)
                temporary.replace(openbox_config)
        except ET.ParseError:
            print(_t("Configuration Openbox personnalisée illisible : migration des raccourcis ignorée."), file=sys.stderr)


migrate_openbox(openbox_config, source / "config/openbox/rc.xml")
# Noms des bureaux virtuels qu'openbox affiche dans sa bulle (Win+Ctrl+←/→) et
# son menu de fenêtre : « Bureau Winlux » était figé en français pour le
# premier, alors que la vue des tâches dit « Bureau 1 » (#3351). Un nom livré
# ou générique suit la langue de la session ; un nom choisi reste.
GENERIC_DESKTOP_NAME = re.compile(r"\s*((desktop|bureau|workspace|espace de travail|escritorio|[áa]rea de trabajo"
                                  r"|arbeitsfl[äa]che|arbeitsbereich|schreibtisch)\s*\d*|bureau winlux)?\s*", re.I)


def localize_desktop_names(openbox_config):
    """Renomme dans le texte même du rc.xml : le reste du fichier (commentaires,
    mise en forme) reste octet pour octet celui du compte."""
    try:
        text = openbox_config.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        return False
    block = re.search(r"<desktops>.*?</desktops>", text, re.S)
    names = re.search(r"<names>(.*?)</names>", block.group(0), re.S) if block else None
    if names is None:
        return False
    count = iter(range(1, 1000))

    def rename(match):
        wanted = _t("Bureau {n}").format(n=next(count))
        return f"<name>{wanted}</name>" if GENERIC_DESKTOP_NAME.fullmatch(match.group(1)) else match.group(0)

    inner = re.sub(r"<name>([^<]*)</name>", rename, names.group(1))
    if inner == names.group(1):
        return False
    start, end = block.start() + names.start(1), block.start() + names.end(1)
    temporary = openbox_config.with_suffix(".xml.tmp")
    try:
        temporary.write_text(text[:start] + inner + text[end:], encoding="utf-8")
        temporary.replace(openbox_config)
    except OSError:
        return False
    return True


localize_desktop_names(openbox_config)
# Action « Open Terminal Here » d'origine (anglaise) du menu des dossiers et du
# bureau : remplacée par celle livrée, traduite.
uca = home / ".config/Thunar/uca.xml"
try:
    if uca.is_file() and uca.read_text(encoding="utf-8").count("<action>") == 1 and "<name>Open Terminal Here</name>" in uca.read_text(encoding="utf-8"):
        shutil.copyfile(source / "config/Thunar/uca.xml", uca)
except (OSError, UnicodeDecodeError):
    pass
# Actions Thunar livrées après coup (#279 renommage, #280 texte d'une image,
# « Extraire tout… » des archives) :
# ajoutées une fois aux actions déjà copiées, sans toucher aux actions personnelles.
UCA_ADDED = ("winlux-rename", "winlux-ocr", "winlux-shell-app explorer --extraire")
def migrate_uca(uca, shipped_file):
    if not uca.is_file(): return
    try:
        shipped = shipped_file.read_text(encoding="utf-8")
        current = uca.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        return
    changed = current
    for command in UCA_ADDED:
        at = shipped.find("<command>" + command)
        if at < 0 or "<command>" + command in changed or "</actions>" not in changed: continue
        start = shipped.rfind("<action>", 0, at)
        block = shipped[start:shipped.find("</action>", start) + len("</action>")]
        changed = changed.replace("</actions>", block + "\n</actions>", 1)
    if changed != current:
        try:
            temporary = uca.with_suffix(".xml.tmp")
            temporary.write_text(changed, encoding="utf-8")
            temporary.replace(uca)
        except OSError:
            pass
migrate_uca(uca, source / "config/Thunar/uca.xml")
# « Coller » dans le menu du bureau (clic droit) : ajouté une fois aux menus
# Openbox déjà copiés, avant « Nouveau », sans toucher au reste.
openbox_menu = home / ".config/openbox/menu.xml"
if openbox_menu.is_file():
    try:
        menu_text = openbox_menu.read_text(encoding="utf-8")
        anchor = '  <menu id="new-menu"'
        if "winlux-desktop-action paste" not in menu_text and anchor in menu_text:
            item = '  <item label="Coller"><action name="Execute"><command>winlux-desktop-action paste</command></action></item>\n'
            temporary = openbox_menu.with_suffix(".xml.tmp")
            temporary.write_text(menu_text.replace(anchor, item + anchor, 1), encoding="utf-8")
            temporary.replace(openbox_menu)
    except (OSError, UnicodeDecodeError):
        pass
if not (home / ".xscreensaver").exists(): shutil.copyfile(source / "xscreensaver", home / ".xscreensaver")
# #735 : sans « dpmsEnabled », XScreenSaver vaut False et coupe le DPMS du
# serveur X à son premier affichage : l'écran ne se mettait plus jamais en
# veille. Ajouté aux fichiers déjà copiés qui ne le précisent pas ; un choix
# fait dans les réglages de l'économiseur (clé présente) est gardé.
# #2148 : les anciens délais DPMS du modèle (0:10:00, recopiés dans le serveur
# X par xscreensaver-gfx) éteignaient l'écran à 10 min même avec « Jamais »
# dans Paramètres > Alimentation. Ils prennent la valeur du modèle quand les
# trois valent encore 0:10:00 ; des délais choisis à la main sont gardés.
def migrate_xscreensaver(path, template):
    try:
        text = path.read_text(encoding="utf-8")
        template_lines = template.read_text(encoding="utf-8").splitlines()
        wanted = [line for line in template_lines if line.startswith("dpms")]
    except (OSError, UnicodeDecodeError):
        return
    lines = text.splitlines()
    key = lambda line: line.split(":", 1)[0].strip()
    value = lambda line: line.split(":", 1)[1].strip() if ":" in line else ""
    delays = ("dpmsStandby", "dpmsSuspend", "dpmsOff")
    template_values = {key(line): line for line in wanted}
    template_mode = next((value(line) for line in template_lines if key(line) == "mode"), "")
    old = [line for line in lines if key(line) in delays]
    if len(old) == 3 and all(value(line) == "0:10:00" for line in old) and all(k in template_values for k in delays):
        lines = [template_values[key(line)] if key(line) in delays else line for line in lines]
    # #3454 : l'économiseur « tuyaux 3D » du modèle (mode one, 10 min) ne se
    # lance plus sur inactivité. Un compte qui garde exactement ces valeurs
    # du modèle passe en « off » ; un autre mode ou délai choisi est gardé.
    # L'économiseur reste disponible à la demande et dans ses réglages.
    modes = [line for line in lines if key(line) == "mode"]
    timeouts = [value(line) for line in lines if key(line) == "timeout"]
    if len(modes) == 1 and value(modes[0]) == "one" and timeouts == ["0:10:00"] and template_mode == "off":
        lines = ["mode:           off" if key(line) == "mode" else line for line in lines]
    if not any(key(line) == "dpmsEnabled" for line in lines):
        present = {key(line) for line in lines if ":" in line}
        lines += [line for line in wanted if key(line) not in present]
    new_text = "\n".join(lines) + "\n" if lines else text
    if new_text == text: return
    try:
        temporary = path.with_name(".xscreensaver.tmp")
        temporary.write_text(new_text, encoding="utf-8")
        temporary.replace(path)
    except OSError:
        pass
migrate_xscreensaver(home / ".xscreensaver", source / "xscreensaver")
user_dirs = home / ".config/user-dirs.dirs"
if not user_dirs.exists():
    user_dirs.write_text('XDG_DESKTOP_DIR="$HOME/Bureau"\nXDG_DOWNLOAD_DIR="$HOME/Téléchargements"\nXDG_DOCUMENTS_DIR="$HOME/Documents"\nXDG_PICTURES_DIR="$HOME/Images"\nXDG_MUSIC_DIR="$HOME/Musique"\nXDG_VIDEOS_DIR="$HOME/Vidéos"\n')
desktop = home / "Bureau"
desktop.mkdir(exist_ok=True)
# Dossiers connus (C:\Users\<nom>\Downloads…) : ils doivent exister pour
# les navigateurs et les .exe qui y enregistrent directement.
for line in user_dirs.read_text(encoding="utf-8").splitlines():
    key, _, value = line.partition("=")
    value = value.strip().strip('"')
    if key.startswith("XDG_") and value.startswith("$HOME/") and len(value) > 6:
        try: (home / value[6:]).mkdir(parents=True, exist_ok=True)
        except OSError: pass
# Le bureau reste vide par défaut. Les icônes (Corbeille, Explorateur,
# Documents, etc.) sont ajoutées explicitement depuis Paramètres.
# Defaults for file opening, not a rewrite of the user's selected associations.
mimeapps = home / ".config/mimeapps.list"
if not mimeapps.exists():
    mimeapps.write_text("[Default Applications]\ntext/plain=winlux-notepad.desktop;\ntext/x-python=winlux-notepad.desktop;\ntext/x-shellscript=winlux-notepad.desktop;\ninode/directory=winlux-explorer.desktop;\napplication/x-ms-dos-executable=winlux.desktop;\napplication/x-msdownload=winlux.desktop;\napplication/vnd.microsoft.portable-executable=winlux.desktop;\napplication/x-ms-shortcut=winlux.desktop;\ntext/x-ms-regedit=winlux-regedit.desktop;\nx-scheme-handler/http=winlux-browser.desktop;\nx-scheme-handler/https=winlux-browser.desktop;\n")


def folder_handler(text):
    """mimeapps.list avec les dossiers ouverts par l'Explorateur Winlux.

    Un fichier écrit par une autre application (navigateur…) n'avait pas de
    ligne inode/directory, et GIO prenait Thunar : « Afficher dans le dossier »
    ouvrait Thunar. Le choix d'un autre gestionnaire que Thunar est gardé."""
    lines = text.splitlines()
    for index, line in enumerate(lines):
        if line.startswith("inode/directory="):
            first = line.partition("=")[2].split(";")[0].strip().lower()
            if first and first not in ("thunar.desktop", "org.xfce.thunar.desktop"):
                return text
            lines[index] = "inode/directory=winlux-explorer.desktop;"
            return "\n".join(lines) + "\n"
    if "[Default Applications]" not in lines:
        lines += ["[Default Applications]"]
    lines.insert(lines.index("[Default Applications]") + 1, "inode/directory=winlux-explorer.desktop;")
    return "\n".join(lines) + "\n"


# Mousepad et Ristretto retirés (#799) : une association vers eux passe au
# Bloc-notes et à la Visionneuse d'images de Winlux ; les autres choix restent.
REPLACED_HANDLERS = {"org.xfce.mousepad.desktop": "winlux-notepad.desktop",
                     "org.xfce.ristretto.desktop": "winlux-photos.desktop"}


def replaced_handlers(text):
    lines = text.splitlines()
    for index, line in enumerate(lines):
        key, sep, value = line.partition("=")
        if not sep or key.startswith(("[", "#")):
            continue
        handlers = []
        for handler in value.split(";"):
            handler = REPLACED_HANDLERS.get(handler.strip(), handler.strip())
            if handler and handler not in handlers:
                handlers.append(handler)
        fixed = key + "=" + "".join(item + ";" for item in handlers)
        if fixed != line and any(old in value for old in REPLACED_HANDLERS):
            lines[index] = fixed
    return "\n".join(lines) + ("\n" if text.endswith("\n") or lines else "")


try:
    current = mimeapps.read_text(encoding="utf-8")
    fixed = replaced_handlers(folder_handler(current))
    if fixed != current:
        mimeapps.write_text(fixed, encoding="utf-8")
except (OSError, UnicodeDecodeError):
    pass
