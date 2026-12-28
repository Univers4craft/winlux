#!/usr/bin/python3
"""Diaporama rapide (#1298) : 10, 20 ou 30 s, sans winlux-personalize à
chaque image, sans XFCE, sans écriture disque à chaque tour, et des copies à
la taille de l'écran faites une fois pour toutes."""
import json
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
AMBIANCE = HERE / "winlux-ambiance.py"
failures = []


def ok(condition, label):
    print(("OK   " if condition else "ÉCHEC ") + label)
    if not condition: failures.append(label)


with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    config, runtime, cache, tools = root / "config", root / "run", root / "cache", root / "bin"
    for path in (config / "winlux", runtime, tools): path.mkdir(parents=True)
    photos = root / "photos"
    photos.mkdir()
    for name in ("a.jpg", "b.jpg", "c.jpg"): (photos / name).write_bytes(b"x")
    log = root / "calls.log"
    # Faux winlux-personalize et xfconf-query : chaque appel est noté.
    fake = tools / "personalize"
    fake.write_text(f'#!/bin/sh\necho "personalize $*" >> "{log}"\n')
    (tools / "xfconf-query").write_text(
        f'#!/bin/sh\necho "xfconf $*" >> "{log}"\n'
        'case "$*" in *" -l"*) echo /backdrop/screen0/monitorVirtual-1/workspace0/last-image;'
        ' echo /backdrop/screen0/monitorVirtual-1/workspace0/color-style;; esac\n')
    for tool in tools.iterdir(): tool.chmod(0o755)
    os.environ.update(XDG_CONFIG_HOME=str(config), XDG_RUNTIME_DIR=str(runtime), XDG_CACHE_HOME=str(cache),
                      WINLUX_PERSONALIZE=str(fake), PATH=f"{tools}:{os.environ['PATH']}")

    def calls():
        lines = log.read_text().splitlines() if log.exists() else []
        log.unlink(missing_ok=True)
        return lines

    def cli(*args):
        return subprocess.run([sys.executable, "-I", str(AMBIANCE), *args], capture_output=True, text=True,
                              timeout=30, env=dict(os.environ, WINLUX_AMBIANCE_FAKE=str(root / "gamma")))

    m = runpy.run_path(str(AMBIANCE), run_name="diaporama_test")

    # Intervalles : 10, 20, 30 s proposés ; ancien réglage en minutes repris.
    ok(m["SLIDE_SECONDS"][:3] == ("10", "20", "30"), "10, 20 et 30 secondes proposées")
    conf = config / "winlux/ambiance.conf"
    conf.write_text("WALLPAPER=slideshow\nSLIDE_MINUTES=10\n")
    ok(m["load"]()["SLIDE_SECONDS"] == "600", "ancien SLIDE_MINUTES=10 relu comme 600 s")
    ok(cli("set", "SLIDE_SECONDS", "10").returncode == 0, "set SLIDE_SECONDS 10")
    ok(m["load"]()["SLIDE_SECONDS"] == "10", "10 s gardées")
    ok(cli("set", "SLIDE_SECONDS", "7").returncode == 2, "7 s refusées")
    ok(cli("set", "SLIDE_MINUTES", "30").returncode == 0 and m["load"]()["SLIDE_SECONDS"] == "1800",
       "ancienne commande SLIDE_MINUTES 30 = 1800 s")
    ok("slide_seconds=1800" in cli("status").stdout, "status donne slide_seconds")

    # Cadence tenue à l'échéance, pas au réveil du démon.
    show = dict(m["DEFAULTS"], WALLPAPER="slideshow", SLIDE_FOLDER=str(photos), SLIDE_SECONDS="10")
    m["slideshow_due"](show, 1000.0)
    ok(float(show["SLIDE_NEXT"]) == 1010.0, "première image : suivante 10 s plus tard")
    m["slideshow_due"](show, 1010.9)
    ok(float(show["SLIDE_NEXT"]) == 1020.0, "réveil 0,9 s en retard : l'échéance suivante ne glisse pas")
    m["slideshow_due"](show, 1100.0)
    ok(float(show["SLIDE_NEXT"]) == 1110.0, "après une longue pause : repart de maintenant")

    # Position du diaporama en mémoire vive : ambiance.conf n'est pas réécrit.
    values = m["load"]()
    values.update(WALLPAPER="slideshow", SLIDE_FOLDER=str(photos), SLIDE_SECONDS="10")
    m["save"](values)
    before = conf.stat().st_mtime_ns, conf.read_text()
    values.update(SLIDE_INDEX="2", SLIDE_NEXT="12345.0")
    m["save"](values)
    ok((conf.stat().st_mtime_ns, conf.read_text()) == before, "ambiance.conf intact quand seule la position change")
    ok("SLIDE_INDEX" not in conf.read_text(), "position absente d'ambiance.conf")
    ok(m["load"]()["SLIDE_INDEX"] == "2", "position relue depuis $XDG_RUNTIME_DIR")

    # Image posée par le démon : wallpaper.json et xfconf, sans winlux-personalize.
    calls()
    values = m["load"]()
    values.update(SLIDE_INDEX="-1", SLIDE_NEXT="0")
    m["follow_appearance"](values, m["now"](), epoch=5000.0, fast=True)
    stored = json.loads((config / "winlux/wallpaper.json").read_text())
    log_lines = calls()
    ok(stored == {"default": str(photos / "a.jpg")}, "wallpaper.json : première image")
    ok(not any(line.startswith("personalize") for line in log_lines), "winlux-personalize pas lancé")
    ok(any(line.endswith(f"last-image -s {photos / 'a.jpg'}") for line in log_lines), "xfdesktop suit par xfconf")
    ok(not any("color-style -s" in line for line in log_lines), "seules les propriétés last-image sont écrites")
    m["follow_appearance"](values, m["now"](), epoch=5011.0, fast=True)
    ok(json.loads((config / "winlux/wallpaper.json").read_text())["default"] == str(photos / "b.jpg"), "image suivante")
    ok(sum(" -l" in line for line in calls()) == 0, "liste des écrans xfconf gardée d'un tour à l'autre")

    # Sans XFCE : xfconf-query absent, wallpaper.json seul.
    (tools / "xfconf-query").unlink()
    os.environ["PATH"] = f"{tools}:/usr/bin:/bin"
    if shutil.which("xfconf-query"):
        print("xfconf-query installé ici : cas sans XFCE simulé en le masquant")
        m["shutil"].which = lambda name, _which=shutil.which: None if name == "xfconf-query" else _which(name)
    m["follow_appearance"](values, m["now"](), epoch=5022.0, fast=True)
    ok(json.loads((config / "winlux/wallpaper.json").read_text())["default"] == str(photos / "c.jpg"),
       "sans XFCE : l'image change quand même")
    ok(not any(line.startswith("personalize") for line in calls()), "sans XFCE : toujours sans winlux-personalize")

    # Copies à la taille de l'écran (prepare), si GdkPixbuf est là.
    try:
        import gi
        gi.require_version("GdkPixbuf", "2.0")
        from gi.repository import GdkPixbuf
    except (ImportError, ValueError):
        GdkPixbuf = None
    if GdkPixbuf is None:
        print("Copies non vérifiées : GdkPixbuf absent")
    else:
        for name in ("a.jpg", "b.jpg", "c.jpg"): (photos / name).unlink()
        big = GdkPixbuf.Pixbuf.new(GdkPixbuf.Colorspace.RGB, False, 8, 800, 600)
        big.fill(0x336699ff)
        big.savev(str(photos / "grande.png"), "png", [], [])
        small = GdkPixbuf.Pixbuf.new(GdkPixbuf.Colorspace.RGB, False, 8, 200, 150)
        small.fill(0x993366ff)
        small.savev(str(photos / "petite.png"), "png", [], [])
        (cache / "winlux/diaporama").mkdir(parents=True)
        (cache / "winlux/diaporama/ancienne.jpg").write_bytes(b"x")
        ok(m["prepare"](str(photos), size=(200, 100)) == 0, "prepare")
        copy = m["screen_copy"](str(photos / "grande.png"))
        ok(copy != str(photos / "grande.png") and copy.endswith(".jpg"), "grande image : copie JPEG")
        _f, width, height = GdkPixbuf.Pixbuf.get_file_info(copy)
        ok((width, height) == (200, 150), f"copie qui couvre l'écran sans déformer ({width}x{height})")
        ok(m["screen_copy"](str(photos / "petite.png")) == str(photos / "petite.png"), "petite image servie telle quelle")
        ok(not (cache / "winlux/diaporama/ancienne.jpg").exists(), "copies d'avant retirées")
        ok(not m["missing_copies"](m["slideshow_images"](photos)), "rien à refaire")
        os.utime(photos / "grande.png", ns=(1, 1))
        ok(m["screen_copy"](str(photos / "grande.png")) == str(photos / "grande.png"), "image modifiée : l'originale, pas la vieille copie")
        ok(m["missing_copies"](m["slideshow_images"](photos)), "image modifiée : copie à refaire")

# Paramètres : 10, 20 et 30 secondes, traduites.
pages = (HERE / "winlux-settings-pages.py").read_text(encoding="utf-8")
for text in ("'10 secondes': ('10 seconds'", "'20 secondes'", "'30 secondes'", '"set", "SLIDE_SECONDS"', '"slide_seconds"'):
    ok(text in pages, f"Paramètres : {text}")
# Bureau natif : wallpaper.json relu seul, image décodée à la taille de l'écran.
shell = (HERE / "winlux-desktop-shell.py").read_text(encoding="utf-8")
ok("self.schedule_wallpaper" in shell and "new_from_file_at_scale(self.wallpaper" in shell, "bureau natif : fond relu seul, décodé à l'échelle")

if failures:
    print(f"{len(failures)} échec(s)")
    sys.exit(1)
print("diaporama rapide : OK")
