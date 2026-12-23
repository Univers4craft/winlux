#!/usr/bin/python3
"""Tests hors ligne de winlux-lock : compte verrouillé, vérification du mot de
passe (empreinte crypt de /etc/shadow et fichier Live), réglages et décision
du service d'inactivité. Aucun affichage n'est ouvert."""
import contextlib
import io
import os
from pathlib import Path
import runpy
import tempfile
import time

tmp = Path(tempfile.mkdtemp())
os.environ["WINLUX_LOCK_ROOT"] = str(tmp)
# Sans affichage : marqueurs aux noms sans suffixe d'écran, même lancé sous
# xvfb-run (:99). Le test ne se connecte à aucun serveur X.
os.environ.pop("DISPLAY", None)
os.environ.pop("WINLUX_SESSION_USER", None)
os.environ["WINLUX_LANG"] = "fr"
(tmp / "etc/winlux").mkdir(parents=True)
(tmp / "run/winlux").mkdir(parents=True)
lock = runpy.run_path(str(Path(__file__).with_name("winlux-lock.py")), run_name="lock_test")

# Empreinte SHA-512 produite par la libcrypt de la machine de test.
digest = lock["_crypt"]("Secret-42", "$6$winluxtest$")
assert digest.startswith("$6$winluxtest$") and len(digest) > 40, digest

(tmp / "etc/passwd").write_text(
    "root:x:0:0:root:/root:/bin/bash\n"
    "daemon:x:1:1:daemon:/usr/sbin:/usr/sbin/nologin\n"
    "nobody:x:65534:65534:nobody:/nonexistent:/usr/sbin/nologin\n"
    "alice:x:1000:1000:Alice:/home/alice:/bin/bash\n")
(tmp / "etc/shadow").write_text(f"root:!:19000::::::\nalice:{digest}:19000:0:99999:7:::\n")

# Session administrateur : le compte personnel créé à l'installation est protégé.
if os.geteuid() == 0:
    assert lock["session_account"]() == "alice"
os.environ["WINLUX_SESSION_USER"] = "alice"
assert lock["session_account"]() == "alice"
assert lock["account_home"]("alice") == "/home/alice"
assert lock["requires_password"]("alice")
assert lock["check_password"]("alice", "Secret-42")
assert not lock["check_password"]("alice", "secret-42")
assert not lock["check_password"]("alice", "")

# Session Live : root est verrouillé dans shadow, son mot de passe vient de users.conf.
(tmp / "etc/winlux/users.conf").write_text("root:root:winlux\ninvite:user:nopass\n")
assert lock["requires_password"]("root")
assert lock["check_password"]("root", "winlux")
assert not lock["check_password"]("root", "Winlux")
# Compte sans mot de passe : un clic suffit et rien ne se verrouille tout seul.
assert not lock["requires_password"]("invite")
assert lock["check_password"]("invite", "")
# Compte inconnu partout : jamais enfermé dehors.
assert not lock["requires_password"]("fantome")
# Empreinte shadow vide : pas de mot de passe.
(tmp / "etc/shadow").write_text("vide::19000::::::\n")
assert not lock["requires_password"]("vide")

# Réglages par défaut puis lus depuis lock.conf.
assert lock["lock_after"]() == 0 and lock["lock_on_resume"]()  # #3454 : jamais par défaut
(tmp / "etc/winlux/lock.conf").write_text("LOCK_AFTER=600\nLOCK_ON_RESUME=0\n")
assert lock["lock_after"]() == 600 and not lock["lock_on_resume"]()
(tmp / "etc/winlux/lock.conf").write_text("LOCK_AFTER=abc\n")
assert lock["lock_after"]() == 0

# Décision du service.
should = lock["should_lock"]
assert should(400, 300, 0, True, True) == (True, "idle")
assert should(100, 300, 0, True, True) == (False, "")
assert should(100, 300, 60, True, True) == (True, "resume")
assert should(100, 300, 60, False, True) == (False, "")
assert should(9999, 0, 0, True, True) == (False, "")
assert should(9999, 300, 60, True, False) == (False, "")
assert should(None, 300, 0, True, True) == (False, "")

# Verrouillage en cours : le PID doit vivre.
assert not lock["is_locked"]()
(tmp / "run/winlux/lock").mkdir()
(tmp / "run/winlux/lock/active").write_text(f"{os.getpid()}\n")
assert lock["is_locked"]()
(tmp / "run/winlux/lock/active").write_text("999999999\n")
assert not lock["is_locked"]()

# État lu par winlux-control.
(tmp / "etc/shadow").write_text(f"alice:{digest}:19000:0:99999:7:::\n")
(tmp / "etc/winlux/lock.conf").write_text("LOCK_AFTER=900\n")
out = io.StringIO()
with contextlib.redirect_stdout(out):
    lock["status"]()
fields = dict(line.split("=", 1) for line in out.getvalue().splitlines())
assert fields == {"lock_after": "900", "lock_on_resume": "1", "lock_account": "alice",
                  "lock_password": "1", "lock_active": "0"}, fields

# Nom affiché : nom complet (GECOS) s'il existe, sinon l'identifiant.
passwd = (tmp / "etc/passwd").read_text()
(tmp / "etc/passwd").write_text(passwd + "testeur:x:1101:1101:Damien Testeur,,,:/home/testeur:/bin/bash\n"
                                "sansnom:x:1102:1102::/home/sansnom:/bin/bash\n"
                                "espace:x:1103:1103: ,,,:/home/espace:/bin/bash\n")
assert lock["display_name"]("testeur") == "Damien Testeur", lock["display_name"]("testeur")
assert lock["display_name"]("sansnom") == "sansnom"
assert lock["display_name"]("espace") == "espace"
assert lock["display_name"]("inconnu") == "inconnu"
(tmp / "etc/passwd").write_text(passwd)
source = Path(__file__).with_name("winlux-lock.py").read_text()
assert "self.name_label.set_text(display_name(name))" in source and "Gtk.Label(label=display_name(self.user))" in source
assert "Gtk.Button(label=display_name(name))" in source

# « Changer d'utilisateur » vers une session ouverte (#762) : le relais root
# libère le verrou de ce compte ; un fichier qui n'est pas de root, au nom
# d'un autre compte, antérieur au verrouillage ou en lien ne libère rien.
(tmp / "run/winlux/lock").mkdir(parents=True, exist_ok=True)
release = tmp / "run/winlux/lock/release"
assert lock["release_file"]() == release
assert not lock["switch_released"]("alice", 0)
release.write_text("alice\n")
mine = os.geteuid() == 0
assert lock["switch_released"]("alice", time.time() - 60) is mine
assert not lock["switch_released"]("bob", time.time() - 60)
assert not lock["switch_released"]("alice", time.time() + 60)
release.unlink()
(tmp / "ailleurs").write_text("alice\n")
release.symlink_to(tmp / "ailleurs")
assert not lock["switch_released"]("alice", 0)
release.unlink()

# Date longue dans les quatre langues.
day = time.struct_time((2026, 10, 31, 16, 0, 0, 5, 304, 0))
assert lock["long_date"](day, "fr") == "samedi 31 octobre"
assert lock["long_date"](day, "en") == "Saturday, October 31"
assert lock["long_date"](day, "es") == "sábado, 31 de octubre"
assert lock["long_date"](day, "de") == "Samstag, 31. Oktober"
# Marqueur posé d'avance par un autre compte (#1301) : ni « déjà verrouillé »,
# ni verrou empêché. Un autre compte = un autre euid vu par le module.
os.environ.pop("DISPLAY", None)
marker = lock["active_file"]()
marker.parent.mkdir(parents=True, exist_ok=True)
marker.write_text(f"{os.getpid()}\n")
assert lock["is_locked"](), "marqueur à soi, pid vivant : verrouillé"
real_geteuid = os.geteuid
lock["is_locked"].__globals__["os"].geteuid = lambda: real_geteuid() + 1
try:
    assert not lock["is_locked"](), "marqueur d'un autre compte pris pour un verrou"
    assert lock["claim_marker"](marker), "marqueur d'un autre compte : le verrou doit s'afficher quand même"
finally:
    lock["is_locked"].__globals__["os"].geteuid = real_geteuid
marker.unlink()
# Marqueur inamovible au pid mort (root d'une veille passée) : le verrou
# s'affiche, jamais « déjà verrouillé » sans verrou vivant.
marker.write_text("999999999\n")
real_unlink = type(marker).unlink
type(marker).unlink = lambda self, *a, **k: (_ for _ in ()).throw(PermissionError())
try:
    assert lock["claim_marker"](marker), "marqueur au pid mort inamovible : verrou empêché"
finally:
    type(marker).unlink = real_unlink
marker.unlink()
# Chaque texte de l'écran a ses trois traductions.
assert all(len(row) == 3 and all(row) for row in lock["_TR"].values())
print("OK: winlux-lock (compte, mot de passe crypt/Live, réglages, inactivité, réveil, état, langues)")
