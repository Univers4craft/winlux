#!/usr/bin/python3
"""Store, Bibliothèque : les mises à jour du système comptent (Forgejo #100).

À lancer dans un affichage X dédié (xvfb-run, écran 1920×1080), après la
compilation du runtime et de gui_demo.exe. Le Store (shell PE) s'ouvre sur
un index où aucune application n'a de mise à jour ; seul le nombre de mises
à jour du système (`system_updates=`) change d'un passage à l'autre. Le test
clique vraiment (XTest) sur « Bibliothèque » et lit ce que le Store a
dessiné grâce à WINLUX_CONTRAST_AUDIT.

Attendu :
- 17 mises à jour du système : « Mises à jour (17) », « 17 mises à jour du
  système Linux (apt) incluses dans « Tout mettre à jour ». », et pas
  « Tout est à jour. » ;
- 1 : « Mises à jour (1) » et le singulier « 1 mise à jour … incluse … » ;
- 0 : « Mises à jour (0) » et « Tout est à jour. ».

    test-store-maj-systeme-xvfb.py [--runtime target/release/winlux]
                                   [--testdir target/x86_64-pc-windows-msvc/release]
"""
import argparse
import ctypes
import os
from pathlib import Path
import signal
import subprocess
import tempfile
import time

project = Path(__file__).resolve().parent.parent
# « Bibliothèque » dans le rail du Store, fenêtre à sa place par défaut sur un
# écran 1920×1080, sans gestionnaire de fenêtres.
LIBRARY = (144, 615)
UP_TO_DATE = "Tout est à jour."
SUFFIX_MANY = " mises à jour du système Linux (apt) incluses dans « Tout mettre à jour »."
SUFFIX_ONE = " mise à jour du système Linux (apt) incluse dans « Tout mettre à jour »."

failures = []


def check(condition, label):
    print(("ok   " if condition else "ÉCHEC ") + label)
    if not condition:
        failures.append(label)


def drawn(report):
    try:
        lines = report.read_text(encoding="cp1252", errors="replace").splitlines()
    except OSError:
        return []
    return [(line.split("\t") + ["", "", ""])[3] for line in lines]


def wait(condition, seconds):
    end = time.time() + seconds
    while time.time() < end:
        if condition():
            return True
        time.sleep(0.2)
    return condition()


def library_texts(runtime, demo, system_updates):
    """Ouvre la Bibliothèque avec `system_updates` mises à jour du système ;
    renvoie les textes dessinés."""
    with tempfile.TemporaryDirectory() as temp:
        temp = Path(temp)
        home, run = temp / "home", temp / "run"
        for d in (home / ".local/share/winlux", run):
            d.mkdir(parents=True)
        (home / ".local/share/winlux/personnalisation.conf").write_text("oobe=done\n")
        report = temp / "texte.txt"
        lines = ["sources=apt", "refreshing=0", f"updated={int(time.time())}", "updates=0",
                 f"system_updates={system_updates}",
                 "app=apt:vlc|multimedia|vlc|Logiciel vlc|Ed|a|||100||Ubuntu|1|",
                 "app=apt:gimp|graphisme|gimp|Logiciel gimp|Ed|i|||100||Ubuntu|1|"]
        (run / "store.txt").write_text("\n".join(lines) + "\n")
        environment = dict(os.environ, HOME=str(home), WINLUX_DRIVE_C=str(home),
                           XDG_CONFIG_HOME=str(home / ".config"), XDG_DATA_HOME=str(home / ".local/share"),
                           WINLUX_STORE_RUN=str(run), WINLUX_NATIVE_SHELL="1", WINLUX_SHELL_APP="store",
                           WINLUX_LANG="fr", WINLUX_AUDIO="null", WINLUX_NO_SPLASH="1", WINLUX_NO_LOGIN="1",
                           WINLUX_NO_OOBE="1", WINLUX_CONTRAST_AUDIT=str(report), WINLUX_CONTRAST_MINIMUM="2100")
        process = subprocess.Popen([runtime, str(demo)], env=environment, stdout=subprocess.DEVNULL,
                                   stderr=subprocess.DEVNULL, start_new_session=True)
        x11, xtst = ctypes.CDLL("libX11.so.6"), ctypes.CDLL("libXtst.so.6")
        x11.XOpenDisplay.restype = ctypes.c_void_p
        x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
        x11.XSync.argtypes = [ctypes.c_void_p, ctypes.c_int]
        x11.XCloseDisplay.argtypes = [ctypes.c_void_p]
        xtst.XTestFakeMotionEvent.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_int, ctypes.c_int,
                                              ctypes.c_ulong]
        xtst.XTestFakeButtonEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]
        display = x11.XOpenDisplay(None)
        try:
            if not wait(lambda: "Bibliothèque" in drawn(report), 20):
                return None
            time.sleep(1)
            xtst.XTestFakeMotionEvent(display, -1, LIBRARY[0], LIBRARY[1], 0)
            x11.XSync(display, 0)
            time.sleep(0.3)
            xtst.XTestFakeButtonEvent(display, 1, 1, 0)
            xtst.XTestFakeButtonEvent(display, 1, 0, 0)
            x11.XSync(display, 0)
            wait(lambda: any(s.startswith("Mises à jour (") for s in drawn(report)), 5)
            time.sleep(1)
            return set(drawn(report))
        finally:
            x11.XCloseDisplay(display)
            try:
                os.killpg(process.pid, signal.SIGTERM)
                process.wait(timeout=5)
            except (ProcessLookupError, subprocess.TimeoutExpired):
                try:
                    os.killpg(process.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--runtime", default=str(project / "target/release/winlux"))
    parser.add_argument("--testdir", default=str(project / "target/x86_64-pc-windows-msvc/release"))
    args = parser.parse_args()
    demo = Path(args.testdir) / "gui_demo.exe"
    if not Path(args.runtime).is_file() or not demo.is_file():
        print(f"runtime ou gui_demo.exe absent ({args.runtime}, {demo})")
        return 1
    seen = library_texts(args.runtime, demo, 17)
    check(seen is not None, "17 : le Store s'ouvre")
    seen = seen or set()
    check("Mises à jour (17)" in seen, "17 : l'en-tête dit « Mises à jour (17) »")
    check("17" + SUFFIX_MANY in seen, "17 : la ligne du système est au pluriel")
    check(UP_TO_DATE not in seen, "17 : « Tout est à jour. » n'est pas affiché")
    if failures:
        print("textes dessinés :", sorted(seen)[:80])
    seen = library_texts(args.runtime, demo, 1) or set()
    check("Mises à jour (1)" in seen, "1 : l'en-tête dit « Mises à jour (1) »")
    check("1" + SUFFIX_ONE in seen, "1 : la ligne du système est au singulier")
    check(UP_TO_DATE not in seen, "1 : « Tout est à jour. » n'est pas affiché")
    seen = library_texts(args.runtime, demo, 0) or set()
    check("Mises à jour (0)" in seen, "0 : l'en-tête dit « Mises à jour (0) »")
    check(UP_TO_DATE in seen, "0 : « Tout est à jour. » est affiché")
    check(not any("(apt)" in s for s in seen), "0 : aucune ligne pour le système")
    if failures:
        print(f"\n{len(failures)} contrôle(s) en échec")
        return 1
    print("OK : la Bibliothèque du Store compte les mises à jour du système")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
