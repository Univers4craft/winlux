#!/usr/bin/python3
"""Bac à sable pour un .exe inconnu (#3474).

    python3 -B scripts/test-sandbox.py

Logique pure (ligne bwrap, dossiers connus, environnement), puis un vrai
passage sous bubblewrap avec un faux winlux-open qui essaie de lire et
d'écrire hors du profil jetable. Le passage réel est sauté, en le disant, si
bubblewrap manque ou si le noyau refuse les espaces de noms.
"""
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
sb = runpy.run_path(str(ROOT / "scripts/winlux-sandbox.py"), run_name="winlux_sandbox")
failures = []


def ok(condition, label):
    print(("ok    " if condition else "ÉCHEC ") + label)
    if not condition: failures.append(label)


def pairs(cmd, flag):
    return [tuple(cmd[i + 1:i + 3]) for i, value in enumerate(cmd) if value == flag]


def check_pure():
    home = Path("/home/camille")
    dirs = 'XDG_DOWNLOAD_DIR="$HOME/Téléchargements"\nXDG_DESKTOP_DIR="$HOME/Bureau"\nXDG_MUSIC_DIR="/autre/Musique"\n# x\n'
    known = sb["user_dirs"](home, dirs)
    ok(known == {"DOWNLOAD": home / "Téléchargements", "DESKTOP": home / "Bureau", "MUSIC": Path("/autre/Musique")},
       "user-dirs.dirs lu ($HOME remplacé, chemins absolus gardés)")
    present = {"/dev/dri", "/home", "/root", "/mnt", "/media", "/tmp", "/run", "/run/media", "/var/tmp",
               "/run/user/1000/pulse/native", "/run/systemd/resolve/stub-resolv.conf", "/run/winlux/control.txt",
               "/run/winlux-root.sock", "/run/winlux/drives/N"}
    common = dict(home=home, profile=Path("/home/camille/.cache/winlux/bac-a-sable/ab"), runtime_dir="/run/user/1000",
                  opener="/usr/bin/winlux-open", exists=lambda p: p in present,
                  realpath=lambda p: "/run/systemd/resolve/stub-resolv.conf", known=known)
    cmd = sb["build_command"](home / "Téléchargements/setup.exe", ["/S"], **common)
    tmpfs = [cmd[i + 1] for i, value in enumerate(cmd) if value == "--tmpfs"]
    for hidden in ("/home", "/root", "/mnt", "/media", "/run", "/run/media", "/tmp"):
        ok(hidden in tmpfs, f"{hidden} caché par un tmpfs")
    ok("/srv" not in tmpfs, "dossier absent : pas de tmpfs inutile")
    ok(cmd[1:4] == ["--ro-bind", "/", "/"], "système en lecture seule d'abord")
    ok("--cap-drop" in cmd and "--die-with-parent" in cmd and "--unshare-pid" in cmd, "capacités retirées, PID isolés")
    ok("--unshare-net" not in cmd, "réseau gardé par défaut")
    ok("--unshare-net" in sb["build_command"](home / "x.exe", [], network=False, **common), "--sans-reseau coupe le réseau")
    binds = pairs(cmd, "--bind")
    ok(binds == [(str(common["profile"]), str(home))], "seul le profil jetable est en écriture, à la place du dossier personnel")
    ok(cmd.index("--bind") > cmd.index("/home"), "profil monté après le tmpfs de /home")
    ro = pairs(cmd, "--ro-bind")
    mounted = {source for source, _ in ro} | {source for source, _ in pairs(cmd, "--ro-bind-try")} | {source for source, _ in binds}
    ok(not any("winlux-root" in m or "drives" in m or m == str(home / "Téléchargements") for m in mounted),
       "ni relais root, ni lecteurs réseau, ni Téléchargements entier")
    ok(("/run/user/1000/pulse/native", "/run/user/1000/pulse/native") in ro, "son PulseAudio repris")
    ok(("/run/systemd/resolve/stub-resolv.conf",) * 2 in ro, "DNS repris")
    ok(("/dev/dri", "/dev/dri") in pairs(cmd, "--dev-bind") and ("/dev/snd", "/dev/snd") not in pairs(cmd, "--dev-bind"),
       "/dev/dri repris, /dev/snd absent non monté")
    ok(cmd[-3:] == ["/usr/bin/winlux-open", str(home / "Téléchargements/setup.exe"), "/S"], "winlux-open lance le programme et ses arguments")
    placement = sb["program_inside"](home / "Téléchargements/setup.exe", home, common["profile"], known)[1]
    ok(placement == ("copy", home / "Téléchargements/setup.exe", common["profile"] / "Téléchargements/setup.exe"),
       "programme de Téléchargements recopié seul")
    placement = sb["program_inside"](home / "setup.exe", home, common["profile"], known)[1]
    ok(placement[0] == "copy", "programme du dossier personnel recopié seul")
    for path, label in ((Path("/home/setup.exe"), "/home"), (Path("/tmp/setup.exe"), "/tmp"), (Path("/setup.exe"), "/"),
                        (home / ".cache/x/setup.exe", "dossier caché"), (home / "Bureau/setup.exe", "Bureau")):
        cmd = sb["build_command"](path, [], **common)
        ok(not any(src in ("/", "/home", "/tmp", str(home / ".cache/x"), str(home / "Bureau")) for src, _ in pairs(cmd, "--ro-bind")[1:]),
           f"programme dans {label} : dossier jamais montré, fichier recopié seul")
    outside = sb["program_inside"](Path("/tmp/setup.exe"), home, common["profile"], known)
    ok(outside == (home / "setup.exe", ("copy", Path("/tmp/setup.exe"), common["profile"] / "setup.exe")),
       "programme hors du dossier personnel : recopié à la racine du profil")
    sans_xdg = sb["program_inside"](home / "Downloads/setup.exe", home, common["profile"], {})
    ok(sans_xdg[1][0] == "copy", "sans user-dirs.dirs : dossier juste sous le dossier personnel jamais montré")
    cle = sb["program_inside"](Path("/media/camille/CLE/setup.exe"), home, common["profile"], known,
                               ismount=lambda p: p == "/media/camille/CLE")
    ok(cle[1][0] == "copy", "programme à la racine d'une clé USB : la clé n'est pas montrée")
    via_link = sb["program_inside"](home / "Jeux/Lien/setup.exe", home, common["profile"], known,
                                    realpath=lambda p: str(p).replace("/home/camille/Jeux/Lien", "/home"))
    ok(via_link[1][0] == "copy", "dossier qui est un lien vers /home : jamais monté")
    moved = sb["program_inside"](Path("/data/camille/Téléchargements/setup.exe"), home, common["profile"], known,
                                 realpath=lambda p: str(p).replace("/home/camille", "/data/camille"))
    ok(moved[1][0] == "copy", "dossier personnel derrière un lien : Téléchargements résolu jamais monté")
    jeu = home / "Jeux/Démo/demo.exe"
    cmd = sb["build_command"](jeu, [], **common)
    ok((str(jeu.parent), str(jeu.parent)) in pairs(cmd, "--ro-bind") and cmd.index(str(jeu.parent)) > cmd.index("--bind"),
       "programme d'un autre dossier : ce dossier seul, en lecture seule, après le profil")
    env = sb["sandbox_env"]({"HOME": "/home/camille", "DBUS_SESSION_BUS_ADDRESS": "unix:x", "WINLUX_DRIVE_C": "/x",
                             "WINLUX_DRIVE_M": "/net", "DISPLAY": ":0", "XAUTHORITY": "/home/camille/.Xauthority"},
                            home, "/run/user/1000")
    ok("DBUS_SESSION_BUS_ADDRESS" not in env and "WINLUX_DRIVE_C" not in env and "WINLUX_DRIVE_M" not in env,
       "bus de session et lecteurs retirés de l'environnement")
    ok(env["DISPLAY"] == ":0" and env["WINLUX_SANDBOX"] == "1" and "XAUTHORITY" not in env, "affichage gardé, XAUTHORITY seulement si recopié")


def bwrap_usable():
    bwrap = shutil.which("bwrap")
    return bwrap and sb["isolation_works"](bwrap)


def check_real():
    if os.getuid() == 0:
        print("saut  passage réel : lancé en root (le bac à sable refuse root)")
        return
    if not bwrap_usable():
        print("saut  passage réel : bubblewrap absent ou espaces de noms refusés")
        return
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        home = tmp / "home"
        (home / ".config").mkdir(parents=True)
        (home / ".config/user-dirs.dirs").write_text('XDG_DOWNLOAD_DIR="$HOME/Téléchargements"\n', encoding="utf-8")
        (home / "Téléchargements").mkdir()
        (home / "secret.txt").write_text("à ne pas lire", encoding="utf-8")
        (home / "Téléchargements/voisin.exe").write_text("autre", encoding="utf-8")
        program = home / "Téléchargements/inconnu.exe"
        program.write_text("MZ faux programme", encoding="utf-8")
        tools = tmp / "outils"
        tools.mkdir()
        probe = tools / "faux-winlux-open"
        probe.write_text(f"""#!/bin/sh
echo "home=$HOME"
test -r "$HOME/secret.txt" && echo LU-SECRET
test -e "$HOME/Téléchargements/voisin.exe" && echo VOIT-VOISIN
test -r "$1" && echo PROGRAMME-LISIBLE
echo trace > "$HOME/trace.txt" && echo ECRIT-PROFIL
echo x > /usr/evasion 2>/dev/null && echo ECRIT-SYSTEME
test -e /run/winlux-root.sock && echo VOIT-RELAIS
test -n "$DBUS_SESSION_BUS_ADDRESS" && echo VOIT-BUS
test -n "$(ls -A /mnt /media/ 2>/dev/null | grep -v -e '^/' -e '^$')" && echo VOIT-DISQUES
echo "args=$2"
""", encoding="utf-8")
        probe.chmod(0o755)
        env = dict(os.environ, HOME=str(home), XDG_CACHE_HOME=str(home / ".cache"), XDG_CONFIG_HOME=str(home / ".config"),
                   WINLUX_SANDBOX_OPEN=str(probe), WINLUX_SANDBOX_QUIET="1")
        env["XDG_RUNTIME_DIR"] = str(tmp / "run")
        (tmp / "run").mkdir()
        result = subprocess.run([sys.executable, "-B", str(ROOT / "scripts/winlux-sandbox.py"), str(program), "/S"],
                                env=env, capture_output=True, text=True, timeout=60)
        text = result.stdout
        print("      rapport :", text.replace("\n", " | "), result.stderr.strip())
        ok(result.returncode == 0, "le bac à sable rend le code du programme")
        ok(f"home={home}" in text, "dossier personnel au même chemin dans le bac à sable")
        ok("PROGRAMME-LISIBLE" in text and "ECRIT-PROFIL" in text, "programme lisible, profil jetable en écriture")
        ok("LU-SECRET" not in text, "vrai dossier personnel invisible")
        ok("VOIT-VOISIN" not in text, "autres fichiers de Téléchargements invisibles")
        ok("ECRIT-SYSTEME" not in text and "VOIT-RELAIS" not in text and "VOIT-BUS" not in text and "VOIT-DISQUES" not in text,
           "système en lecture seule, ni relais root, ni bus de session, ni disques montés")
        ok("args=/S" in text, "arguments transmis")
        ok(not (home / "trace.txt").exists() and (home / "secret.txt").read_text(encoding="utf-8") == "à ne pas lire",
           "rien d'écrit dans le vrai dossier personnel")
        left = list((home / ".cache/winlux/bac-a-sable").iterdir())
        ok(left == [], "profil jetable effacé à la fermeture")
        # Profil orphelin (coupure de courant) : effacé au lancement suivant.
        orphan = home / ".cache/winlux/bac-a-sable/orphelin"
        (orphan / "AppData").mkdir(parents=True)
        (orphan / ".pid").write_text("999999999")
        os.chmod(orphan / "AppData", 0o500)
        subprocess.run([sys.executable, "-B", str(ROOT / "scripts/winlux-sandbox.py"), str(program)], env=env,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=60)
        ok(not orphan.exists(), "profil orphelin d'une session coupée effacé, même en lecture seule")
        missing = subprocess.run([sys.executable, "-B", str(ROOT / "scripts/winlux-sandbox.py"), str(home / "absent.exe")],
                                 env=env, capture_output=True, text=True, timeout=30)
        ok(missing.returncode == 2, "fichier absent : rien n'est lancé")


def check_refusal():
    env = dict(os.environ, WINLUX_SANDBOX_QUIET="1", PATH="/nonexistent")
    with tempfile.NamedTemporaryFile(suffix=".exe") as program:
        result = subprocess.run([sys.executable, "-B", str(ROOT / "scripts/winlux-sandbox.py"), program.name],
                                env=env, capture_output=True, text=True, timeout=30)
    ok(result.returncode == 3 and "pas été ouvert" in result.stderr, "sans bubblewrap : refus clair, aucun repli sans isolation")


def check_menu():
    import xml.etree.ElementTree as ET
    import fnmatch
    actions = ET.parse(ROOT / "integration/native/config/Thunar/uca.xml").getroot().findall("action")
    found = [a for a in actions if (a.findtext("command") or "").startswith("winlux-sandbox %f")]
    ok(len(found) == 1, "clic droit : « Ouvrir dans un bac à sable » livré")
    if found:
        patterns = (found[0].findtext("patterns") or "").split(";")
        for name in ("setup.exe", "SETUP.EXE", "paquet.msi"):
            ok(any(fnmatch.fnmatchcase(name, p) for p in patterns), f"proposé sur {name}")
        ok(not any(fnmatch.fnmatchcase("photo.jpg", p) for p in patterns), "pas proposé sur une image")
        langs = {n.get("{http://www.w3.org/XML/1998/namespace}lang") for n in found[0].findall("name")}
        ok(langs == {None, "en", "es", "de"}, "nom en français, anglais, espagnol, allemand")
    config = (ROOT / "scripts/winlux-native-config.py").read_text(encoding="utf-8")
    ok('"winlux-sandbox %f"' in config or "'winlux-sandbox %f'" in config, "ajouté aux actions déjà copiées (migration)")
    stage = (ROOT / "scripts/stage-desktop-components.sh").read_text(encoding="utf-8")
    ok("'winlux-sandbox.py:winlux-sandbox'" in stage, "installé dans /usr/bin par l'ISO")


check_pure()
check_refusal()
check_menu()
check_real()
if failures:
    print(f"{len(failures)} échec(s)")
    sys.exit(1)
print("bac à sable : tout est bon")
