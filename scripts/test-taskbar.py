#!/usr/bin/python3
"""Barre des tâches de Winlux sans xfce4-panel (#799) : winlux-taskbar.

1. Réglages et places, sans affichage : valeurs inconnues, alignement du
   système, quatre positions, styles classique, flottant et barre d'état,
   barre verticale toujours classique, réservation d'écran.
2. Sous un serveur X de test (Xvfb + openbox), la vraie barre :
   - fenêtre DOCK en bas, zone de travail réduite d'autant ;
   - boutons Démarrer, Rechercher, Vue des tâches, état, heure, cloche ;
   - un bouton par fenêtre, clic = activer, clic sur l'active = réduire ;
   - réglages appliqués à chaud : en haut, à gauche, flottante, barre d'état,
     noms des fenêtres, recherche en loupe ou masquée, thème clair ;
   - masquage automatique : la barre se retire, revient au pointeur, et ne
     réserve plus l'écran ;
   - zone de notification XEmbed : icône d'un programme, rangée derrière la
     flèche quand elle est cachée dans Personnalisation ;
   - presque rien au repos (temps processeur mesuré).

Jamais sur l'écran réel : un serveur Xvfb dédié est lancé (ou la partie 2
est sautée s'il manque Xvfb, openbox, libwnck ou python3-xlib).
"""
import importlib.machinery
import importlib.util
import json
import os
import signal
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
failures = []


def ok(condition, label):
    print(("OK   " if condition else "ÉCHEC ") + label)
    if not condition:
        failures.append(label)


work = Path(tempfile.mkdtemp(prefix="winlux-taskbar-"))
home = work / "home"
config = home / ".config"
(config / "winlux").mkdir(parents=True)
root = work / "root"
(root / "etc/winlux").mkdir(parents=True)
os.environ.update(HOME=str(home), XDG_CONFIG_HOME=str(config), XDG_STATE_HOME=str(home / ".local/state"),
                  XDG_CACHE_HOME=str(home / ".cache"), WINLUX_CONTROL_ROOT=str(root),
                  WINLUX_TRAY_PROGRAM=str(HERE / "winlux-tray.py"), WINLUX_TRAY_DIR=str(work / "tray"),
                  WINLUX_LANG="fr")
for name in ("DISPLAY", "WAYLAND_DISPLAY"):
    os.environ.pop(name, None)

loader = importlib.machinery.SourceFileLoader("winlux_taskbar", str(HERE / "winlux-taskbar.py"))
spec = importlib.util.spec_from_loader("winlux_taskbar", loader)
bar = importlib.util.module_from_spec(spec)
loader.exec_module(bar)


ok(bar.FLOAT_RADIUS == 6, "capsules flottantes : coins de 6 px, pas 10 (#1053)")


def write_conf(**values):
    (config / "winlux/taskbar.conf").write_text("".join(f"{key}={value}\n" for key, value in values.items()))


# ── 1. Réglages et places ───────────────────────────────────────────────────
prefs = bar.preferences()
ok({k: prefs[k] for k in ("STYLE", "SEARCH", "POSITION", "AUTOHIDE", "LABELS", "ALIGN", "SIZE", "DARK")}
   == dict(STYLE="classic", SEARCH="box", POSITION="bottom", AUTOHIDE="off", LABELS="off", ALIGN="center",
           SIZE=40, DARK=True), "sans réglage : classique, zone de recherche, en bas, centrée, 40 px, sombre")
write_conf(STYLE="bizarre", SEARCH="?", POSITION="milieu", AUTOHIDE="peut-être", LABELS="2", ALIGN="droite")
(root / "etc/winlux/preferences.conf").write_text("TASKBAR_ALIGN=left\n")
prefs = bar.preferences()
ok((prefs["STYLE"], prefs["SEARCH"], prefs["POSITION"], prefs["AUTOHIDE"], prefs["LABELS"])
   == ("classic", "box", "bottom", "off", "off"), "valeur inconnue = première valeur permise")
ok(prefs["ALIGN"] == "left", "alignement inconnu du compte : celui du système (TASKBAR_ALIGN)")
(config / "winlux/appearance.json").write_text(json.dumps({"panel-size": 56, "theme": "light", "accent": "#123456"}))
prefs = bar.preferences()
ok(prefs["SIZE"] == 56 and not prefs["DARK"] and prefs["ACCENT"] == "#123456", "taille, thème clair et accent lus")
(config / "winlux/appearance.json").write_text(json.dumps({"panel-size": 41, "accent": "rouge"}))
prefs = bar.preferences()
ok(prefs["SIZE"] == 40 and prefs["ACCENT"] == "#6a3df0", "taille ou accent invalides : valeurs livrées")
(config / "winlux/appearance.json").unlink()
(root / "etc/winlux/preferences.conf").unlink()

screen = (0, 0, 1600, 900)
widths = {"main": 600, "status": 260}


def places(**values):
    write_conf(**values)
    return bar.geometry(bar.preferences(), screen, widths)


ok(places() == {"bar": (0, 860, 1600, 40, "bottom")}, "classique en bas : toute la largeur, 40 px")
ok(places(POSITION="top") == {"bar": (0, 0, 1600, 40, "top")}, "classique en haut")
ok(places(POSITION="left") == {"bar": (0, 0, 76, 900, "left")}, "à gauche : 76 px de large, toute la hauteur")
ok(places(POSITION="right") == {"bar": (1524, 0, 76, 900, "right")}, "à droite")
ok(places(POSITION="left", STYLE="floating") == {"bar": (0, 0, 76, 900, "left")}
   and places(POSITION="right", STYLE="statusbar") == {"bar": (1524, 0, 76, 900, "right")},
   "barre verticale toujours classique")
ok(places(STYLE="floating") == {"main": (500, 860, 600, 40, "bottom"), "status": (1340, 860, 260, 40, "bottom")},
   "flottante : capsule centrée et capsule d'état à droite")
ok(places(STYLE="floating", ALIGN="left")["main"][0] == 0, "flottante alignée à gauche")
ok(places(STYLE="floating", POSITION="top") == {"main": (500, 0, 600, 40, "top"), "status": (1340, 0, 260, 40, "top")},
   "flottante en haut")
ok(places(STYLE="statusbar") == {"main": (500, 860, 600, 40, "bottom"), "status": (0, 0, 1600, 40, "top")},
   "barre d'état : bandeau de 40 px en haut, dock en bas")
ok(places(STYLE="statusbar", POSITION="top") == places(STYLE="floating", POSITION="top"),
   "barre d'état en haut : même rendu que la flottante")
struts = bar.struts((0, 860, 1600, 40, "bottom"), screen, (1600, 900), False)
ok(struts[3] == 40 and struts[10:12] == [0, 1599] and sum(struts[:3]) == 0, "réservation : 40 px en bas")
ok(bar.struts((0, 0, 76, 900, "left"), screen, (1600, 900), False)[0] == 76, "réservation : 76 px à gauche")
ok(bar.struts((1524, 0, 76, 900, "right"), screen, (1600, 900), False)[1] == 76, "réservation : 76 px à droite")
ok(bar.struts((0, 860, 1600, 40, "bottom"), screen, (1600, 900), True) == [0] * 12, "masquage automatique : rien de réservé")
ok(bar.palette(True, "#6a3df0")["bar"] == "#1c1a26" and bar.palette(False, "#6a3df0")["bar"] == "#f3f0f9",
   "couleurs de la barre : sombre #1c1a26, claire #f3f0f9")
source = (HERE / "winlux-taskbar.py").read_text(encoding="utf-8")
ok("xfce" not in source.lower().replace("xfce4-panel", ""), "aucune dépendance à XFCE dans winlux-taskbar")
# Clic droit sur le fond (#1449) : Gestionnaire de tâches et réglages de la barre, en quatre langues.
ok([command for _, _, command in bar.BAR_MENU] == ["/usr/bin/winlux-shell-app taskmgr", "/usr/bin/winlux-settings 21"]
   and all(len(others) == 3 and all(others) for _, others, _ in bar.BAR_MENU)
   and "self.connect(\"button-press-event\", self.on_bar_press)" in source,
   "clic droit sur le fond : menu Gestionnaire de tâches et réglages de la barre")
geometry = subprocess.run([sys.executable, str(HERE / "winlux-taskbar.py"), "--geometry", "0,0,1920,1080"],
                          capture_output=True, text=True, env=dict(os.environ, **{"XDG_CONFIG_HOME": str(work / "vide")}))
ok(geometry.returncode == 0 and json.loads(geometry.stdout) == {"bar": [0, 1040, 1920, 40, "bottom"]},
   "--geometry sans affichage")


# ── 2. La vraie barre sous X ────────────────────────────────────────────────
def live_missing():
    missing = [tool for tool in ("Xvfb", "openbox", "xdotool", "xprop") if shutil.which(tool) is None]
    try:
        import Xlib  # noqa: F401
    except ImportError:
        missing.append("python3-xlib")
    try:
        import gi
        gi.require_version("Wnck", "3.0")
    except (ImportError, ValueError):
        missing.append("gir1.2-wnck-3.0")
    return missing


missing = live_missing()
if missing:
    print("Barre réelle non vérifiée : " + ", ".join(missing))
else:
    write_conf()
    number = next(n for n in range(140, 200) if not Path(f"/tmp/.X11-unix/X{n}").exists() and not Path(f"/tmp/.X{n}-lock").exists())
    display = f":{number}"
    server = subprocess.Popen(["Xvfb", display, "-screen", "0", "1600x900x24", "-nolisten", "tcp", "-noreset"],
                              stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    env = dict(os.environ, DISPLAY=display, GDK_BACKEND="x11", NO_AT_BRIDGE="1",
               WINLUX_TASKBAR_STATE=str(work / "state.json"))
    env.pop("DBUS_SESSION_BUS_ADDRESS", None)
    processes = []

    def spawn(argv, **extra):
        process = subprocess.Popen(argv, env=dict(env, **extra), stdout=subprocess.DEVNULL,
                                   stderr=open(work / "programs.log", "ab"))
        processes.append(process)
        return process

    def x(*argv):
        return subprocess.run(argv, env=env, capture_output=True, text=True, timeout=10).stdout

    def state():
        try:
            return json.loads((work / "state.json").read_text())
        except (OSError, ValueError):
            return {}

    def wait(predicate, seconds=8.0):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            current = state()
            try:
                if current and predicate(current):
                    return current
            except (KeyError, IndexError, TypeError):
                pass
            time.sleep(0.2)
        return state()

    def workarea():
        line = x("xprop", "-root", "_NET_WORKAREA")
        return [int(value) for value in line.split("=")[-1].replace(",", " ").split()[:4]] if "=" in line else []

    def pixel(px, py):
        from Xlib import X, display as xdisplay
        connection = xdisplay.Display(display)
        image = connection.screen().root.get_image(px, py, 1, 1, X.ZPixmap, 0xFFFFFFFF)
        data = image.data
        connection.close()
        return (data[2], data[1], data[0])

    WINDOW = r'''
import sys, gi
gi.require_version("Gtk", "3.0")
from gi.repository import Gtk
window = Gtk.Window(title=sys.argv[1]); window.set_default_size(300, 200); window.move(int(sys.argv[2]), 200)
window.connect("destroy", Gtk.main_quit); window.show_all(); Gtk.main()
'''
    ICON = r'''
import sys, warnings, gi
warnings.filterwarnings("ignore")
gi.require_version("Gtk", "3.0")
from gi.repository import GLib, Gtk
GLib.set_prgname(sys.argv[1])
icon = Gtk.StatusIcon.new_from_icon_name("dialog-information"); icon.set_visible(True)
Gtk.main()
'''
    try:
        time.sleep(1.0)
        spawn(["openbox", "--sm-disable"])
        time.sleep(1.0)
        taskbar = spawn([sys.executable, str(HERE / "winlux-taskbar.py")])
        current = wait(lambda s: s["windows"] and s["windows"][0]["origin"] == [0, 860])
        ok(current.get("windows", [{}])[0].get("size") == [1600, 40], f"barre posée en bas, 1600 × 40 ({current.get('windows')})")
        names = {item["name"] for item in current.get("items", [])}
        ok({"start", "search", "taskview", "status", "clock", "notifications"} <= names,
           f"Démarrer, Rechercher, Vue des tâches, état, heure, cloche ({sorted(names)})")
        # openbox publie la zone de travail un peu après la réservation.
        end = time.monotonic() + 8
        while workarea() != [0, 0, 1600, 860] and time.monotonic() < end:
            time.sleep(0.2)
        ok(workarea() == [0, 0, 1600, 860], f"zone de travail réduite de 40 px ({workarea()})")
        xids = x("xdotool", "search", "--class", "winlux-taskbar").split()
        types = " ".join(x("xprop", "-id", xid, "_NET_WM_WINDOW_TYPE") for xid in xids)
        ok(xids and "_NET_WM_WINDOW_TYPE_DOCK" in types, "fenêtre de type DOCK")
        ok(pixel(5, 885) == (0x1c, 0x1a, 0x26), f"fond sombre #1c1a26 ({pixel(5, 885)})")

        spawn([sys.executable, "-c", WINDOW, "Essai A", "200"])
        time.sleep(0.8)
        spawn([sys.executable, "-c", WINDOW, "Essai B", "700"])
        current = wait(lambda s: len(s["tasks"]) == 2 and s["tasks"][1]["active"])
        titles = [task["title"] for task in current.get("tasks", [])]
        ok(titles == ["Essai A", "Essai B"], f"un bouton par fenêtre, dans l'ordre d'ouverture ({titles})")
        ok([task["active"] for task in current.get("tasks", [])] == [False, True], "la fenêtre active est marquée")
        start = next(item for item in current["items"] if item["name"] == "start")["box"]
        tasks_left = current["tasks"][0]["box"][0]
        # Centré : le groupe Démarrer…dernière fenêtre a son milieu au milieu de
        # l'écran, quelle que soit la largeur de la recherche selon les polices
        # (en CI, Démarrer tombait à x = 598, #1390).
        group_right = max(task["box"][0] + task["box"][2] for task in current["tasks"])
        middle = (start[0] + group_right) / 2
        ok(abs(middle - 800) <= 30 and start[0] < 800 and tasks_left > start[0],
           f"Démarrer centré, fenêtres après lui ({start}, {tasks_left}, milieu {middle:.0f})")
        first = current["tasks"][0]["box"]
        x("xdotool", "mousemove", str(first[0] + first[2] // 2), str(first[1] + first[3] // 2), "click", "1")
        current = wait(lambda s: s["tasks"][0]["active"])
        ok(current["tasks"][0]["active"], "clic sur un bouton : la fenêtre passe devant")
        x("xdotool", "click", "1")
        time.sleep(1.0)
        hidden = [xid for xid in x("xdotool", "search", "--name", "^Essai A$").split()
                  if "HIDDEN" in x("xprop", "-id", xid, "_NET_WM_STATE")]
        ok(bool(hidden), "clic sur le bouton de la fenêtre active : elle est réduite")
        x("xdotool", "click", "1")
        current = wait(lambda s: s["tasks"][0]["active"])
        ok(current["tasks"][0]["active"], "nouveau clic : elle revient")

        write_conf(POSITION="top")
        current = wait(lambda s: s["windows"][0]["origin"] == [0, 0])
        ok(current["windows"][0]["origin"] == [0, 0] and current["windows"][0]["size"] == [1600, 40], "réglage à chaud : en haut")
        time.sleep(0.5)
        ok(workarea() == [0, 40, 1600, 860], f"zone de travail sous la barre ({workarea()})")
        write_conf(POSITION="left")
        current = wait(lambda s: s["windows"][0]["size"] == [76, 900])
        ok(current["windows"][0]["origin"] == [0, 0] and current["windows"][0]["size"] == [76, 900], "à gauche, 76 px")
        time.sleep(0.5)
        ok(workarea() == [76, 0, 1524, 900], f"zone de travail à droite de la barre ({workarea()})")
        search = next((item for item in current["items"] if item["name"] == "search"), None)
        ok(search is not None and search["box"][2] <= 76, "barre verticale : loupe seule")
        write_conf(POSITION="right")
        current = wait(lambda s: s["windows"][0]["origin"] == [1524, 0])
        ok(current["windows"][0]["origin"] == [1524, 0], "à droite")

        write_conf(STYLE="floating")
        # Les deux capsules sont placées l'une après l'autre : attendre que la
        # capsule d'état ait rejoint le bord droit, pas seulement la hauteur.
        current = wait(lambda s: len(s["windows"]) == 2 and s["windows"][0]["origin"][1] == 860
                       and any(w["role"] == "status" and w["origin"][0] + w["size"][0] == 1600 for w in s["windows"]))
        roles = {window["role"]: window for window in current.get("windows", [])}
        ok(set(roles) == {"main", "status"}, "flottante : deux capsules")
        if set(roles) == {"main", "status"}:
            main, status = roles["main"], roles["status"]
            ok(abs(main["origin"][0] + main["size"][0] / 2 - 800) <= 1, f"capsule principale centrée ({main})")
            ok(status["origin"][0] + status["size"][0] == 1600, "capsule d'état contre le bord droit")
            # Sans compositeur (Xvfb seul) : fenêtre découpée à la capsule,
            # pas de rectangle noir autour (#873).
            def bounding(xid):
                from Xlib import display as xdisplay
                from Xlib.ext import shape as xshape
                connection = xdisplay.Display(display)
                try:
                    rectangles = connection.create_resource_object("window", xid).shape_get_rectangles(xshape.SK.Bounding)
                    return [(r.x, r.y, r.width, r.height) for r in rectangles.rectangles]
                finally:
                    connection.close()
            rows = bounding(main["xid"]) if main.get("xid") else []
            width, height = main["size"]
            ok(len(rows) > 1 and min(r[0] for r in rows) > 0 and max(r[0] + r[2] for r in rows) < width
               and min(r[1] for r in rows) > 0 and max(r[1] + r[3] for r in rows) < height
               and rows[0][2] < max(r[2] for r in rows),
               f"capsule sans compositeur : fenêtre découpée, coins arrondis, rien autour ({len(rows)} bandes)")
            # #1054 : le trait du haut de la capsule court sur toute sa
            # longueur, y compris au-dessus de la zone Rechercher (le fond de
            # la recherche le recouvrait).
            search = next((item for item in current["items"] if item["name"] == "search"), None)
            if search:
                top = main["origin"][1] + 1
                inside = main["origin"][1] + main["size"][1] // 2
                sx = search["box"][0] + search["box"][2] // 2
                tx = main["origin"][0] + 20
                ok(pixel(sx, top) == pixel(tx, top),
                   f"capsule : trait du haut continu au-dessus de Rechercher ({pixel(sx, top)} / {pixel(tx, top)})")
        write_conf(STYLE="floating", ALIGN="left")
        current = wait(lambda s: any(w["role"] == "main" and w["origin"][0] == 0 for w in s["windows"]))
        ok(any(w["role"] == "main" and w["origin"][0] == 0 for w in current["windows"]), "flottante alignée à gauche")
        write_conf(STYLE="statusbar")
        current = wait(lambda s: any(w["role"] == "status" and w["origin"] == [0, 0] and w["size"] == [1600, 40]
                                     for w in s["windows"])
                       and any(w["role"] == "main" and w["origin"][1] == 860 for w in s["windows"]))
        roles = {window["role"]: window for window in current.get("windows", [])}
        ok(roles.get("status", {}).get("size") == [1600, 40] and roles.get("main", {}).get("origin", [0, 0])[1] == 860,
           "barre d'état : bandeau en haut, dock en bas")
        time.sleep(0.5)
        ok(workarea() == [0, 40, 1600, 820], f"barre d'état : écran réservé en haut et en bas ({workarea()})")

        write_conf(LABELS="on")
        current = wait(lambda s: s["tasks"] and all(task["label"] for task in s["tasks"]))
        ok(current["tasks"] and all(task["label"] for task in current["tasks"]) and current["tasks"][0]["box"][2] > 60,
           "noms des fenêtres affichés")
        write_conf(SEARCH="icon")
        current = wait(lambda s: any(i["name"] == "search" and i["box"][2] < 60 for i in s["items"]))
        ok(any(i["name"] == "search" and i["box"][2] < 60 for i in current["items"]), "recherche en loupe")
        write_conf(SEARCH="hidden")
        current = wait(lambda s: s["prefs"]["SEARCH"] == "hidden")
        ok(all(i["name"] != "search" for i in current["items"]), "recherche masquée")

        (config / "winlux/appearance.json").write_text(json.dumps({"theme": "light"}))
        wait(lambda s: s["prefs"]["DARK"] is False)
        time.sleep(0.6)
        ok(pixel(5, 885) == (0xf3, 0xf0, 0xf9), f"thème clair appliqué à chaud ({pixel(5, 885)})")
        (config / "winlux/appearance.json").write_text(json.dumps({"theme": "dark", "panel-size": 48}))
        current = wait(lambda s: s["windows"][0]["size"] == [1600, 48] and s["windows"][0]["origin"] == [0, 852])
        ok(current["windows"][0]["origin"] == [0, 852], "taille 48 px appliquée à chaud")
        (config / "winlux/appearance.json").write_text(json.dumps({"theme": "dark"}))

        write_conf(AUTOHIDE="on")
        x("xdotool", "mousemove", "800", "300")
        current = wait(lambda s: s["windows"][0]["hidden"], 6)
        ok(current["windows"][0]["hidden"] and current["windows"][0]["origin"] == [0, 898],
           f"masquage automatique : la barre se retire ({current['windows'][0]['origin']})")
        ok(workarea() == [0, 0, 1600, 900], f"barre masquée : écran entier aux fenêtres ({workarea()})")
        x("xdotool", "mousemove", "800", "899")
        current = wait(lambda s: not s["windows"][0]["hidden"], 4)
        ok(not current["windows"][0]["hidden"] and current["windows"][0]["origin"] == [0, 860],
           "pointeur au bord : la barre revient")
        x("xdotool", "mousemove", "800", "300")
        current = wait(lambda s: s["windows"][0]["hidden"], 4)
        ok(current["windows"][0]["hidden"], "pointeur reparti : elle se retire de nouveau")
        write_conf()
        wait(lambda s: s["prefs"]["AUTOHIDE"] == "off" and not s["windows"][0]["hidden"])

        spawn([sys.executable, "-c", ICON, "essai-icone"])
        current = wait(lambda s: s["tray"] == 1)
        ok(current.get("tray") == 1 and current.get("tray_shown") == 1, "zone de notification : icône XEmbed accueillie")
        known = json.loads((config / "winlux/tray-overflow.json").read_text()) if (config / "winlux/tray-overflow.json").exists() else {}
        ok("essai-icone" in known.get("known-legacy-items", []), "icône retenue pour Personnalisation")
        hide = subprocess.run([sys.executable, str(HERE / "winlux-tray.py"), "overflow", "hide", "essai-icone"],
                              env=env, capture_output=True, text=True, timeout=20)
        current = wait(lambda s: s["tray_arrow"] and s["tray_shown"] == 0)
        ok(hide.returncode == 0 and current.get("tray_arrow") and current.get("tray_shown") == 0,
           "icône cachée dans Personnalisation : rangée derrière la flèche")
        subprocess.run([sys.executable, str(HERE / "winlux-tray.py"), "overflow", "show", "essai-icone"],
                       env=env, capture_output=True, timeout=20)
        current = wait(lambda s: not s["tray_arrow"] and s["tray_shown"] == 1)
        ok(not current.get("tray_arrow") and current.get("tray_shown") == 1, "ressortie : de nouveau dans la barre")
        spawn([sys.executable, "-c", ICON, "nm-applet"])
        current = wait(lambda s: s["tray"] == 2)
        time.sleep(1.0)
        current = wait(lambda s: s["tray"] == 2)
        ok(current.get("tray") == 2 and current.get("tray_shown") == 1 and not current.get("tray_arrow"),
           f"nm-applet accueilli mais jamais montré, sans flèche : il doublait l'icône réseau (#1158) ({current.get('tray_shown')})")

        time.sleep(2.0)
        stat = Path(f"/proc/{taskbar.pid}/stat")
        before = sum(int(value) for value in stat.read_text().split(")")[1].split()[11:13])
        time.sleep(10.0)
        after = sum(int(value) for value in stat.read_text().split(")")[1].split()[11:13])
        used = (after - before) / os.sysconf("SC_CLK_TCK")
        ok(used < 0.5, f"au repos : {used:.2f} s de processeur en 10 s")
        ok(taskbar.poll() is None, "la barre tourne toujours après tous ces changements")

        # Une seule barre par écran (session relancée, double lancement).
        second = subprocess.run([sys.executable, str(HERE / "winlux-taskbar.py")], env=env,
                                capture_output=True, text=True, timeout=30)
        ok(second.returncode == 0 and "déjà" in second.stderr, "deuxième barre : refusée, la première reste")
        ok(taskbar.poll() is None, "deuxième barre : la première tourne toujours")
        taskbar.terminate()
        taskbar.wait(timeout=10)

        # Garde de session : barre relancée après un plantage, arrêtée avec elle.
        def bars():
            found = []
            for entry in Path("/proc").iterdir():
                try:
                    argv = (entry / "cmdline").read_bytes().split(b"\0")
                except OSError:
                    continue
                if any(item.endswith(b"winlux-taskbar.py") for item in argv) and b"--keep" not in argv \
                        and (entry / "environ").read_bytes().find(f"DISPLAY={display}\0".encode()) >= 0:
                    found.append(int(entry.name))
            return found
        keeper = spawn([sys.executable, str(HERE / "winlux-taskbar.py"), "--keep"])
        end = time.monotonic() + 20
        while not bars() and time.monotonic() < end:
            time.sleep(0.2)
        first = bars()
        ok(len(first) == 1, f"garde : une barre lancée ({first})")
        if first:
            os.kill(first[0], signal.SIGSEGV)
            end = time.monotonic() + 20
            while time.monotonic() < end and not [pid for pid in bars() if pid not in first]:
                time.sleep(0.2)
            again = bars()
            ok(len(again) == 1 and again[0] not in first, f"garde : barre relancée après un plantage ({again})")
        keeper.terminate()
        keeper.wait(timeout=10)
        time.sleep(1.0)
        ok(not bars(), "garde arrêtée (fin de session) : la barre s'arrête avec elle")
    finally:
        for process in reversed(processes):
            process.terminate()
        for process in processes:
            try:
                process.wait(timeout=3)
            except subprocess.TimeoutExpired:
                process.kill()
        server.terminate()
        server.wait(timeout=5)
        log = (work / "programs.log")
        if failures and log.exists():
            print(log.read_text(errors="replace")[-3000:])

shutil.rmtree(work, ignore_errors=True)
if failures:
    print(f"{len(failures)} échec(s)")
    sys.exit(1)
print("OK: barre des tâches de Winlux sans XFCE")
