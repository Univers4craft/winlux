#!/usr/bin/python3
"""#1336 : clic droit sur un bouton de la barre des tâches.

1. Sans écran : ordre des boutons (une application épinglée garde sa place,
   ses fenêtres la remplacent), entrées du menu, fichier des épingles,
   lanceur d'une fenêtre (StartupWMClass, puis nom .desktop).
2. Sous Xvfb + openbox, la vraie liste des tâches : un lanceur épinglé
   s'affiche, son clic ouvre l'application, la fenêtre prend sa place, le
   menu propose l'application, « Détacher » et « Fermer la fenêtre », plus
   le menu brut du gestionnaire de fenêtres. Partie 2 sautée sans Xvfb,
   openbox ou libwnck. Jamais sur l'écran réel."""
import importlib.machinery
import importlib.util
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
failures = []


def ok(condition, label):
    print(("OK   " if condition else "ÉCHEC ") + label)
    if not condition:
        failures.append(label)


if os.environ.get("WINLUX_EPINGLES_X"):
    # Partie 2, dans le serveur X de test.
    loader = importlib.machinery.SourceFileLoader("winlux_taskbar", str(HERE / "winlux-taskbar.py"))
    spec = importlib.util.spec_from_loader("winlux_taskbar", loader)
    bar = importlib.util.module_from_spec(spec)
    loader.exec_module(bar)
    from gi.repository import GLib, Gtk
    bar.write_pins(["winlux-test-app.desktop"])
    window = Gtk.Window()
    window.set_skip_taskbar_hint(True)
    tasks = bar.Tasks({"LABELS": "off"}, False, 32)
    window.add(tasks)
    window.show_all()

    def pump(seconds):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            while Gtk.events_pending():
                Gtk.main_iteration()
            time.sleep(0.02)
            tasks.screen.force_update()
    pump(0.5)
    ok(list(tasks.buttons) == ["pin:winlux-test-app.desktop"], f"lanceur épinglé affiché ({list(tasks.buttons)})")
    button = tasks.buttons.get("pin:winlux-test-app.desktop")
    if button is not None:
        button.clicked()
    for _ in range(100):
        pump(0.1)
        tasks.refresh()
        if not any(str(key).startswith("pin:") for key in tasks.buttons):
            break
    windows = [key for key in tasks.buttons if not str(key).startswith("pin:")]
    ok(len(windows) == 1 and len(tasks.buttons) == 1, f"la fenêtre ouverte prend la place du lanceur ({list(tasks.buttons)})")
    if windows:
        task = tasks.buttons[windows[0]]
        ok(tasks.app_of(task.window) == "winlux-test-app.desktop",
           f"fenêtre rattachée à son lanceur ({getattr(task.window, 'get_class_instance_name', lambda: '?')()}, "
           f"{task.window.get_class_group_name()})")
        ok(tasks.show_menu(task, None), "menu ouvert")
        labels = [item.get_label() for item in task.menu.get_children() if isinstance(item, Gtk.MenuItem)
                  and not isinstance(item, Gtk.SeparatorMenuItem)]
        ok(labels == ["Appli de test", "Détacher de la barre des tâches", "Fermer la fenêtre"],
           f"menu : application, détacher, fermer ({labels})")
        ok(not any("Toujours au dessus" in label for label in labels), "plus le menu brut du gestionnaire de fenêtres")
        task.menu.popdown()
        item = [item for item in task.menu.get_children() if item.get_label() == "Détacher de la barre des tâches"][0]
        item.activate()
        pump(0.3)
        ok(bar.read_pins() == [], "Détacher : épingle retirée du fichier")
        task.window.close(0)
        for _ in range(50):
            pump(0.1)
            tasks.refresh()
            if not tasks.buttons:
                break
        ok(not tasks.buttons, f"application détachée et fermée : plus de bouton ({list(tasks.buttons)})")
    # libwnck plante à la sortie de Python si ses objets vivent encore :
    # sortie directe, une fois la sortie standard vidée.
    sys.stdout.flush()
    os._exit(1 if failures else 0)

loader = importlib.machinery.SourceFileLoader("winlux_taskbar", str(HERE / "winlux-taskbar.py"))
spec = importlib.util.spec_from_loader("winlux_taskbar", loader)
bar = importlib.util.module_from_spec(spec)
loader.exec_module(bar)

# ── 1. Fonctions ────────────────────────────────────────────────────────────
order = bar.task_order(["a.desktop", "b.desktop"], [(11, None), (12, "b.desktop"), (13, "b.desktop"), (14, "c.desktop")])
ok(order == [("pin", "a.desktop"), ("window", 12), ("window", 13), ("window", 11), ("window", 14)],
   f"ordre : épingles à leur place, leurs fenêtres à la place du lanceur ({order})")
ok(bar.task_order([], [(1, None)]) == [("window", 1)], "sans épingle : les fenêtres seules")
menu = bar.task_menu("Explorateur", False, 1)
ok([entry[0] if entry else None for entry in menu] == ["launch", "pin", None, "close"], f"menu d'une fenêtre ({menu})")
ok(menu[1][1] == "Épingler à la barre des tâches" and menu[3][1] == "Fermer la fenêtre", "libellés en français")
ok([entry[0] if entry else None for entry in bar.task_menu("Explorateur", True, 0)] == ["launch", "unpin"],
   "lanceur épinglé sans fenêtre : ouvrir, détacher")
ok(bar.task_menu(None, False, 2) == [None, ("close", "Fermer toutes les fenêtres")], "fenêtre sans lanceur : fermer")
with tempfile.TemporaryDirectory() as work:
    path = Path(work) / "pins"
    bar.write_pins(["x.desktop", "../y.desktop", "z.desktop"], path)
    path.write_text(path.read_text() + "x.desktop\nnot a pin\n")
    ok(bar.read_pins(path) == ["x.desktop", "z.desktop"], f"fichier des épingles : valides, sans doublon ({bar.read_pins(path)})")
    ok(bar.read_pins(Path(work) / "absent") == [], "pas de fichier : aucune épingle")


class Entry:
    def __init__(self, ident, wm_class=None):
        self.ident, self.wm_class = ident, wm_class

    def get_id(self):
        return self.ident

    def get_startup_wm_class(self):
        return self.wm_class


entries = [Entry("debian-xterm.desktop", "XTerm"), Entry("winlux-explorer.desktop"), Entry("firefox.desktop", "firefox")]
ok(bar.desktop_id_for("winlux-terminal", "XTerm", entries) == "debian-xterm.desktop", "StartupWMClass d'abord")
ok(bar.desktop_id_for("winlux-explorer", "Winlux-explorer", entries) == "winlux-explorer.desktop", "sinon nom .desktop")
ok(bar.desktop_id_for("inconnu", "Inconnu", entries) is None, "fenêtre sans lanceur connu")

# ── 2. Vraie liste des tâches ───────────────────────────────────────────────
missing = [tool for tool in ("Xvfb", "openbox") if shutil.which(tool) is None]
try:
    import gi
    gi.require_version("Wnck", "3.0")
except (ImportError, ValueError):
    missing.append("gir1.2-wnck-3.0")
if missing:
    print("Liste des tâches réelle non vérifiée : " + ", ".join(missing))
else:
    work = Path(tempfile.mkdtemp(prefix="winlux-epingles-"))
    apps = work / "share/applications"
    apps.mkdir(parents=True)
    script = work / "appli.py"
    script.write_text("import gi\ngi.require_version('Gtk', '3.0')\nfrom gi.repository import GLib, Gtk\n"
                      "GLib.set_prgname('winlux-test-app')\nw = Gtk.Window(title='Appli de test')\n"
                      "w.connect('destroy', Gtk.main_quit)\nw.show()\nGtk.main()\n")
    (apps / "winlux-test-app.desktop").write_text(
        f"[Desktop Entry]\nType=Application\nName=Appli de test\nExec={sys.executable} {script}\nIcon=utilities-terminal\n")
    number = next(n for n in range(160, 220) if not Path(f"/tmp/.X11-unix/X{n}").exists() and not Path(f"/tmp/.X{n}-lock").exists())
    display = f":{number}"
    server = subprocess.Popen(["Xvfb", display, "-screen", "0", "1280x800x24", "-nolisten", "tcp"],
                              stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    env = dict(os.environ, DISPLAY=display, GDK_BACKEND="x11", NO_AT_BRIDGE="1", WINLUX_EPINGLES_X="1",
               XDG_CONFIG_HOME=str(work / "config"), XDG_DATA_HOME=str(work / "share"),
               XDG_DATA_DIRS=f"{work / 'share'}:/usr/share", HOME=str(work), LANG="fr_FR.UTF-8", LANGUAGE="fr")
    wm = None
    try:
        for _ in range(100):
            if Path(f"/tmp/.X11-unix/X{number}").exists():
                break
            time.sleep(0.05)
        wm = subprocess.Popen(["openbox", "--sm-disable"], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        time.sleep(1)
        try:
            run = subprocess.run([sys.executable, "-B", "-u", __file__], env=env, capture_output=True, text=True, timeout=90)
        except subprocess.TimeoutExpired as expired:
            run = subprocess.CompletedProcess(expired.cmd, 1, (expired.stdout or b"").decode(errors="replace") if isinstance(expired.stdout, bytes) else (expired.stdout or ""), "délai dépassé")
        print(run.stdout, end="")
        if run.returncode != 0:
            failures.append(f"liste des tâches réelle (code {run.returncode})")
            print(run.stderr[-1500:])
    finally:
        for process in (wm, server):
            if process is not None:
                process.terminate()
                process.wait()
        subprocess.run(["pkill", "-f", str(script)], check=False)
        shutil.rmtree(work, ignore_errors=True)

if failures:
    print(f"ÉCHEC : {len(failures)} vérification(s) : " + "; ".join(failures))
    raise SystemExit(1)
print("OK: barre des tâches, épingles et menu de l'application (#1336)")
