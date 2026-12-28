#!/usr/bin/python3
"""Relais root du bureau (winlux-root) : politique, préférences, élévation.

Le serveur tourne sur une racine factice (WINLUX_ROOT_PREFIX) avec un appelant
simulé ; winlux-control est remplacé par un script qui note ses arguments.
"""
import os
import runpy
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
TOOL = HERE / "winlux-root.py"
lib = runpy.run_path(str(TOOL), run_name="winlux_root_lib")


def check(condition, message):
    if not condition:
        print("ERREUR :", message, file=sys.stderr)
        sys.exit(1)


# ── Politique ───────────────────────────────────────────────────────────────
control = lib["control_level"]
check(control(["theme-dark"]) == "user", "préférence relayée sans confirmation")
check(control(["share-add", "/home/a/Documents"]) == "admin", "partage = administrateur")
check(control(["update-apply"]) == "user", "mise à jour = utilisateur (comme Windows Update)")
check(control(["restore-delete", "1"]) == "admin", "point de restauration = administrateur")
check(control(["volume-up"]) is None, "le son reste dans la session")
check(control(["keyboard-fr;reboot"]) is None, "action composée refusée")
check(control(["tz-Europe/Paris\nx"]) is None, "retour à la ligne refusé")
check(control(["anything"]) is None, "action inconnue refusée")
# Contrôle de compte d'utilisateur : ce qui est annoncé (#790).
subject = lib["elevation_subject"]
saved_app = os.environ.pop("WINLUX_ROOT_APP", None)
check(subject("control", ["theme-dark"]) == ["--app", "Paramètres Winlux"], "Paramètres pour winlux-control")
check(subject("exec", ["winlux-wifi", "connect", "x"]) == ["--app", "Paramètres Winlux"], "outil winlux-* = Paramètres")
check(subject("exec", ["apt-get", "install", "-y", "--", "/tmp/a b.deb"])
      == ["--command", "apt-get install -y -- '/tmp/a b.deb'"], "commande tapée montrée telle quelle")
os.environ["WINLUX_ROOT_APP"] = "Store Winlux"
check(subject("exec", ["apt-get", "install", "gimp"]) == ["--app", "Store Winlux"], "outil Winlux nommé")
os.environ.pop("WINLUX_ROOT_APP")
if saved_app is not None:
    os.environ["WINLUX_ROOT_APP"] = saved_app
check(control(["transfer-import-file", "/etc/shadow"]) is None, "transfert : action locale, jamais en root")
journal_sh = (TOOL.parent / "winlux-journal.sh").read_text(encoding="utf-8")
control_sh = (TOOL.parent / "winlux-control.sh").read_text(encoding="utf-8")
check('if test "$relayed" = 1; then winlux-journal export -;' in control_sh,
      "export du journal par le relais : sortie standard, pas de chemin choisi par l'appelant")
check('if test "$dest" = -; then dest=/dev/stdout; fi' in journal_sh, "winlux-journal export -")
apt = lib["exec_level"]
check(apt(["apt-get", "-y", "-q", "-o", "DPkg::Lock::Timeout=120", "-o", "APT::Status-Fd=5",
           "install", "--no-install-recommends", "--", "gimp"]) == "admin", "installation APT")
check(apt(["apt-get", "-q", "-o", "DPkg::Lock::Timeout=30", "update"]) == "user", "listes APT")
# Désinstallation du Store (Apt.remove) : refusée en v0.2.17, « Désinstaller » sans effet.
check(apt(["apt-get", "-y", "-q", "-o", "DPkg::Lock::Timeout=120", "-o", "Dpkg::Use-Pty=0", "-o", "APT::Status-Fd=5",
           "purge", "--autoremove", "--", "lynx"]) == "admin", "désinstallation APT du Store")
check(apt(["apt-get", "-y", "-q", "-o", "Dpkg::Use-Pty=0", "install", "--only-upgrade", "--", "vlc"]) == "admin",
      "mise à jour APT du Store")
check(apt(["apt-get", "-o", "APT::Update::Pre-Invoke::=sh", "update"]) is None, "option APT dangereuse refusée")
check(apt(["apt-get", "install", "--", "/tmp/x.deb"]) == "admin", "paquet local")
check(apt(["apt-get", "install", "--", "../x"]) is None, "chemin relatif refusé")
check(apt(["sh", "-c", "id"]) is None, "commande quelconque refusée")
check(apt(["dpkg", "-i", "x.deb"]) is None, "dpkg direct refusé")

# ── Serveur sur une racine factice ─────────────────────────────────────────
work = Path(tempfile.mkdtemp(prefix="winlux-root-test."))
(work / "etc/winlux").mkdir(parents=True)
(work / "run/winlux").mkdir(parents=True)
crypt = lib["_crypt"]
alice_hash = crypt("motdepasse", "$6$sel$")
check(alice_hash.startswith("$6$"), "crypt() disponible")
(work / "etc/shadow").write_text(f"root:!:19000::::::\nalice:{alice_hash}:19000::::::\nbob:{crypt('bob', '$6$sel$')}:19000::::::\n")
(work / "etc/winlux/users.conf").write_text("alice:root:shadow\nbob:user:shadow\n")
(work / "etc/winlux/preferences.conf").write_text("THEME=dark\n")
log = work / "control.log"
mock = work / "control-mock"
mock.write_text(f"#!/bin/sh\nprintf '%s|%s|%s\\n' \"$WINLUX_CONTROL_RELAYED\" \"$(pwd)\" \"$*\" >> {log}\necho sortie-relais\nexit 3\n")
mock.chmod(0o755)
env = {**os.environ, "WINLUX_ROOT_PREFIX": str(work), "WINLUX_ROOT_SOCKET": str(work / "root.sock"),
       "WINLUX_ROOT_CONTROL": str(mock), "WINLUX_ROOT_TEST_PEER": "1002:bob"}


def start(peer):
    proc = subprocess.Popen([sys.executable, "-B", str(TOOL), "serve"], env={**env, "WINLUX_ROOT_TEST_PEER": peer})
    for _ in range(100):
        try:
            with socket.socket(socket.AF_UNIX) as probe:
                probe.connect(str(work / "root.sock"))
            return proc
        except OSError:
            time.sleep(0.05)
    proc.kill()
    check(False, "le relais ne démarre pas")


def client(*args, stdin=None, extra_env=None):
    return subprocess.run([sys.executable, "-B", str(TOOL), *args], env={**env, **(extra_env or {})},
                          input=stdin, capture_output=True, text=True, timeout=30, cwd=str(work))


server = start("1002:bob")
try:
    # Préférence : écrite par le relais, lisible par tous.
    check(client("conf", "preferences.conf", "THEME", "light").returncode == 0, "préférence écrite")
    text = (work / "etc/winlux/preferences.conf").read_text()
    check("THEME=light" in text and "THEME=dark" not in text, "préférence remplacée")
    check((work / "etc/winlux/preferences.conf").stat().st_mode & 0o777 == 0o644, "préférence lisible (644)")
    check(client("conf", "shadow", "X", "1").returncode != 0, "fichier hors liste refusé")
    check(client("conf", "lock.conf", "LOCK_AFTER", "1;rm").returncode != 0, "valeur douteuse refusée")
    check(client("conf", "cpu.conf", "CPU_PROFILE", "performance").returncode != 0, "clé système refusée")
    # Réglage de l'appareil (#2269) : un compte standard ne réactive pas la
    # caméra de tous sans administrateur ; sa langue d'affichage, si.
    (work / "etc/winlux/privacy.conf").write_text("CAMERA=deny\n")
    run = client("conf", "privacy.conf", "CAMERA", "allow", extra_env={"DISPLAY": ""})
    check(run.returncode != 0 and "administrateur" in run.stderr, f"caméra de l'appareil refusée au compte standard : {run}")
    check((work / "etc/winlux/privacy.conf").read_text() == "CAMERA=deny\n", "privacy.conf inchangé")
    check(client("conf", "locale.conf", "LANG", "en", extra_env={"DISPLAY": ""}).returncode == 0,
          "langue d'affichage réglée sans élévation par un compte standard")
    # Action utilisateur : exécutée, sortie et code transmis, dossier courant gardé.
    run = client("control", "theme-dark")
    check(run.returncode == 3 and "sortie-relais" in run.stdout, f"action relayée : {run}")
    check(log.read_text().splitlines()[-1] == f"1|{work}|theme-dark", "arguments et dossier courant")
    # Action administrateur sans élévation (pas d'écran) : refusée.
    run = client("control", "share-add", str(work), extra_env={"DISPLAY": ""})
    check(run.returncode != 0 and "administrateur" in run.stderr, "partage sans confirmation refusé")
    check(len(log.read_text().splitlines()) == 1, "rien exécuté sans élévation")
    # Mot de passe : bob vérifie le sien, pas celui d'alice.
    check(client("check", "bob", stdin="bob\n").returncode == 0, "bon mot de passe")
    check(client("check", "bob", stdin="faux\n").returncode != 0, "mauvais mot de passe")
    check(client("check", "alice", stdin="motdepasse\n").returncode != 0, "mot de passe d'un autre compte via check")
    # Fenêtre UAC d'un compte standard (#2292) : le relais vérifie le mot de
    # passe de l'administrateur choisi, sans ouvrir d'élévation au compte.
    def admin_check(user, password):
        import json as _j
        with socket.socket(socket.AF_UNIX) as sock:
            sock.connect(str(work / "root.sock"))
            sock.sendall((_j.dumps({"op": "admin-check", "user": user, "password": password}) + "\n").encode())
            return _j.loads(sock.makefile().readline()).get("ok")
    check(admin_check("alice", "motdepasse") is True, "mot de passe d'administrateur accepté (admin-check)")
    check(admin_check("alice", "faux") is False, "mauvais mot de passe d'administrateur refusé")
    check(admin_check("bob", "bob") is False, "compte standard refusé par admin-check")
    run = client("control", "share-add", str(work), extra_env={"DISPLAY": ""})
    check(run.returncode != 0, "admin-check n'ouvre pas d'élévation")
    # Élévation : un compte standard ne s'élève pas avec son propre mot de passe…
    check(client("elevate", "bob", stdin="bob\n").returncode != 0, "compte standard non administrateur")
    # … mais avec celui d'un administrateur, comme le Contrôle de compte Windows.
    check(client("elevate", "alice", stdin="motdepasse\n").returncode == 0, "élévation par un administrateur")
    run = client("control", "share-add", str(work), extra_env={"DISPLAY": ""})
    check(run.returncode == 3, f"partage après élévation : {run}")
    check(log.read_text().splitlines()[-1].endswith(f"share-add {work}"), "partage exécuté")
    check(client("conf", "privacy.conf", "CAMERA", "allow", extra_env={"DISPLAY": ""}).returncode == 0,
          "caméra de l'appareil après élévation")
    check("CAMERA=allow" in (work / "etc/winlux/privacy.conf").read_text(), "privacy.conf écrit après élévation")
    # « Changer d'utilisateur » (#811) : la bascule échoue (code 3), le relais
    # ne doit pas répondre « réussi » malgré SIGCHLD ignoré.
    import json as _json
    with socket.socket(socket.AF_UNIX) as sock:
        sock.connect(str(work / "root.sock"))
        sock.sendall(b'{"op": "switch", "user": "bob", "password": "bob"}\n')
        answer = _json.loads(sock.makefile().readline())
    check(answer.get("ok") is False and log.read_text().splitlines()[-1].endswith("session-switch bob"),
          f"bascule ratée signalée comme ratée : {answer}")
    # Son propre mot de passe (#763) : un compte standard le change avec
    # l'actuel, sans administrateur ; un mauvais mot de passe actuel n'exécute rien.
    def own_password(current, new):
        with socket.socket(socket.AF_UNIX) as sock:
            sock.connect(str(work / "root.sock"))
            sock.sendall((_json.dumps({"op": "own-password", "current": current, "password": new}) + "\n").encode())
            return _json.loads(sock.makefile().readline())
    before = len(log.read_text().splitlines())
    answer = own_password("faux", "nouveau")
    check(answer == {"ok": False, "error": "wrong-password"} and len(log.read_text().splitlines()) == before,
          f"mot de passe actuel faux : rien n'est changé ({answer})")
    check(own_password("bob", "a\nb") == {"ok": False}, "retour à la ligne refusé dans le nouveau mot de passe")
    answer = own_password("bob", "nouveau")
    check(log.read_text().splitlines()[-1].endswith("account-password bob"),
          f"compte standard : son mot de passe changé sans administrateur ({answer})")
    # Par l'action générique, même pendant le délai de grâce : refusé.
    check(lib["effective_level"]("control", ["account-password", "bob"], 1002, "bob") is None,
          "account-password sur son propre compte refusé (passe par own-password)")
    check(lib["effective_level"]("control", ["account-password", "alice"], 1002, "bob") == "admin",
          "mot de passe d'un autre compte : administrateur")
    check(not (work / "run/winlux/lock/release-1").exists(), "bascule ratée : aucun verrou libéré")
    # Depuis l'écran verrouillé d'un autre compte (#343) : aucun secret,
    # bascule vers la session verrouillée de bob, aucun verrou libéré.
    with socket.socket(socket.AF_UNIX) as sock:
        sock.connect(str(work / "root.sock"))
        sock.sendall(b'{"op": "switch", "user": "bob", "locked": true}\n')
        answer = _json.loads(sock.makefile().readline())
    check(log.read_text().splitlines()[-1].endswith("session-switch-locked bob"),
          f"bascule verrouillée demandée à winlux-sessions : {log.read_text().splitlines()[-1]}")
    check(not (work / "run/winlux/lock/release-1").exists(), "bascule verrouillée : aucun verrou libéré")
    # register/unregister réservés à l'init : un compte ne se déclare pas
    # au premier plan sur l'écran d'un autre (le siège le suivrait).
    check(control(["session-register", "bob"]) is None and control(["session-unregister", "alice"]) is None,
          "session-register et session-unregister refusés au relais")
    # Bascule réussie vers une session ouverte (#762) : son verrou est libéré
    # au nom du compte vérifié, sur son écran.
    os.environ["WINLUX_ROOT_PREFIX"] = str(work)
    prefixed = runpy.run_path(str(TOOL), run_name="winlux_root_prefixed")
    del os.environ["WINLUX_ROOT_PREFIX"]
    (work / "run/winlux/sessions").mkdir(parents=True, exist_ok=True)
    (work / "run/winlux/lock").mkdir(parents=True, exist_ok=True)
    (work / "run/winlux/sessions/bob").write_text("display=:1\nvt=8\n")
    (work / "run/winlux/lock/release-1").symlink_to(work / "etc/winlux/users.conf")
    prefixed["release_lock"]("bob")
    released = work / "run/winlux/lock/release-1"
    check(not released.is_symlink() and released.read_text() == "bob\n", "verrou de bob libéré sur :1")
    check((work / "etc/winlux/users.conf").read_text() == "alice:root:shadow\nbob:user:shadow\n",
          "le lien posé à la place n'est pas suivi")
    (work / "run/winlux/sessions/alice").write_text("display=:0\n")
    prefixed["release_lock"]("alice")
    check((work / "run/winlux/lock/release").read_text() == "alice\n", "écran :0 : nom sans suffixe")
    prefixed["release_lock"]("inconnu")
    check(sorted(p.name for p in (work / "run/winlux/lock").iterdir()) == ["release", "release-1"],
          "compte sans session : rien n'est écrit")
    # La Boutique : refus d'une commande hors liste, même élevé.
    check(client("exec", "sh", "-c", "id").returncode != 0, "commande quelconque refusée par le serveur")
finally:
    server.terminate()
    server.wait(timeout=10)

# Compte inconnu du bureau (navigateur isolé) : tout est refusé.
server = start("1005:winlux-web")
try:
    run = client("control", "theme-dark")
    check(run.returncode != 0 and "refusé" in run.stderr, "compte hors bureau refusé")
finally:
    server.terminate()
    server.wait(timeout=10)

# Administratrice (#2269) : elle change la caméra de l'appareil sans UAC.
server = start("1001:alice")
try:
    (work / "etc/winlux/privacy.conf").write_text("CAMERA=allow\n")
    run = client("conf", "privacy.conf", "CAMERA", "deny", extra_env={"DISPLAY": ""})
    check(run.returncode == 0 and "CAMERA=deny" in (work / "etc/winlux/privacy.conf").read_text(),
          f"caméra de l'appareil coupée par un administrateur : {run}")
finally:
    server.terminate()
    server.wait(timeout=10)

import shutil
shutil.rmtree(work, ignore_errors=True)
print("OK: winlux-root (politique, préférences, actions relayées, mots de passe, élévation, comptes)")
