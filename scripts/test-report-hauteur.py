#!/usr/bin/python3
"""La fenêtre « Signaler un problème » tient dans l'écran (#51).

Plantage avec vérifications dépliées (un ⚠) et aperçu ouvert : la fenêtre
mesurait 1 224 px sur un écran 1080p, « Envoyer le rapport » et « Ne pas envoyer » sous le
bord. Lancé sous Xvfb (1366×768 en CI) : la fenêtre doit tenir dans la
zone de travail et ses boutons y être visibles.

Mode clair (#107) : avec le gtk.css clair du compte, le contenu défilant
garde le fond sombre de la fenêtre (son texte est blanc)."""
import faulthandler
import os
from pathlib import Path
import runpy
import tempfile

faulthandler.dump_traceback_later(90, exit=True)
tmp = Path(tempfile.mkdtemp())
for key, sub in (("WINLUX_REPORT_CONF", "report.conf"), ("WINLUX_REPORT_DEFAULTS", "defaults.conf"),
                 ("WINLUX_JOURNAL_DIR", "journal"), ("WINLUX_RUN_DIR", "run"),
                 ("WINLUX_NETWORK_LOG_DIR", "netlog"), ("XDG_STATE_HOME", "state"),
                 ("WINLUX_PSTORE", "pstore"), ("WINLUX_REPORT_ACCOUNT", "config/github-account.json")):
    os.environ[key] = str(tmp / sub)
(tmp / "journal").mkdir()
(tmp / "run").mkdir()
r = runpy.run_path(str(Path(__file__).with_name("winlux-report.py")), run_name="report_test")

import gi
gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
from gi.repository import Gtk, Gdk, GLib

crash = r["parse_crash_log"]("""[CRASH] ts=100 sig=11 stop=APPLICATION_FAILURE exception=EXCEPTION_ACCESS_VIOLATION code=0x00000000c0000005 exe=plante.exe module=plante.exe+0x1004 pid=42
  path=/root/Bureau/plante.exe
  rip=0x0000000140001004 rsp=0x00007f0000001000 rbp=0x0
  rax=0x0 rcx=0x0 rdx=0x0 addr=0x0000000000000010
  frame#0 0x0000000140001004 plante.exe+0x1004
""")[0]
report = r["Report"](crash, language="fr")
# Comme dans la VM : une vérification en alerte déplie le volet, et des étapes.
report.checks = [(False, "Disque presque plein : 1,1 Go libres sur /. Libérez de la place.")] + [
    (True, f"Vérification {n}") for n in range(4)]
report.steps = [(100 + n, f"Étape {n} avant le problème") for n in range(6)]

found = {}
def measure():
    try:
        collect()
    finally:
        Gtk.main_quit()
    return False

def collect():
    windows = [w for w in Gtk.Window.list_toplevels() if w.get_title() and "Winlux" in w.get_title()]
    win = windows[0]
    display = Gdk.Display.get_default()
    monitor = display.get_primary_monitor() or display.get_monitor(0)
    area = monitor.get_workarea()
    _, y = win.get_position()
    found["area"] = (area.y, area.height)
    found["win"] = (y, win.get_allocated_height())
    buttons = []
    def walk(widget):
        if isinstance(widget, Gtk.Button) and not isinstance(widget, Gtk.LinkButton) and widget.get_mapped():
            _, by = widget.translate_coordinates(win, 0, 0)
            buttons.append((widget.get_label(), by + widget.get_allocated_height()))
        if isinstance(widget, Gtk.Container):
            for child in widget.get_children():
                walk(child)
    walk(win)
    found["buttons"] = buttons
    viewports = []
    def viewport(widget):
        if isinstance(widget, Gtk.Viewport): viewports.append(widget)
        if isinstance(widget, Gtk.Container):
            for child in widget.get_children(): viewport(child)
    viewport(win)
    found["viewports"] = [v.get_style_context().get_property("background-color", Gtk.StateFlags.NORMAL) for v in viewports]

# gtk.css d'un compte en mode clair (winlux-personalize, priorité « utilisateur »).
light = Gtk.CssProvider()
light.load_from_data(b"window, list, viewport {background-color:#f3f5fa; color:#202430;}")
Gtk.StyleContext.add_provider_for_screen(Gdk.Screen.get_default(), light, Gtk.STYLE_PROVIDER_PRIORITY_USER)

real_main = Gtk.main
def main():
    GLib.timeout_add(1500, measure)
    real_main()
Gtk.main = main
r["gui"](report, r["config"]())

area_y, area_h = found["area"]
win_y, win_h = found["win"]
failures = []
if win_h > area_h:
    failures.append(f"fenêtre de {win_h} px pour une zone de travail de {area_h} px")
labels = {label: bottom for label, bottom in found["buttons"]}
for wanted in ("Envoyer", "Ne pas envoyer"):
    bottom = next((b for label, b in labels.items() if label and label.startswith(wanted)), None)
    if bottom is None:
        failures.append(f"bouton « {wanted} » introuvable ({sorted(l for l in labels if l)})")
    elif win_y + bottom > area_y + area_h:
        failures.append(f"bouton « {wanted} » hors de l'écran (bas à {win_y + bottom} px, écran {area_y + area_h} px)")
for color in found["viewports"]:
    if 0.2126 * color.red + 0.7152 * color.green + 0.0722 * color.blue > 0.4:
        failures.append(f"contenu sur fond clair en mode clair ({color.to_string()}), texte blanc illisible (#107)")
if not found["viewports"]:
    failures.append("contenu défilant introuvable")
if failures:
    raise SystemExit("ÉCHEC : " + " ; ".join(failures))
print(f"OK: fenêtre {win_h} px dans {area_h} px, boutons visibles")
