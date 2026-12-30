#!/usr/bin/python3
"""Forgejo #1326 : bouton d'une fenêtre dans la barre des tâches. Le Terminal
(xterm) n'y montrait que le « X » générique : son lanceur
winlux-terminal.desktop demande maintenant son icône
(X-Winlux-TaskbarIcon=launcher), et une fenêtre sans icône à elle (icône de
secours de libwnck) prend aussi celle de son lanceur. Les autres fenêtres
gardent leur propre icône.

À lancer sous xvfb-run."""
import os
from pathlib import Path
import runpy
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
failures = []


def ok(condition, label):
    print(("OK    " if condition else "ÉCHEC ") + label)
    if not condition:
        failures.append(label)


if not os.environ.get("DISPLAY"):
    print("SKIP : pas d'affichage (lancer sous xvfb-run)")
    sys.exit(0)

taskbar = runpy.run_path(str(HERE / "winlux-taskbar.py"), run_name="taskbar_launcher_icon_test")
Gio, GdkPixbuf = taskbar["Gio"], taskbar["GdkPixbuf"]

desktop = (ROOT / "integration/winlux-terminal.desktop").read_text()
ok("\nX-Winlux-TaskbarIcon=launcher\n" in desktop, "winlux-terminal.desktop demande l'icône du lanceur")
ok("\nStartupWMClass=winlux-terminal\n" in desktop, "winlux-terminal.desktop reconnaît la fenêtre (instance winlux-terminal)")

with tempfile.TemporaryDirectory() as directory:
    path = Path(directory) / "lanceur.png"
    image = GdkPixbuf.Pixbuf.new(GdkPixbuf.Colorspace.RGB, True, 8, 32, 32)
    image.fill(0x6a3df0ff)
    image.savev(str(path), "png", [], [])
    window_icon = GdkPixbuf.Pixbuf.new(GdkPixbuf.Colorspace.RGB, True, 8, 32, 32)
    window_icon.fill(0x000000ff)

    class Info:
        def __init__(self, mode):
            self.mode = mode

        def get_icon(self):
            return Gio.FileIcon.new(Gio.File.new_for_path(str(path)))

        def get_string(self, key):
            return self.mode if key == "X-Winlux-TaskbarIcon" else None

    class Window:
        def __init__(self, app, fallback):
            self.app, self.fallback = app, fallback

        def get_icon(self):
            return window_icon

        def get_icon_is_fallback(self):
            return self.fallback

    tasks = object.__new__(taskbar["Tasks"])
    tasks.icon = 24
    infos = {"winlux-terminal.desktop": Info("launcher"), "gedit.desktop": Info(None)}
    tasks.pin_info = infos.get
    tasks.app_of = lambda window: window.app

    def is_launcher(pixbuf):
        return pixbuf is not None and pixbuf is not window_icon and pixbuf.get_pixels()[:3] == bytes([0x6a, 0x3d, 0xf0])

    ok(is_launcher(tasks.window_pixbuf(Window("winlux-terminal.desktop", False))),
       "Terminal : icône du lanceur, pas celle publiée par xterm")
    ok(is_launcher(tasks.window_pixbuf(Window("gedit.desktop", True))),
       "fenêtre sans icône (secours de libwnck) : icône de son lanceur")
    ok(tasks.window_pixbuf(Window("gedit.desktop", False)) is window_icon,
       "fenêtre avec sa propre icône : elle la garde")
    ok(tasks.window_pixbuf(Window(None, True)) is window_icon,
       "fenêtre sans lanceur connu : icône de la fenêtre, même de secours")

if failures:
    print(f"\n{len(failures)} échec(s)")
    sys.exit(1)
print("\nBarre des tâches : icône du lanceur pour le Terminal et les fenêtres sans icône (#1326)")
