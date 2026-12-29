#!/usr/bin/python3
"""Icônes du bureau et barre des tâches sur chaque bord (#1355).

Sans python3-xlib (absent de l'ISO, masqué ici même s'il est installé), le
bureau lisait une zone de travail vide : la barre en haut couvrait la
Corbeille. Sous Xvfb + openbox, une barre de 48 px réservée tour à tour en
haut, en bas, à gauche et à droite : la zone de travail du bureau suit, et
la Corbeille reste dedans, à l'écart de la barre.
"""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
failures = []
W, H, BAR = 1600, 900, 48


def ok(condition, label):
    print(("OK   " if condition else "ÉCHEC ") + label)
    if not condition:
        failures.append(label)


missing = [tool for tool in ("Xvfb", "openbox", "xprop", "xdotool") if shutil.which(tool) is None]
if missing:
    print("Zone de travail non vérifiée : " + ", ".join(missing))
    sys.exit(0)

work = Path(tempfile.mkdtemp(prefix="winlux-workarea-"))
home = work / "home"
config = home / ".config"
(home / "Bureau").mkdir(parents=True)
(config / "winlux").mkdir(parents=True)
(config / "user-dirs.dirs").write_text('XDG_DESKTOP_DIR="$HOME/Bureau"\n')
# Module Xlib qui refuse de se charger : comme dans l'ISO.
fake = work / "sans-xlib/Xlib"
fake.mkdir(parents=True)
(fake / "__init__.py").write_text('raise ImportError("python3-xlib absent (test)")\n')

number = next(n for n in range(260, 320) if not Path(f"/tmp/.X11-unix/X{n}").exists() and not Path(f"/tmp/.X{n}-lock").exists())
display = f":{number}"
server = subprocess.Popen(["Xvfb", display, "-screen", "0", f"{W}x{H}x24", "-nolisten", "tcp", "-noreset"],
                          stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
env = {key: value for key, value in os.environ.items() if key not in ("WAYLAND_DISPLAY", "DBUS_SESSION_BUS_ADDRESS")}
env.update(DISPLAY=display, HOME=str(home), XDG_CONFIG_HOME=str(config), XDG_DATA_HOME=str(home / ".local/share"),
           XDG_CACHE_HOME=str(home / ".cache"), WINLUX_LANG="en", GDK_BACKEND="x11", NO_AT_BRIDGE="1",
           GIO_USE_VFS="local", WINLUX_SHARE=str(work / "share"), WINLUX_DESKTOP_STATE=str(work / "state.json"))
processes = []


def spawn(argv, extra=None):
    process = subprocess.Popen(argv, env={**env, **(extra or {})}, stdout=subprocess.DEVNULL,
                               stderr=open(work / "programs.log", "ab"))
    processes.append(process)
    return process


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
        except (KeyError, IndexError, TypeError, StopIteration):
            pass
        time.sleep(0.2)
    return state()


def trash(current):
    return next(item for item in current["entries"] if item["key"] == "system:trash")


DOCK = r'''
import subprocess, sys
import gi
gi.require_version("Gtk", "3.0")
from gi.repository import Gtk, Gdk, GLib
x, y, w, h = (int(v) for v in sys.argv[1:5])
strut = sys.argv[5]
win = Gtk.Window(); win.set_type_hint(Gdk.WindowTypeHint.DOCK); win.set_decorated(False)
win.move(x, y); win.set_default_size(w, h); win.show_all()
def reserve():
    xid = str(win.get_window().get_xid())
    subprocess.run(["xprop", "-id", xid, "-f", "_NET_WM_STRUT_PARTIAL", "32c", "-set", "_NET_WM_STRUT_PARTIAL", strut])
    subprocess.run(["xprop", "-id", xid, "-f", "_NET_WM_STRUT", "32c", "-set", "_NET_WM_STRUT", ",".join(strut.split(",")[:4])])
GLib.timeout_add(300, lambda: reserve() and False)
Gtk.main()
'''

EDGES = {
    # bord : (x, y, largeur, hauteur de la barre), strut, zone de travail attendue
    "haut": ((0, 0, W, BAR), f"0,0,{BAR},0,0,0,0,0,0,{W - 1},0,0", (0, BAR, W, H - BAR)),
    "bas": ((0, H - BAR, W, BAR), f"0,0,0,{BAR},0,0,0,0,0,0,0,{W - 1}", (0, 0, W, H - BAR)),
    "gauche": ((0, 0, BAR, H), f"{BAR},0,0,0,0,{H - 1},0,0,0,0,0,0", (BAR, 0, W - BAR, H)),
    "droite": ((W - BAR, 0, BAR, H), f"0,{BAR},0,0,0,0,0,{H - 1},0,0,0,0", (0, 0, W - BAR, H)),
}

try:
    time.sleep(1)
    spawn(["openbox", "--sm-disable"])
    time.sleep(1)
    spawn([sys.executable, str(HERE / "winlux-desktop-shell.py")], {"PYTHONPATH": str(work / "sans-xlib")})
    current = wait(lambda s: s.get("entries"))
    ok(bool(current.get("entries")), "bureau lancé sans python3-xlib")
    for edge, (geometry, strut, expected) in EDGES.items():
        dock = spawn([sys.executable, "-c", DOCK, *map(str, geometry), strut])
        current = wait(lambda s: s.get("workarea") and tuple(s["workarea"]) == expected)
        ok(tuple(current.get("workarea") or ()) == expected, f"barre {edge} : zone de travail {current.get('workarea')}")
        cx, cy = trash(current)["center"]
        bx, by, bw, bh = geometry
        outside = not (bx <= cx < bx + bw and by <= cy < by + bh)
        ex, ey, ew, eh = expected
        inside = ex + 20 <= cx < ex + ew and ey + 20 <= cy < ey + eh
        ok(outside and inside, f"barre {edge} : Corbeille en ({cx}, {cy}), hors de la barre")
        dock.terminate()
        dock.wait(5)
        processes.remove(dock)
    current = wait(lambda s: tuple(s.get("workarea") or ()) == (0, 0, W, H))
    ok(tuple(current.get("workarea") or ()) == (0, 0, W, H), "barre retirée : l'écran entier revient")
finally:
    for process in processes:
        process.terminate()
    for process in processes:
        try:
            process.wait(5)
        except subprocess.TimeoutExpired:
            process.kill()
    server.terminate()
    shutil.rmtree(work, ignore_errors=True)

if failures:
    print(f"{len(failures)} échec(s)")
    sys.exit(1)
print("Zone de travail du bureau : tout est bon")
