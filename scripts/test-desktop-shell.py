#!/usr/bin/python3
"""Bureau de Winlux sans xfdesktop (#799) : winlux-desktop-shell.

Sous un serveur X de test (Xvfb + openbox), jamais sur l'écran réel :
- une fenêtre « bureau » plein écran, le fond choisi (wallpaper.json),
  changé à chaud ;
- la Corbeille seule par défaut, puis Ce PC et le dossier personnel quand ils
  sont activés (desktop.json, ou l'ancienne configuration d'xfdesktop) ;
- les fichiers du Bureau dans l'ordre, sans les fichiers cachés ni ceux de
  .hidden, le nom traduit d'un lanceur ; un fichier ajouté ou retiré suit ;
- clic, Ctrl + clic, rectangle de sélection, Ctrl+A, flèches ;
- double-clic : fichier par winlux-open, dossier et Corbeille dans
  l'Explorateur ; lanceur non approuvé : question avant de lancer ;
- F2 renomme, Suppr met à la Corbeille (icône pleine), Vider la Corbeille ;
- Ctrl+C met les fichiers dans le presse-papiers (format des gestionnaires
  de fichiers) ;
- clic droit : menu du Bureau de Winlux ou menu de l'icône ;
- glisser une icône la déplace, place gardée ; --arrange range tout ;
- les icônes évitent la barre des tâches (zone de travail) ;
- presque rien au repos.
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


def ok(condition, label):
    print(("OK   " if condition else "ÉCHEC ") + label)
    if not condition:
        failures.append(label)


missing = [tool for tool in ("Xvfb", "openbox", "xdotool", "xprop") if shutil.which(tool) is None]
try:
    import Xlib  # noqa: F401
except ImportError:
    missing.append("python3-xlib")
if missing:
    print("Bureau non vérifié : " + ", ".join(missing))
    sys.exit(0)

work = Path(tempfile.mkdtemp(prefix="winlux-desktop-"))
home = work / "home"
config = home / ".config"
desk = home / "Bureau"
(desk / "Projets").mkdir(parents=True)
(config / "winlux").mkdir(parents=True)
(config / "user-dirs.dirs").write_text('XDG_DESKTOP_DIR="$HOME/Bureau"\n')
(desk / "notes.txt").write_text("bonjour\n")
(desk / ".cache-cachee").write_text("x")
(desk / "secret.txt").write_text("x")
(desk / ".hidden").write_text("secret.txt\n")
(desk / "calc.desktop").write_text("[Desktop Entry]\nType=Application\nName=Calculatrice\nName[en]=Calculator\n"
                                   f"Exec=sh -c 'echo lance > {work}/lanceur'\nIcon=accessories-calculator\n")
bin_dir = work / "bin"
bin_dir.mkdir()
for name in ("winlux-open", "winlux-shell-app"):
    (bin_dir / name).write_text(f"#!/bin/sh\necho \"{name} $*\" >> {work}/ouvert\n")
    (bin_dir / name).chmod(0o755)
(bin_dir / "winlux-run").write_text("#!/bin/sh\ncat <<'EOF'\n<openbox_pipe_menu><item label=\"Actualiser\"><action name=\"Execute\">"
                                    f"<command>sh -c 'echo menu > {work}/menu'</command></action></item></openbox_pipe_menu>\nEOF\n")
(bin_dir / "winlux-run").chmod(0o755)
from PIL import Image  # noqa: E402
Image.new("RGB", (320, 180), (200, 40, 30)).save(work / "rouge.png")
Image.new("RGB", (320, 180), (30, 60, 200)).save(work / "bleu.png")
Image.new("RGB", (64, 48), (20, 160, 40)).save(desk / "photo.png")
# 20000 x 20000 pixels mais quelques Ko : pas d'aperçu (mémoire au décodage).
Image.new("1", (20000, 20000)).save(desk / "zz-geante.png", optimize=True)
(config / "winlux/wallpaper.json").write_text(json.dumps({"default": str(work / "rouge.png")}))

number = next(n for n in range(200, 260) if not Path(f"/tmp/.X11-unix/X{n}").exists() and not Path(f"/tmp/.X{n}-lock").exists())
display = f":{number}"
server = subprocess.Popen(["Xvfb", display, "-screen", "0", "1600x900x24", "-nolisten", "tcp", "-noreset"],
                          stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
env = {key: value for key, value in os.environ.items() if key not in ("WAYLAND_DISPLAY", "DBUS_SESSION_BUS_ADDRESS")}
env.update(DISPLAY=display, HOME=str(home), XDG_CONFIG_HOME=str(config), XDG_DATA_HOME=str(home / ".local/share"),
           XDG_CACHE_HOME=str(home / ".cache"), WINLUX_LANG="en", GDK_BACKEND="x11", NO_AT_BRIDGE="1",
           WINLUX_SHARE=str(work / "share"), WINLUX_DESKTOP_STATE=str(work / "state.json"),
           PATH=f"{bin_dir}:{os.environ.get('PATH', '/usr/bin:/bin')}")
processes = []
# Bus de session à part : les marques de confiance (métadonnées GIO) passent
# par gvfsd-metadata. Sans bus, GIO reste en local et ces marques ne sont pas
# vérifiables (seule leur partie est sautée).
bus = None
if shutil.which("dbus-daemon"):
    bus = subprocess.Popen(["dbus-daemon", "--session", "--nofork", "--print-address=1"], env=env,
                           stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
    env["DBUS_SESSION_BUS_ADDRESS"] = bus.stdout.readline().strip()
else:
    env["GIO_USE_VFS"] = "local"


def spawn(argv):
    process = subprocess.Popen(argv, env=env, stdout=subprocess.DEVNULL, stderr=open(work / "programs.log", "ab"))
    processes.append(process)
    return process


def x(*argv):
    return subprocess.run(argv, env=env, capture_output=True, text=True, timeout=10).stdout


def state():
    try:
        return json.loads((work / "state.json").read_text())
    except (OSError, ValueError):
        return {}


def wait(predicate, seconds=6.0):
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


def entry(current, key):
    return next(item for item in current["entries"] if item["key"] == key)


def pixel(px, py):
    from Xlib import X, display as xdisplay
    connection = xdisplay.Display(display)
    image = connection.screen().root.get_image(px, py, 1, 1, X.ZPixmap, 0xFFFFFFFF)
    connection.close()
    return (image.data[2], image.data[1], image.data[0])


def click(key, button=1, double=False, modifiers=None):
    cx, cy = entry(state(), key)["center"]
    x("xdotool", "mousemove", str(cx), str(cy))
    time.sleep(0.15)
    if modifiers:
        x("xdotool", "keydown", modifiers)
    x("xdotool", "click", *(["--repeat", "2", "--delay", "80"] if double else []), str(button))
    if modifiers:
        x("xdotool", "keyup", modifiers)
    time.sleep(0.4)


def key(*names):
    x("xdotool", "key", *names)
    time.sleep(0.5)


try:
    time.sleep(1.0)
    spawn(["openbox", "--sm-disable"])
    time.sleep(1.0)
    shell = spawn([sys.executable, str(HERE / "winlux-desktop-shell.py")])
    current = wait(lambda s: s["entries"] and s["windows"][0]["origin"] == [0, 0])
    window = current.get("windows", [{}])[0]
    ok(window.get("geometry") == [0, 0, 1600, 900] and window.get("origin") == [0, 0], f"bureau plein écran ({window})")
    xids = x("xdotool", "search", "--classname", "^winlux-desktop$").split()
    ok(any("_NET_WM_WINDOW_TYPE_DESKTOP" in x("xprop", "-id", xid, "_NET_WM_WINDOW_TYPE") for xid in xids),
       "fenêtre de type DESKTOP")
    time.sleep(0.5)
    ok(pixel(800, 600) == (200, 40, 30), f"fond d'écran choisi ({pixel(800, 600)})")
    keys = [item["key"] for item in current.get("entries", [])]
    ok(keys == ["system:trash", "file:calc.desktop", "file:notes.txt", "file:photo.png", "file:Projets", "file:zz-geante.png"],
       f"Corbeille puis fichiers, sans caché ni .hidden ({keys})")
    ok(entry(current, "file:calc.desktop")["label"] == "Calculator", "nom du lanceur dans la langue de l'interface")
    ok(entry(current, "system:trash")["cell"] == [0, 0] and entry(current, "file:calc.desktop")["cell"] == [0, 1],
       "rangement en colonne depuis le coin haut gauche")
    ok(entry(current, "system:trash")["icon"] == ["user-trash"], "Corbeille vide")
    ok(entry(current, "file:photo.png")["preview"] and not entry(current, "file:zz-geante.png")["preview"],
       "aperçu d'image, sauf pour une image démesurée")

    (config / "winlux/wallpaper.json").write_text(json.dumps({"default": str(work / "bleu.png")}))
    wait(lambda s: s["windows"][0]["wallpaper"].endswith("bleu.png"))
    time.sleep(0.4)
    ok(pixel(800, 600) == (30, 60, 200), f"fond changé à chaud ({pixel(800, 600)})")

    (desk / "nouveau.txt").write_text("x")
    current = wait(lambda s: any(item["key"] == "file:nouveau.txt" for item in s["entries"]))
    ok(any(item["key"] == "file:nouveau.txt" for item in current["entries"]), "fichier ajouté : il apparaît")
    (desk / "nouveau.txt").unlink()
    current = wait(lambda s: all(item["key"] != "file:nouveau.txt" for item in s["entries"]))
    ok(all(item["key"] != "file:nouveau.txt" for item in current["entries"]), "fichier retiré : il disparaît")

    click("file:notes.txt")
    current = wait(lambda s: s["selected"] == ["file:notes.txt"])
    ok(current["selected"] == ["file:notes.txt"], "clic : sélection")
    click("file:photo.png", modifiers="ctrl")
    current = wait(lambda s: len(s["selected"]) == 2)
    ok(sorted(current["selected"]) == ["file:notes.txt", "file:photo.png"], "Ctrl + clic : ajout à la sélection")
    key("Down")
    current = wait(lambda s: s["selected"] == ["file:Projets"])
    ok(current["selected"] == ["file:Projets"], f"flèche bas : icône suivante ({current['selected']})")
    a = entry(current, "file:calc.desktop")["center"]
    b = entry(current, "file:notes.txt")["center"]
    x("xdotool", "mousemove", str(a[0] + 60), str(a[1] - 5), "mousedown", "1")
    x("xdotool", "mousemove", str(b[0] + 10), str(b[1] + 10))
    time.sleep(0.2)
    x("xdotool", "mousemove", str(b[0] - 10), str(b[1] + 20), "mouseup", "1")
    current = wait(lambda s: sorted(s["selected"]) == ["file:calc.desktop", "file:notes.txt"])
    ok(sorted(current["selected"]) == ["file:calc.desktop", "file:notes.txt"],
       f"rectangle de sélection ({current['selected']})")
    key("ctrl+a")
    current = wait(lambda s: len(s["selected"]) == 6)
    ok(len(current["selected"]) == 6, "Ctrl+A : tout")

    click("file:notes.txt", double=True)
    time.sleep(0.6)
    opened = (work / "ouvert").read_text() if (work / "ouvert").exists() else ""
    ok(f"winlux-open {desk / 'notes.txt'}" in opened, f"double-clic sur un fichier : winlux-open ({opened!r})")
    click("file:Projets", double=True)
    click("system:trash", double=True)
    time.sleep(0.6)
    opened = (work / "ouvert").read_text() if (work / "ouvert").exists() else ""
    ok(f"winlux-shell-app explorer {desk / 'Projets'}" in opened, "dossier : ouvert dans l'Explorateur")
    ok(f"winlux-shell-app explorer {home / '.local/share/Trash/files'}" in opened, "Corbeille : ouverte dans l'Explorateur")

    click("file:calc.desktop", double=True)
    time.sleep(1.0)
    dialogs = x("xdotool", "search", "--name", "^$").split() + x("xdotool", "search", "--class", "winlux-desktop-shell").split()
    asked = bool(x("xdotool", "search", "--onlyvisible", "--name", ".").split()) and not (work / "lanceur").exists()
    ok(asked, "lanceur non approuvé : rien n'est lancé sans réponse")
    question = x("xdotool", "search", "--onlyvisible", "--name", "approved").split()
    ok(bool(question), "lanceur non approuvé : la question est posée")
    key("Escape")
    time.sleep(0.5)
    ok(not (work / "lanceur").exists(), "question refusée : lanceur non lancé")
    ok(not x("xdotool", "search", "--onlyvisible", "--name", "approved").split(), "question refusée : elle se ferme")
    launcher = desk / "calc.desktop"
    metadata = subprocess.run(["gio", "set", str(work / "rouge.png"), "metadata::winlux-test", "1"], env=env,
                              capture_output=True, timeout=10).returncode == 0
    if not metadata:
        print("SAUTÉ approbation des lanceurs : métadonnées GIO indisponibles (gvfs)")
    launcher.chmod(0o755)
    import hashlib
    good = hashlib.sha256(launcher.read_bytes()).hexdigest()
    x("gio", "set", str(launcher), "metadata::trusted", "true")
    x("gio", "set", str(launcher), "metadata::xfce-exe-checksum", "0" * 64)
    click("file:calc.desktop", double=True)
    time.sleep(1.0)
    ok(bool(x("xdotool", "search", "--onlyvisible", "--name", "approved").split()) and not (work / "lanceur").exists(),
       "lanceur modifié après approbation (ou marque absente) : la question revient")
    key("Escape")
    if metadata:
        x("gio", "set", str(launcher), "metadata::xfce-exe-checksum", good)
        click("file:calc.desktop", double=True)
        end = time.monotonic() + 4
        while not (work / "lanceur").exists() and time.monotonic() < end:
            time.sleep(0.2)
        ok((work / "lanceur").exists(), "lanceur approuvé et inchangé : lancé sans question")
        launcher.chmod(0o644)

    click("file:notes.txt")
    active = x("xdotool", "getactivewindow", "getwindowname").strip()
    key("F2")
    renaming = x("xdotool", "getactivewindow", "getwindowname").strip()
    ok(active == "winlux-desktop" and renaming == "Rename", f"F2 : boîte Renommer au premier plan ({active} → {renaming})")
    time.sleep(0.5)
    x("xdotool", "key", "ctrl+a")
    x("xdotool", "type", "--delay", "20", "compte-rendu.txt")
    key("Return")
    current = wait(lambda s: any(item["key"] == "file:compte-rendu.txt" for item in s["entries"]))
    ok((desk / "compte-rendu.txt").exists() and not (desk / "notes.txt").exists(),
       "F2 : renommé (" + " | ".join(x("xdotool", "getwindowname", w).strip() for w in x("xdotool", "search", "--onlyvisible", "--name", ".").split()) + ")")
    ok(any(item["key"] == "file:compte-rendu.txt" and item["cell"] == [0, 2] for item in current["entries"]),
       "renommé : il garde sa place")

    click("file:compte-rendu.txt")
    key("ctrl+c")
    clip = subprocess.run([sys.executable, "-c", "import gi;gi.require_version('Gtk','3.0');from gi.repository import Gtk,Gdk;"
                           "c=Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD);d=c.wait_for_contents(Gdk.Atom.intern('x-special/gnome-copied-files',False));"
                           "print(d.get_data().decode() if d else '')"], env=env, capture_output=True, text=True, timeout=10).stdout
    ok(clip.startswith("copy\nfile://") and "compte-rendu.txt" in clip, f"Ctrl+C : fichiers dans le presse-papiers ({clip[:40]!r})")

    key("Delete")
    current = wait(lambda s: all(item["key"] != "file:compte-rendu.txt" for item in s["entries"]))
    trashed = home / ".local/share/Trash/files/compte-rendu.txt"
    ok(trashed.exists() and not (desk / "compte-rendu.txt").exists(), "Suppr : à la Corbeille")
    current = wait(lambda s: entry(s, "system:trash")["icon"] == ["user-trash-full"])
    ok(entry(current, "system:trash")["icon"] == ["user-trash-full"], "Corbeille pleine")

    x("xdotool", "mousemove", "900", "500")
    x("xdotool", "click", "3")
    current = wait(lambda s: s["menu"])
    ok(current.get("menu"), "clic droit sur le fond : menu du Bureau")
    key("Down")
    key("Return")
    time.sleep(0.8)
    ok((work / "menu").exists(), "entrée du menu du Bureau lancée")
    click("system:trash", button=3)
    current = wait(lambda s: s["menu"])
    ok(current.get("menu"), "clic droit sur la Corbeille : son menu")
    key("Escape")

    start = entry(state(), "file:photo.png")
    x("xdotool", "mousemove", str(start["center"][0]), str(start["center"][1]), "mousedown", "1")
    for step in range(1, 9):
        x("xdotool", "mousemove", str(start["center"][0] + step * 40), str(start["center"][1] + step * 10))
        time.sleep(0.05)
    x("xdotool", "mouseup", "1")
    current = wait(lambda s: entry(s, "file:photo.png")["cell"][0] >= 3)
    moved = entry(current, "file:photo.png")["cell"]
    stored = json.loads((config / "winlux/desktop.json").read_text()).get("positions", {})
    ok(moved[0] >= 3 and stored.get("file:photo.png") == moved, f"glisser : icône déplacée, place gardée ({moved})")

    data = json.loads((config / "winlux/desktop.json").read_text())
    data["icons"] = {"filesystem": True}
    (config / "winlux/desktop.json").write_text(json.dumps(data))
    current = wait(lambda s: any(item["key"] == "system:computer" for item in s["entries"]))
    ok(any(item["key"] == "system:computer" for item in current["entries"]), "Ce PC activé : il apparaît")
    xfce = config / "xfce4/xfconf/xfce-perchannel-xml/xfce4-desktop.xml"
    xfce.parent.mkdir(parents=True)
    xfce.write_text('<?xml version="1.0"?><channel name="xfce4-desktop" version="1.0"><property name="desktop-icons" type="empty">'
                    '<property name="file-icons" type="empty"><property name="show-home" type="bool" value="true"/></property>'
                    '</property></channel>')
    current = wait(lambda s: any(item["key"] == "system:home" for item in s["entries"]))
    ok(any(item["key"] == "system:home" for item in current["entries"]), "ancien réglage d'xfdesktop repris")

    spawn([sys.executable, "-c", r'''
import gi
gi.require_version("Gtk", "3.0")
from gi.repository import Gtk, Gdk
from Xlib import display, Xatom
w = Gtk.Window(); w.set_type_hint(Gdk.WindowTypeHint.DOCK); w.set_decorated(False)
w.move(0, 0); w.set_default_size(76, 900); w.show_all()
d = display.Display(); x = d.create_resource_object("window", w.get_window().get_xid())
x.change_property(d.intern_atom("_NET_WM_STRUT_PARTIAL"), Xatom.CARDINAL, 32, [76, 0, 0, 0, 0, 899, 0, 0, 0, 0, 0, 0]); d.flush()
Gtk.main()
'''])
    current = wait(lambda s: s["workarea"] and s["workarea"][0] == 76 and entry(s, "system:trash")["center"][0] > 76 + 30, 8)
    ok(entry(current, "system:trash")["center"][0] > 106, f"barre à gauche : les icônes s'écartent ({current.get('workarea')})")

    data = json.loads((config / "winlux/desktop.json").read_text())
    subprocess.run([sys.executable, str(HERE / "winlux-desktop-shell.py"), "--arrange"], env=env, timeout=20)
    current = wait(lambda s: entry(s, "file:photo.png")["cell"][0] == 0)
    ok(entry(current, "file:photo.png")["cell"][0] == 0, "--arrange : icônes rangées")
    second = subprocess.run([sys.executable, str(HERE / "winlux-desktop-shell.py")], env=env, timeout=20,
                            capture_output=True, text=True)
    ok(second.returncode == 0 and len(x("xdotool", "search", "--classname", "^winlux-desktop$").split()) == len(xids),
       "second lancement : il s'arrête, un seul bureau")

    stat = Path(f"/proc/{shell.pid}/stat")
    def cpu():
        return sum(int(value) for value in stat.read_text().split(")")[1].split()[11:13]) / os.sysconf("SC_CLK_TCK")
    # Le rangement, le second lancement et la barre déplacée laissent du
    # travail en cours (vignettes, nouvelle mise en page), plus long sur un
    # runner chargé (#1404) : on attend que le bureau se calme, 20 s au
    # plus, avant de mesurer. Une boucle sans fin ne se calme jamais et
    # échoue toujours ci-dessous.
    settle = time.time() + 20
    previous = cpu()
    while time.time() < settle:
        time.sleep(2.0)
        now = cpu()
        if now - previous < 0.1:
            break
        previous = now
    before = cpu()
    time.sleep(8.0)
    used = cpu() - before
    ok(used < 0.4, f"au repos : {used:.2f} s de processeur en 8 s")
    ok(shell.poll() is None, "le bureau tourne toujours")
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
    if bus is not None:
        bus.terminate()
        bus.wait(timeout=5)
    log = work / "programs.log"
    if failures and log.exists():
        print("\n".join(line for line in log.read_text(errors="replace").splitlines()[-40:] if "Deprecat" not in line))

shutil.rmtree(work, ignore_errors=True)
if failures:
    print(f"{len(failures)} échec(s)")
    sys.exit(1)
print("OK: bureau de Winlux sans xfdesktop")
