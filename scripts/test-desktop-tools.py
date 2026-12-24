#!/usr/bin/python3
"""Run in xvfb-run dbus-run-session: no host preferences or hardware writes."""
import json
import os
from pathlib import Path
import runpy
import subprocess
import tempfile
import shutil
import sys
import time

# Bus D-Bus privé obligatoire : sur le bus de la session, les notifications
# du test arrivaient sur le bureau de l'utilisateur (Forgejo #188).
if os.environ.get("WINLUX_TEST_PRIVATE_BUS") != "1":
    if not shutil.which("dbus-run-session"): sys.exit("SKIP: dbus-run-session missing")
    command = ["dbus-run-session", "--", sys.executable, "-B", __file__, *sys.argv[1:]]
    if not os.environ.get("DISPLAY") and shutil.which("xvfb-run"): command = ["xvfb-run", "-a", *command]
    os.execvpe(command[0], command, dict(os.environ, WINLUX_TEST_PRIVATE_BUS="1"))
from gi.repository import Gio, GLib

project=Path(__file__).resolve().parent
with tempfile.TemporaryDirectory(prefix="winlux-desktop-check.") as temporary:
    task_directory=Path(temporary)
    environment=dict(os.environ,XDG_STATE_HOME=str(task_directory/"state"),XDG_CONFIG_HOME=str(task_directory/"config"))
    preference=task_directory/"config/winlux/do-not-disturb"
    preference.parent.mkdir(parents=True);preference.touch()
    process=subprocess.Popen(["/usr/bin/python3","-B",str(project/"winlux-notifications.py")],env=environment)
    try:
        bus=Gio.bus_get_sync(Gio.BusType.SESSION,None)
        def call(interface,method,params=None):
            return bus.call_sync("org.freedesktop.Notifications","/org/freedesktop/Notifications",interface,method,
                params,None,Gio.DBusCallFlags.NONE,3000,None)
        # Le service démarre lentement sur un bus neuf (moniteurs de volumes
        # gvfs activés à la demande) : jusqu'à 20 s.
        for attempt in range(400):
            try:
                call("org.freedesktop.Notifications","GetCapabilities");break
            except GLib.Error:
                if process.poll() is not None:raise RuntimeError("Notification service exited")
                time.sleep(.05)
        args=GLib.Variant("(susssasa{sv}i)",("Winlux test",0,"","Notification test","Body",["open","Ouvrir"],{},1000))
        identity=call("org.freedesktop.Notifications","Notify",args).unpack()[0]
        # Le démon répond avant d'écrire l'historique (#3343) : écrit dans la seconde.
        for attempt in range(20):
            try:history=json.loads((task_directory/"state/winlux/notifications.json").read_text())
            except (OSError,ValueError):history=[]
            if history and history[-1]["id"]==identity:break
            time.sleep(.05)
        assert history[-1]["id"]==identity and history[-1]["title"]=="Notification test"
        # Croix du panneau Notifications : une seule notification retirée de l'historique.
        other=call("org.freedesktop.Notifications","Notify",GLib.Variant("(susssasa{sv}i)",("Winlux test",0,"","Autre","Corps",[],{},1000))).unpack()[0]
        call("org.winlux.Notifications","Dismiss",GLib.Variant("(u)",(other,)))
        assert [item["id"] for item in json.loads((task_directory/"state/winlux/notifications.json").read_text())]==[identity]
        call("org.winlux.Notifications","Activate",GLib.Variant("(us)",(identity,"open")))
        call("org.winlux.Notifications","Clear")
        assert json.loads((task_directory/"state/winlux/notifications.json").read_text())==[]
        print("OK: notification D-Bus, historique, action et effacement avec Ne pas déranger")
    finally:
        process.terminate();process.wait(timeout=5)

module=runpy.run_path(str(project/"winlux-system-tools.py"),run_name="tools_test")
Gtk,GLib=module["Gtk"],module["GLib"]
assert module["split_nmcli"](r"aa\:bb\:cc\:dd\:ee\:ff:Nom\: invité:90:WPA2") == ["aa:bb:cc:dd:ee:ff", "Nom: invité", "90", "WPA2"]
windows=[module["Tools"](page) for page in ("quick","notifications","tasks","appearance","apps","files","recovery")]
assert all(window.process is None for window in windows)
def close():
    for window in windows:window.destroy()
    return False
GLib.timeout_add(200,close);Gtk.main()
print("OK: sept outils construits sans action système et décodage des réseaux")
