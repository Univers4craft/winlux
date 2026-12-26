#!/usr/bin/python3
"""Paramètres › Accessibilité : l'interrupteur « Sous-titres en direct »
suit Windows + Ctrl + L pendant que la page est affichée (#907).

Test VM du 21 décembre 2026 : la bande s'ouvrait par le raccourci, mais
l'interrupteur restait éteint jusqu'au retour sur la page. Ici, sous Xvfb
avec le vrai GTK : un faux winlux-speech (sortie audio présente), puis un
processus « speech » inscrit dans speech-captions.pid comme le ferait la
bande. L'interrupteur doit s'allumer puis s'éteindre seul, sans relancer
l'outil, et un clic de l'utilisateur doit toujours le piloter.
"""
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
failures = []


def check(condition, message):
    print(("OK   " if condition else "ÉCHEC ") + message, flush=True)
    if not condition: failures.append(message)


tmp = Path(tempfile.mkdtemp(prefix="winlux-captions."))
runtime = tmp / "run"
(runtime / "winlux").mkdir(parents=True, mode=0o700)
os.environ["XDG_RUNTIME_DIR"] = str(runtime)
os.environ.setdefault("WINLUX_LANG", "fr")
bin_dir = tmp / "bin"
bin_dir.mkdir()
fake = bin_dir / "winlux-speech"
fake.write_text("#!/bin/sh\n[ \"$1\" = status ] && printf 'mic=0\\noutput=1\\ncaptions=off\\nengine=0\\nmodel=none\\n'\nexit 0\n")
fake.chmod(0o755)
os.environ["PATH"] = f"{bin_dir}:{os.environ['PATH']}"

settings = runpy.run_path(str(HERE / "winlux-settings.py"), run_name="captions_switch_test")
Gtk, GLib = settings["Gtk"], settings["GLib"]
pages = settings["EXTRA"]
pages.ExtraPages.CAPTIONS_WATCH_MS = 100


def walk(widget):
    yield widget
    if isinstance(widget, Gtk.Container):
        for child in widget.get_children(): yield from walk(child)


def captions_switch(root):
    for widget in walk(root):
        if isinstance(widget, Gtk.Switch):
            parent = widget.get_parent()
            while parent is not None:
                if any(isinstance(w, Gtk.Label) and w.get_text() == "Sous-titres en direct" for w in walk(parent)):
                    if sum(isinstance(w, Gtk.Switch) for w in walk(parent)) == 1: return widget
                    break
                parent = parent.get_parent()
    return None


def pump(seconds):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        while Gtk.events_pending(): Gtk.main_iteration_do(False)
        time.sleep(0.02)


window = settings["Settings"]()
spawned = []
window.spawn = lambda command, *a, **k: spawned.append(list(command))
window.open_page(12)
pump(0.3)
switch = captions_switch(window.body)
check(switch is not None, "page Accessibilité : interrupteur « Sous-titres en direct »")
if switch is None:
    sys.exit(1)
check(not switch.get_active(), "bande fermée : interrupteur éteint")

# Windows + Ctrl + L : la bande s'inscrit dans speech-captions.pid.
band = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(60)", "winlux-speech", "captions"])
(runtime / "winlux" / "speech-captions.pid").write_text(str(band.pid))
pump(0.6)
check(switch.get_active(), "raccourci : l'interrupteur s'allume sans quitter la page (#907)")
check(spawned == [], f"aucune commande relancée en suivant la bande ({spawned})")

# Second raccourci : la bande se ferme.
band.terminate()
band.wait()
pump(0.6)
check(not switch.get_active(), "bande fermée par le raccourci : l'interrupteur s'éteint")
check(spawned == [], "toujours aucune commande relancée")

# Le clic de l'utilisateur pilote toujours l'outil.
switch.set_active(True)
pump(0.05)
check(spawned and spawned[-1][-2:] == ["captions", "start"], f"clic : « captions start » ({spawned})")

# Page quittée : la surveillance s'arrête avec l'interrupteur.
window.open_page(19)
pump(0.3)
check(captions_switch(window.body) is None, "autre page : plus d'interrupteur des sous-titres")

if failures:
    print(f"ÉCHEC : {len(failures)} vérification(s)")
    sys.exit(1)
print("OK : l'interrupteur des sous-titres suit le raccourci")
