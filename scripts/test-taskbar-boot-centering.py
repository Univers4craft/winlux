#!/usr/bin/python3
"""Barre centrée : le bouton Démarrer ne glisse plus au lancement de la barre.

À lancer dans un affichage X dédié (xvfb-run, 1920x1080). Démarre une vraie
xfce4-panel avec la configuration livrée, dans l'ordre de la barre centrée
(`winlux-control align-center`) et le vrai `winlux-tray`, puis relève la
position du bouton Démarrer toutes les 20 ms pendant le lancement, deux fois
de suite avec le même compte (premier démarrage, puis démarrage suivant).
Les greffons passent par le lecteur livré (/usr/bin/winlux-tray =
winlux-tray-read.sh) et son service résident `winlux-tray serve`, comme dans
la session réelle.

Avant le correctif (#602), le contrepoids (greffon 13) était mesuré pendant que
les icônes de droite s'inséraient encore, dans des carrés de 16 px empilés :
il restait trop court jusqu'à sa mise à jour suivante, et Démarrer passait
environ 2,2 s à 110 px à gauche du centre avant d'y revenir.

Vérifie à chaque lancement : position finale au milieu de l'écran, et moins
de MAX_OFF secondes passées loin de cette position.

Troisième lancement (#2467) : le bouton de l'assistant, lanceur interne à la
barre (sans fenêtre X), ouvre le bloc de droite juste après le repère 46.
Avant le correctif, il échappait à la mesure : contrepoids trop court de sa
largeur et Démarrer 23 px à gauche de sa place. Démarrer doit rester où il
est sans ce bouton.
"""
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time

directory = Path(__file__).resolve().parent
project = directory.parent
shipped = project / "integration/native/config"
CENTERED = (3, 13, 1, 15, 14, 2, 8, 46, 10, 4, 7, 9)
ASSISTANT = 31
MAX_OFF = 1.2
TOLERANCE = 8
# Boutons de la barre en magenta uni : sans fenêtre ouverte, le premier depuis
# la gauche est Démarrer.
MARK = ("\n.xfce4-panel button, .xfce4-panel button:checked, .xfce4-panel button:hover { background: #ff00ff; "
        "border-color: #ff00ff; border-radius: 0; box-shadow: none; }\n")


def genmon_in_xfconf(config):
    """xfce4-genmon-plugin 4.2+ (Ubuntu 26.04) lit sa commande dans xfconf, plus
    dans genmon-N.rc : même report que winlux-native-config."""
    import xml.etree.ElementTree as ET
    path = config / "xfce4/xfconf/xfce-perchannel-xml/xfce4-panel.xml"
    tree = ET.parse(path)
    plugins = next(item for item in tree.getroot() if item.get("name") == "plugins")
    for plugin in plugins:
        name = plugin.get("name") or ""
        rc = config / "xfce4/panel" / f"genmon-{name[7:]}.rc"
        if plugin.get("value") != "genmon" or any(child.get("name") == "command" for child in plugin) or not rc.is_file():
            continue
        values = dict(line.split("=", 1) for line in rc.read_text(encoding="utf-8").splitlines() if "=" in line)
        for key, kind, value in (("command", "string", values["Command"]),
                                 ("use-label", "bool", "true" if values.get("UseLabel") == "1" else "false"),
                                 ("text", "string", values.get("Text", "")),
                                 ("update-period", "int", values.get("UpdatePeriod", "3000")),
                                 ("font", "string", values.get("Font", "DejaVu Sans 10"))):
            ET.SubElement(plugin, "property", {"name": key, "type": kind, "value": value})
    tree.write(path, encoding="UTF-8", xml_declaration=True)


def prepare(home):
    config = home / ".config"
    shutil.copytree(shipped, config)
    (config / "gtk-3.0/settings.ini").write_text("[Settings]\ngtk-theme-name=Adwaita\ngtk-enable-animations=false\n",
                                                 encoding="utf-8")
    with open(config / "gtk-3.0/gtk.css", "a", encoding="utf-8") as css:
        css.write(MARK)
    start = home / "winlux-start.desktop"
    start.write_text((project / "integration/native/applications/winlux-start.desktop").read_text(encoding="utf-8")
                     .replace("/usr/share/winlux/native/start.svg", str(project / "integration/native/start.svg")),
                     encoding="utf-8")
    ids = "".join(f'<value type="int" value="{number}"/>' for number in CENTERED)
    for path in list((config / "xfce4").rglob("*.rc")) + list((config / "xfce4").rglob("*.xml")):
        text = path.read_text(encoding="utf-8")
        text = text.replace("/usr/bin/winlux-clock", f"/bin/sh {directory}/winlux-clock.sh")
        text = text.replace("/usr/share/applications/winlux-start.desktop", str(start))
        text = text.replace("/usr/bin/winlux-tray", f"{directory}/winlux-tray-read.sh")
        text = re.sub(r'(<property name="plugin-ids" type="array">).*?(</property>)', lambda m: m[1] + ids + m[2], text)
        path.write_text(text, encoding="utf-8")
    genmon_in_xfconf(config)
    # Le calcul en Python, nommé comme dans /usr/lib/winlux : le lecteur ne
    # fait confiance qu'à un service dont le processus s'appelle winlux-tray.
    program = home / "bin/winlux-tray"
    program.parent.mkdir(parents=True, exist_ok=True)
    source = (directory / "winlux-tray.py").read_text(encoding="utf-8").split("\n", 1)[1]
    program.write_text(f"#!{sys.executable}\n" + source, encoding="utf-8")
    program.chmod(0o755)


def add_assistant(home):
    """Bouton de l'assistant comme le pose winlux-assistant : lanceur juste après le repère 46."""
    path = home / ".config/xfce4/xfconf/xfce-perchannel-xml/xfce4-panel.xml"
    text = path.read_text(encoding="utf-8")
    launcher = (f'<property name="plugin-{ASSISTANT}" type="string" value="launcher"><property name="items" type="array">'
                f'<value type="string" value="{home / "winlux-start.desktop"}"/></property>'
                '<property name="show-label" type="bool" value="false"/></property>')
    text = text.replace('<property name="plugin-13"', launcher + '<property name="plugin-13"', 1)
    text = text.replace('<value type="int" value="46"/>', f'<value type="int" value="46"/><value type="int" value="{ASSISTANT}"/>', 1)
    path.write_text(text, encoding="utf-8")
    # Autre ordre de greffons : la valeur gardée du contrepoids ne vaut plus.
    (home / ".cache/winlux/taskbar-balance").unlink(missing_ok=True)


def start_x(Gdk, root, width, height):
    pixbuf = Gdk.pixbuf_get_from_window(root, 0, height - 30, width, 1)
    if pixbuf is None:
        return None
    data, channels = pixbuf.get_pixels(), pixbuf.get_n_channels()
    for x in range(width):
        red, green, blue = data[x * channels:x * channels + 3]
        if abs(red - 255) + green + abs(blue - 255) < 60:
            return x
    return None


def boot(home, label, problems):
    import gi
    gi.require_version("Gdk", "3.0")
    from gi.repository import Gdk
    env = dict(os.environ, HOME=str(home), XDG_CONFIG_HOME=str(home / ".config"), XDG_CACHE_HOME=str(home / ".cache"),
               XDG_DATA_HOME=str(home / ".local/share"), WINLUX_TRAY_DIR=str(home / "tray"), WINLUX_LANG="fr",
               WINLUX_BALANCE_LOG=str(home / "balance.log"), WINLUX_TRAY_PROGRAM=str(home / "bin/winlux-tray"))
    process = subprocess.Popen(["dbus-run-session", "--", "sh", "-c",
                                "unset SESSION_MANAGER DESKTOP_AUTOSTART_ID; openbox --sm-disable & sleep 1; xfce4-panel --disable-wm-check & echo go; wait"],
                               env=env, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, start_new_session=True, text=True)
    samples = []
    try:
        process.stdout.readline()
        root = Gdk.get_default_root_window()
        width, height = root.get_width(), root.get_height()
        began = time.monotonic()
        while time.monotonic() - began < 8:
            samples.append((time.monotonic() - began, start_x(Gdk, root, width, height)))
            time.sleep(0.02)
        # Le service ne sert qu'une fois la barre lancée (SETTLE de winlux-tray) :
        # sa sortie doit arriver, et la position rester la même ensuite.
        served_at = time.monotonic() + 8
        while time.monotonic() < served_at and not (home / ".cache/winlux/tray-out/out-balance").exists():
            time.sleep(0.2)
        time.sleep(2.5)
        samples.append((time.monotonic() - began, start_x(Gdk, root, width, height)))
    finally:
        try:
            os.killpg(process.pid, 15)
        except ProcessLookupError:
            pass
        process.wait(timeout=10)
        # Le service résident a servi la barre : il a déposé le contrepoids.
        served = (home / ".cache/winlux/tray-out/out-balance").exists()
        pid_file = home / ".cache/winlux/tray-out/serve.pid"
        try:
            os.kill(int(pid_file.read_text()), 15)
        except (OSError, ValueError):
            pass
    if not served:
        problems.append(f"{label} : le service résident winlux-tray serve n'a rien servi")
    shown = [(moment, x) for moment, x in samples if x is not None]
    if not shown:
        problems.append(f"{label} : bouton Démarrer introuvable")
        return None
    final = shown[-1][1]
    changes = [(moment, x) for index, (moment, x) in enumerate(shown) if index == 0 or x != shown[index - 1][1]]
    print(f"{label} : " + ", ".join(f"{moment:.2f} s x={x}" for moment, x in changes))
    # Groupe Démarrer + Rechercher + Vue des tâches (3 boutons, tasklist vide)
    # au milieu de l'écran : son bord gauche est entre 800 et 960.
    if not width // 2 - 160 < final < width // 2:
        problems.append(f"{label} : bouton Démarrer à x={final}, pas au milieu de l'écran")
    off = sum(next_moment - moment for (moment, x), (next_moment, _) in zip(shown, shown[1:])
              if abs(x - final) > TOLERANCE)
    print(f"{label} : {off:.2f} s loin de sa place")
    if off > MAX_OFF:
        problems.append(f"{label} : Démarrer passe {off:.2f} s loin de sa place (x={final}) au lancement de la barre")
    return final


def main():
    missing = [tool for tool in ("xfce4-panel", "openbox", "dbus-run-session", "xwininfo", "xprop", "xfconf-query")
               if not shutil.which(tool)]
    if missing:
        print("Barre réelle non vérifiée : " + ", ".join(missing) + " absent(s)")
        return 0
    problems = []
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp:
        home = Path(temp) / "compte"
        prepare(home)
        reference = boot(home, "premier démarrage", problems)
        boot(home, "démarrage suivant", problems)
        add_assistant(home)
        moved = boot(home, "bouton de l'assistant", problems)
        if reference is not None and moved is not None and abs(moved - reference) > 2:
            problems.append(f"bouton de l'assistant : Démarrer à x={moved} au lieu de x={reference}, "
                            "groupe décalé de la moitié du bouton (#2467)")
        if problems:
            # Ce qu'a vu le contrepoids pendant le lancement (diagnostic CI).
            log = home / "balance.log"
            print(log.read_text(encoding="utf-8")[-6000:] if log.exists() else "contrepoids : aucun journal")
    for problem in problems:
        print("ÉCHEC : " + problem, file=sys.stderr)
    if not problems:
        print("Bouton Démarrer immobile au lancement de la barre centrée.")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
