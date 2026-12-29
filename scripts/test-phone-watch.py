#!/usr/bin/python3
"""#1309 : un téléphone branché en USB (MTP) est ouvert, reçoit une lettre de
lecteur et une notification ; débranché, sa lettre est rendue.

Sans GVFS ni téléphone : moniteur de volumes, volume et montage simulés, et
commandes (winlux-root, winlux) enregistrées au lieu d'être lancées. Le
relais root n'accepte que le dossier GVFS d'un appareil de l'appelant."""
import importlib.util
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
failures = []


def check(condition, label):
    print(("OK   " if condition else "ÉCHEC ") + label)
    if not condition:
        failures.append(label)


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


watch = load("phone_watch", ROOT / "scripts/winlux-phone-watch.py")
relay = load("winlux_root", ROOT / "scripts/winlux-root.py")
watch._LANG = "fr"


class File:
    def __init__(self, uri, path):
        self.uri, self.path = uri, path

    def get_uri(self): return self.uri
    def get_path(self): return self.path


class Mount:
    def __init__(self, name, uri, path):
        self.name, self.root = name, File(uri, path)

    def get_name(self): return self.name
    def get_root(self): return self.root


class Volume:
    def __init__(self, name, uri, mount):
        self.name, self.root, self.next_mount, self.mounted_calls = name, File(uri, None), mount, 0

    def get_name(self): return self.name
    def get_activation_root(self): return self.root
    def can_mount(self): return True
    def get_mount(self): return None

    def mount(self, flags, operation, cancellable, callback, data):
        self.mounted_calls += 1
        callback(self, "result", data)

    def mount_finish(self, result):
        monitor.emit("mount-added", self.next_mount)


class Monitor:
    def __init__(self): self.handlers = {}
    def connect(self, signal, handler): self.handlers.setdefault(signal, []).append(handler)
    def emit(self, signal, obj):
        for handler in self.handlers.get(signal, []): handler(self, obj)
    def get_mounts(self): return []
    def get_volumes(self): return []


class Done:
    def __init__(self, out=""): self.returncode, self.stdout, self.stderr = 0, out, ""


commands, notes = [], []


def run(command, **_):
    commands.append(command)
    return Done("E:" if "add" in command else "E:")


monitor = Monitor()
w = watch.Watch(monitor, notify=lambda title, body: notes.append((title, body)), run=run)
point = "/run/user/1000/gvfs/mtp:host=SAMSUNG_SAMSUNG_Android_R58M"
phone = Mount("Galaxy J4+", "mtp://SAMSUNG_SAMSUNG_Android_R58M/", point)
stick = Mount("CLE_TEST", "file:///media/testeur/CLE_TEST", "/media/testeur/CLE_TEST")
monitor.emit("volume-added", Volume("Galaxy J4+", "mtp://SAMSUNG_SAMSUNG_Android_R58M/", phone))
monitor.emit("volume-added", Volume("CLE_TEST", "file:///media/testeur/CLE_TEST", stick))

check(commands[:1] == [["winlux-root", "phone", "add", point, "Galaxy J4+"]] or
      commands[:1] == [[watch.os.environ.get("WINLUX_BIN", "/usr/bin/winlux"), "--volumes", "phone-add", point, "Galaxy J4+"]],
      f"téléphone ouvert : lettre demandée ({commands[:1]})")
check(len(commands) == 1, "une clé USB n'est pas prise pour un téléphone")
check(notes and notes[0][0] == "Galaxy J4+ est connecté (E:)" and "Ce PC" in notes[0][1],
      f"notification « est connecté (E:) » ({notes[:1]})")
monitor.emit("mount-removed", phone)
check(commands[-1][-1] == point and "remove" in " ".join(commands[-1]), "débranché : lettre rendue")

# Racine en root (session live) : le runtime directement ; compte : le relais.
check(watch.register(point, "x", run=lambda c, **_: (commands.append(c), Done("F:"))[1], uid=0) == "F:"
      and commands[-1][1:3] == ["--volumes", "phone-add"], "session live (root) : winlux --volumes phone-add")
check(watch.register(point, "x", run=lambda c, **_: (commands.append(c), Done("F:"))[1], uid=1000) == "F:"
      and commands[-1][:3] == ["winlux-root", "phone", "add"], "compte du bureau : relais root")

# Relais : seul le dossier GVFS d'un appareil de l'appelant passe.
check(relay.phone_point(1000, point) == point, "relais : dossier MTP de l'appelant accepté")
for bad in ("/run/user/1001/gvfs/mtp:host=X", "/etc", "/run/user/1000/gvfs/mtp:host=X/../../..",
            "/run/user/1000/gvfs/smb-share:server=x,share=y", "/run/user/1000/gvfs/mtp:host=X/DCIM"):
    check(relay.phone_point(1000, bad) is None, f"relais : refusé {bad}")
check(relay.phone_request(1000, {"action": "add", "path": point, "label": "a\nb"}) == {"error": "Demande refusée"},
      "relais : nom avec retour à la ligne refusé")

import tempfile
with tempfile.NamedTemporaryFile("w", delete=False) as info:
    info.write("36 25 0:33 / /run/user/1000/gvfs rw,nosuid,nodev - fuse.gvfsd-fuse gvfsd-fuse rw,user_id=1000,group_id=1000\n"
               "37 25 0:34 / /run/user/1001/gvfs rw - fuse.sshfs x rw,user_id=1001,group_id=1001\n")
check(relay.gvfs_mounted(1000, info.name), "relais : montage GVFS du compte reconnu")
check(not relay.gvfs_mounted(1001, info.name) and not relay.gvfs_mounted(1002, info.name),
      "relais : autre FUSE ou aucun montage : refusé")
source = (ROOT / "scripts/winlux-root.py").read_text()
check('if request.get("op") == "phone":' in source and "phone_request(uid, request))" in source,
      "relais : demande « phone » servie dans un processus à part")
volumes_rs = (ROOT / "runtime/src/volumes.rs").read_text()
check("PHONES_PER_ACCOUNT" in volumes_rs and "gvfs_mounts()" in volumes_rs,
      "runtime : appareils limités par compte, ceux d'une session fermée retirés")

stage = (ROOT / "scripts/stage-desktop-components.sh").read_text()
check("'winlux-phone-watch.py:winlux-phone-watch'" in stage, "image : winlux-phone-watch installé")
for session in ("winlux-user-session.sh", "winlux-native-session.sh"):
    check("/usr/bin/winlux-phone-watch" in (ROOT / "scripts" / session).read_text(), f"{session} le lance")
apt = (ROOT / "scripts/prepare-apt-base.py").read_text()
iso = (ROOT / "scripts/prepare-desktop-packages.py").read_text()
check('"gvfs-backends", "gvfs-fuse"' in apt and '"gvfs-fuse"' in iso,
      "gvfs-fuse dans l'ISO et dans les dépendances (mise à jour)")
volumes = (ROOT / "runtime/src/volumes.rs").read_text()
check('"phone-add"' in volumes and '"phone-remove"' in volumes, "runtime : winlux --volumes phone-add et phone-remove")

if failures:
    raise SystemExit(1)
print("OK: téléphone en USB ouvert avec une lettre de lecteur (#1309)")
