#!/usr/bin/env python3
"""winlux-xsettings : réglages XSETTINGS sans xfsettingsd ni xfconf (#799).

Valeurs par défaut, reprise d'un compte réglé avec xfconf, get/set, fichier
servi à xsettingsd (DPI en 1024e, -1 omis, booléens en 0/1), ressources X,
et câblage : sessions, paquets, installation. Si xsettingsd est installé et
qu'un affichage est disponible (xvfb-run), le démon sert vraiment la valeur
et la recharge après un set.
"""
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
TOOL = HERE / "winlux-xsettings.py"
failures = []


def check(condition, message):
    if not condition:
        failures.append(message)
        print("ÉCHEC:", message)


with tempfile.TemporaryDirectory() as tmp:
    home = Path(tmp)
    env = {**os.environ, "HOME": str(home), "XDG_CONFIG_HOME": str(home / ".config")}
    env.pop("DISPLAY", None)

    def tool(*args, environ=env):
        return subprocess.run([sys.executable, "-B", str(TOOL), *args], env=environ,
                              capture_output=True, text=True, timeout=30)

    # Compte venu d'une version avec xfconf : ses choix sont repris.
    xml = home / ".config/xfce4/xfconf/xfce-perchannel-xml/xsettings.xml"
    xml.parent.mkdir(parents=True)
    xml.write_text('<?xml version="1.0" encoding="UTF-8"?>\n<channel name="xsettings" version="1.0">\n'
                   ' <property name="Net" type="empty">\n'
                   '  <property name="ThemeName" type="string" value="Winlux-dark-3"/>\n'
                   '  <property name="IconThemeName" type="string" value="Papirus"/>\n </property>\n'
                   ' <property name="Xft" type="empty"><property name="DPI" type="int" value="120"/>'
                   '<property name="Antialias" type="int" value="1"/></property>\n'
                   ' <property name="Gtk" type="empty"><property name="EnableAnimations" type="bool" value="false"/>'
                   '<property name="CursorThemeName" type="string" value="Winlux-Pointeur-black"/></property>\n'
                   '</channel>\n')
    check(tool("get", "/Net/ThemeName").stdout.strip() == "Winlux-dark-3", "thème repris de xfconf")
    check(tool("get", "/Net/IconThemeName").stdout.strip() == "Papirus", "icônes reprises de xfconf")
    check(tool("get", "/Xft/DPI").stdout.strip() == "120", "DPI repris de xfconf")
    check(tool("get", "/Gtk/EnableAnimations").stdout.strip() == "false", "booléen repris de xfconf")
    check(tool("get", "/Net/DoubleClickTime").stdout.strip() == "400", "valeur par défaut")
    check(tool("get", "/Net/Nothing").returncode == 1, "propriété absente : code 1")
    # La reprise n'a lieu qu'une fois : xfconf modifié ensuite est ignoré.
    xml.write_text(xml.read_text().replace("Papirus", "Autre"))
    check(tool("get", "/Net/IconThemeName").stdout.strip() == "Papirus", "reprise unique")

    check(tool("set", "/Net/ThemeName", "string", "Winlux-light-4").returncode == 0, "set chaîne")
    check(tool("get", "Net/ThemeName").stdout.strip() == "Winlux-light-4", "get sans / initial")
    check(tool("set", "/Gdk/WindowScalingFactor", "int", "2").returncode == 0, "set entier")
    check(tool("set", "/Gtk/EnableAnimations", "bool", "true").returncode == 0, "set booléen")
    check(tool("set", "/Xft/DPI", "int", "abc").returncode == 2, "entier invalide refusé")
    check(tool("set", "/Xft/DPI", "float", "1").returncode == 2, "type inconnu refusé")
    check(tool("set", "/Bad Name", "string", "x").returncode == 2, "nom invalide refusé")
    check(tool("set", "/Net/ThemeName", "string", 'a"b').returncode == 0, "guillemet accepté")

    served = (home / ".config/winlux/xsettingsd.conf").read_text()
    lines = served.splitlines()
    check('Net/ThemeName "a\\"b"' in lines, "chaîne échappée pour xsettingsd")
    check("Xft/DPI 122880" in lines, "DPI en 1024e de point")
    check("Gdk/WindowScalingFactor 2" in lines, "échelle servie")
    check("Gtk/EnableAnimations 1" in lines and "Net/CursorBlink 1" in lines, "booléens en 0/1")
    check("Xft/Antialias 1" in lines and not any(l.startswith("Xft/Hinting") for l in lines),
          "Antialias choisi servi, Hinting à -1 omis")

    module = runpy.run_path(str(TOOL))
    resources = module["resources_text"](module["effective"]({}))
    check("Xft.dpi: 96" in resources and "Xft.hintstyle: hintnone" in resources, "ressources X par défaut")
    check("Xft.antialias" not in resources, "ressource Xft.antialias absente à -1")
    custom = module["resources_text"]({"Xft/DPI": ["int", 144], "Gtk/CursorThemeName": ["string", "Bibata"],
                                       "Gtk/CursorThemeSize": ["int", 32]})
    check("Xft.dpi: 144" in custom and "Xcursor.theme: Bibata" in custom and "Xcursor.size: 32" in custom,
          "ressources X du pointeur et du DPI")

    # Démon réel, si disponible : la valeur arrive aux clients et suit un set.
    xsettingsd = shutil.which("xsettingsd")
    if xsettingsd and os.environ.get("DISPLAY"):
        live = dict(env, DISPLAY=os.environ["DISPLAY"])
        tool("apply", environ=live)
        daemon = subprocess.Popen([xsettingsd, "-c", str(home / ".config/winlux/xsettingsd.conf")], env=live,
                                  stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            def gtk_theme():
                code = ("import gi;gi.require_version('Gtk','3.0');from gi.repository import Gtk;"
                        "print(Gtk.Settings.get_default().get_property('gtk-theme-name'))")
                return subprocess.run([sys.executable, "-c", code], env=live, capture_output=True,
                                      text=True, timeout=20).stdout.strip()
            time.sleep(1)
            check(gtk_theme() == 'a"b', "GTK lit le thème servi par xsettingsd")
            tool("set", "/Net/ThemeName", "string", "Adwaita", environ=live)
            time.sleep(1)
            check(gtk_theme() == "Adwaita", "set recharge xsettingsd (SIGHUP)")
        finally:
            daemon.terminate()
            daemon.wait(10)
    else:
        print("xsettingsd ou affichage absent : partie démon non jouée")

# Câblage.
for script in ("winlux-native-session.sh", "winlux-user-session.sh"):
    text = (HERE / script).read_text()
    check("xfsettingsd" not in text, f"{script} : xfsettingsd n'est plus lancé")
    check("-c xsettings" not in text, f"{script} : plus de xfconf-query pour xsettings")
    check("/usr/bin/xsettingsd -c" in text and "winlux-xsettings keys" in text, f"{script} : xsettingsd et touches")
for script in ("winlux-personalize.py", "winlux-settings-pages.py", "winlux-mouse.py", "winlux-applications.py"):
    text = (HERE / script).read_text()
    check('"xfconf-query", "-c", "xsettings"' not in text and '"xfconf-query","-c","xsettings"' not in text,
          f"{script} : xsettings par winlux-xsettings")
check('xfconf_set("accessibility"' not in (HERE / "winlux-settings-pages.py").read_text(),
      "touches d'accessibilité par XKB, plus par xfsettingsd")
check('"xsettingsd"' in (HERE / "prepare-desktop-packages.py").read_text(), "paquet de l'image")
check('"xsettingsd"' in (HERE / "prepare-apt-base.py").read_text(), "dépendance de winlux-desktop")
check("'winlux-xsettings.py:winlux-xsettings'" in (HERE / "stage-desktop-components.sh").read_text(), "installé")

if failures:
    sys.exit(f"{len(failures)} échec(s)")
print("OK: winlux-xsettings (reprise xfconf, get/set, xsettingsd, ressources X, câblage)")
