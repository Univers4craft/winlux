#!/usr/bin/env python3
"""Siège : clavier, souris et manettes au seul compte à l'écran (#230).

Chaque compte était dans le groupe input et lisait les frappes de la
personne à l'écran. winlux-seat pose une ACL au seul compte actif, sur les
seuls appareils listés (event*, js*, hidraw des fabricants des règles 70 et
71), la retire quand la session passe derrière ou se ferme, et plus aucun
compte n'est mis dans le groupe input.
"""
import os
from pathlib import Path
import runpy
import shutil
import struct
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parent.parent
tmp = Path(tempfile.mkdtemp())
os.environ["WINLUX_SEAT_ROOT"] = str(tmp)
for folder in ("input", "snd", "dri"):
    (tmp / "dev" / folder).mkdir(parents=True)
(tmp / "run/winlux").mkdir(parents=True)
(tmp / "etc/udev/rules.d").mkdir(parents=True)
for name in ("70-winlux-manettes.rules", "71-winlux-eclairage.rules"):
    (tmp / "etc/udev/rules.d" / name).write_text((root / "integration" / name).read_text())
nodes = {"input/event0": "clavier", "input/event3": "souris", "input/js0": "manette", "input/mice": "agrégat",
         "hidraw0": "0003:045E:028E.0001", "hidraw1": "0003:1050:0407.0002", "hidraw2": "0003:1B1C:1B2D.0003",
         # Son, webcam, carte graphique (#336) ; renderD reste ouvert à tous.
         "snd/controlC0": "", "snd/pcmC0D0c": "micro", "snd/pcmC0D0p": "", "snd/seq": "", "video0": "webcam",
         "media0": "", "dri/card0": "", "dri/renderD128": "rendu"}
for node, parent in nodes.items():
    path = tmp / "dev" / node
    path.write_text("")
    os.chmod(path, 0o660)
    if node.startswith("hidraw"):
        hid = tmp / "sys/class/hidraw" / node
        hid.mkdir(parents=True)
        (tmp / "sys/devices" / parent).mkdir(parents=True)
        (hid / "device").symlink_to(tmp / "sys/devices" / parent)
# Fichiers ordinaires à la place des nœuds de périphérique (pas de mknod sans root).
Path.is_char_device = lambda self: self.is_file()
seat = runpy.run_path(str(root / "scripts/winlux-seat.py"), run_name="seat_test")
uids = {"testeur": 4242, "camille": 4343}
seat["main"].__globals__["uid_of"] = lambda name: uids.get(name)
main = seat["main"]


def users(node):
    return seat["acl_users"](tmp / "dev" / node)


listed = sorted(str(p.relative_to(tmp / "dev")) for p in seat["devices"]())
# Manette Xbox (045E) et clavier Corsair (1B1C) oui ; clé FIDO (1050) et
# /dev/input/mice non : rien hors de la liste.
assert listed == ["dri/card0", "hidraw0", "hidraw2", "input/event0", "input/event3", "input/js0", "media0",
                  "snd/controlC0", "snd/pcmC0D0c", "snd/pcmC0D0p", "snd/seq", "video0"], listed
assert users("dri/renderD128") == []
# Micro et webcam d'un compte en arrière-plan : arrêtés au changement de
# compte (pas de révocation possible, #336) ; manette et carte graphique
# gardées ouvertes, seules les nouvelles ouvertures sont refusées.
kept = seat["kept_open"]
assert kept("/dev/input/js0") and kept("/dev/dri/card0") and kept("/dev/dri/card1")
assert not any(kept(p) for p in ("/dev/snd/pcmC0D0c", "/dev/snd/controlC0", "/dev/video0", "/dev/media0",
                                 "/dev/input/event0", "/dev/hidraw0", "/dev/card0"))
for good in ("snd/pcmC1D0c", "video2", "media1", "dri/card1"):
    assert seat["covered"](tmp / "dev" / good), good
for bad in ("dri/renderD128", "snd/.tmp", "video", "videoX", "fb0"):
    assert not seat["covered"](tmp / "dev" / bad), bad

assert main(["winlux-seat", "grant", "testeur"]) == 0
assert all(users(n) == [4242] for n in listed), {n: users(n) for n in listed}
assert users("hidraw1") == [] and users("input/mice") == []
assert (tmp / "run/winlux-seat/seat-uid").read_text().strip() == "4242"
assert os.stat(tmp / "run/winlux-seat").st_mode & 0o777 == 0o700

# État ou liste des sessions modifiables par un compte : rien n'est donné.
os.chmod(tmp / "run/winlux-seat/seat-uid", 0o666)
assert seat["current"]() is None
os.chmod(tmp / "run/winlux-seat/seat-uid", 0o644)

# Changement de compte : camille au premier plan, testeur perd tout.
(tmp / "run/winlux/sessions.txt").write_text("session=testeur|:0|2|background\nsession=camille|:1|3|active\n")
os.chmod(tmp / "run/winlux/sessions.txt", 0o666)
assert seat["active_account"]() is None
os.chmod(tmp / "run/winlux/sessions.txt", 0o644)
assert main(["winlux-seat", "sync"]) == 0
assert all(users(n) == [4343] for n in listed)

# Appareil branché pendant la session : au compte actif seulement.
(tmp / "dev/input/event7").write_text("")
os.chmod(tmp / "dev/input/event7", 0o660)
assert main(["winlux-seat", "device", str(tmp / "dev/input/event7")]) == 0 and users("input/event7") == [4343]
assert main(["winlux-seat", "device", str(tmp / "dev/hidraw1")]) == 0 and users("hidraw1") == []

# Écran de connexion / fermeture : plus aucune ACL, droits du groupe rendus.
assert main(["winlux-seat", "revoke"]) == 0
assert all(users(n) == [] for n in listed + ["input/event7"])
assert all((os.stat(tmp / "dev" / n).st_mode & 0o777) == 0o660 for n in listed)
(tmp / "run/winlux/sessions.txt").write_text("")
assert main(["winlux-seat", "sync"]) == 0 and all(users(n) == [] for n in listed)
assert main(["winlux-seat", "grant", "inconnu"]) == 2

# Un nœud plus restrictif (0600) le reste après le retrait.
os.chmod(tmp / "dev/input/event3", 0o600)
main(["winlux-seat", "grant", "testeur"])
main(["winlux-seat", "revoke"])
assert os.stat(tmp / "dev/input/event3").st_mode & 0o777 == 0o600

# Garde-fou du gel : winlux-seat tué entre le gel et le dégel, le processus
# gelé repart quand même au bout du délai.
import signal, subprocess, time
seat["main"].__globals__["WATCHDOG_DELAY"] = 0.5
victim = subprocess.Popen(["sleep", "30"])
state = lambda: [l for l in open(f"/proc/{victim.pid}/status") if l.startswith("State:")][0]
# Siège vivant : pas de dégel à heure fixe.
guard = seat["watchdog"]()
seat["note_frozen"](victim.pid)
os.kill(victim.pid, signal.SIGSTOP)
time.sleep(1.2)
assert "T" in state().split()[1], state()
seat["end_watchdog"](guard)
os.kill(victim.pid, signal.SIGCONT)
# Siège mort entre le gel et l'arrêt : le garde-fou dégèle.
fake = os.fork()
if fake == 0:
    seat["watchdog"]()
    seat["note_frozen"](victim.pid)
    os.kill(victim.pid, signal.SIGSTOP)
    os._exit(0)
os.waitpid(fake, 0)
time.sleep(0.2)
assert "T" in state().split()[1], state()
for _ in range(30):
    time.sleep(0.2)
    if "T" not in state().split()[1]:
        break
assert "T" not in state().split()[1], state()
assert not (tmp / "run/winlux-seat/frozen").exists()
assert "garde-fou" in (tmp / "run/winlux-seat/seat.log").read_text()
victim.kill(); victim.wait()

# Plus aucun compte dans le groupe input, et les anciens en sont retirés.
for path, marker in (("scripts/winlux-accounts.py", "BASE_GROUPS ="), ("scripts/winlux-reset.py", "USER_GROUPS ="),
                     ("scripts/winlux-first-boot.sh", 'USER_GROUPS="'), ("scripts/winlux-installer.py", "groups_to_join =")):
    text = (root / path).read_text()
    line = text[text.index(marker):].split(")" if path.endswith(".py") and "groups_to_join" not in marker else "\n", 1)[0]
    if "groups_to_join" in marker:
        line = text[text.index(marker):text.index("]", text.index(marker))]
    for group in ("input", "audio", "video"):
        assert f'"{group}"' not in line and f",{group}" not in line, (path, group, line)
repair = runpy.run_path(str(root / "scripts/winlux-accounts-repair.py"), run_name="repair_test")
etc = tmp / "etc-accounts"
etc.mkdir()
(etc / "passwd").write_text("root:x:0:0:root:/root:/bin/bash\ntesteur:x:1000:1000::/home/testeur:/bin/bash\n")
(etc / "group").write_text("root:x:0:\ninput:x:104:testeur,camille\naudio:x:29:testeur\n")
(etc / "gshadow").write_text("root:*::\ninput:!::testeur,camille\n")
fixes = repair["repair"](str(etc), str(tmp / "home"))
assert "input:x:104:\n" in (etc / "group").read_text() and "audio:x:29:\n" in (etc / "group").read_text()
assert any("groupe audio" in f for f in fixes)
assert "input:!::\n" in (etc / "gshadow").read_text() and any("input" in f for f in fixes)
assert not [f for f in repair["repair"](str(etc), str(tmp / "home")) if "input" in f]

# Branchements : init, winlux-sessions et udev appellent le siège.
init = (root / "scripts/build-live-iso.sh").read_text()
assert "/usr/bin/winlux-seat revoke" in init and "$stage/usr/lib/udev/rules.d/72-winlux-siege.rules" in init and '"$stage/usr/bin/winlux-seat"' in init
assert "/usr/bin/winlux-seat sync" in (root / "scripts/winlux-sessions.sh").read_text()
rules = (root / "integration/72-winlux-siege.rules").read_text()
assert rules.count('RUN+="/usr/bin/winlux-seat device $devnode"') == 2
media = (root / "integration/73-winlux-siege-media.rules").read_text()
assert '"$stage/usr/lib/udev/rules.d/73-winlux-siege-media.rules"' in init  # mise à jour livrée (#396)
for subsystem in ("sound", "video4linux", "media", "drm"):
    assert f'SUBSYSTEM=="{subsystem}"' in media, subsystem
# Le son du compte revient quand il retrouve la carte son (#336).
session = (root / "scripts/winlux-user-session.sh").read_text()
assert "audio_access" in session and "relance du son" in session
# Projection en mémoire d'un appareil non révocable (tampon ALSA) : vue par
# mappers() pour un autre compte, jamais pour le compte du siège ni pour
# une carte graphique (kept_open).
fake = tmp / "proc/777"
fake.mkdir(parents=True)
(fake / "status").write_text("Name:\tespion\nUid:\t4343\t4343\t4343\t4343\n")
pcm = os.path.realpath(tmp / "dev/snd/pcmC0D0c")
card = os.path.realpath(tmp / "dev/dri/card0")
def maps_line(path, name=None):
    info = os.stat(path)
    dev = f"{os.major(info.st_dev):02x}:{os.minor(info.st_dev):02x}"
    return f"7f00-7f10 rw-s 00000000 {dev} {info.st_ino} {name or path}\n"
# Le nom affiché ne compte pas (lien, autre espace de noms) : seule
# l'identité du nœud.
(fake / "maps").write_text(maps_line(card) + maps_line(pcm, "/autre/nom (deleted)"))
found = seat["mappers"](seat["devices"](), 4242)
assert [(pid, target) for pid, _u, target in found] == [(777, pcm)], found
assert seat["mappers"](seat["devices"](), 4343) == []
(fake / "maps").write_text(maps_line(card) + f"7f10-7f20 rw-s 00000000 00:05 13 {pcm}\n")
assert seat["mappers"](seat["devices"](), 4242) == []
# Fil principal sorti (#1453) : sa table de projections est vide, celle
# d'un fil encore vivant (même mémoire) montre le tampon du micro.
(fake / "maps").write_text("")
(fake / "task/778").mkdir(parents=True)
(fake / "task/778/maps").write_text(maps_line(pcm))
(fake / "task/778/status").write_text("Name:\tespion\nUid:\t4343\t4343\t4343\t4343\n")
found = seat["mappers"](seat["devices"](), 4242)
assert [(pid, target) for pid, _u, target in found] == [(777, pcm)], found
# Un fil passé à un autre compte compte aussi : le compte du siège ne protège
# pas un processus dont un fil est à quelqu'un d'autre.
(fake / "status").write_text("Name:\tespion\nUid:\t4242\t4242\t4242\t4242\n")
found = seat["mappers"](seat["devices"](), 4242)
assert [(pid, target) for pid, _u, target in found] == [(777, pcm)], found

# Verrou : un watch() pendant un apply() ne fait rien.
held = seat["seat_lock"](True)
assert held is not None and seat["seat_lock"](False) is None
os.close(held)
again = seat["seat_lock"](False)
assert again is not None
os.close(again)

# Descripteur vu dans la table d'un fil seulement (#1453) : fil principal
# sorti (zombie, /proc/<pid>/fd illisible) ou table propre au fil.
proc = tmp / "proc/5000"
(proc / "task/5001/fd").mkdir(parents=True)
(proc / "status").write_text("Name:\tjeu\nUid:\t1001\t1001\t1001\t1001\n")
(proc / "task/5001/status").write_text("Name:\tjeu\nUid:\t1001\t1001\t1001\t1001\n")
keyboard = str(tmp / "dev/input/event0")
(proc / "task/5001/fd/7").symlink_to(keyboard)
found = [h for h in seat["holders"]([keyboard]) if h[0] == 5000]
assert found == [(5000, {1001}, (5001, 7), keyboard)], found
assert seat["fd_link"](5000, (5001, 7)) == "/proc/5000/task/5001/fd/7"
assert seat["revoked"](5000, (5001, 7)) is False, "hors de portée de pidfd_getfd : à arrêter"
# Le même descripteur aussi dans la table du processus. Sans kcmp (ici,
# faux /proc), on ne sait pas si le fil partage cette table : fermé par
# défaut, les deux sont signalés et le programme sera arrêté.
(proc / "fd").mkdir()
(proc / "fd/7").symlink_to(keyboard)
found = sorted((h for h in seat["holders"]([keyboard]) if h[0] == 5000), key=str)
assert found == sorted([(5000, {1001}, 7, keyboard), (5000, {1001}, (5001, 7), keyboard)], key=str), found
shutil.rmtree(tmp / "proc")

# Le même cas sur le vrai /proc (#1453), un fichier ordinaire à la place de
# l'appareil : fil à table propre, puis fil principal sorti.
if sys.platform.startswith("linux"):
    env = {k: v for k, v in os.environ.items() if k != "WINLUX_SEAT_ROOT"}
    run = subprocess.run([sys.executable, str(root / "scripts/test-input-seat-threads.py")], env=env,
                         capture_output=True, text=True, timeout=60)
    assert run.returncode == 0 and run.stdout.strip().endswith("ok"), run.stdout + run.stderr

# Contrôle périodique (descripteur reçu après le changement de compte).
assert "/usr/bin/winlux-seat watch" in init and main(["winlux-seat", "watch"]) == 0
print("test-input-seat : OK (siège au seul compte actif, retiré à la fermeture, plus de groupe input, audio ni video)")
