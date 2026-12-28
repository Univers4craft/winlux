#!/usr/bin/python3
"""Partage de proximité (#1328) : découverte, envoi chiffré, acceptation,
noms sûrs, pas d'écrasement, refus, réseau public, pare-feu et Paramètres.

Deux PC simulés sur la même machine (dossiers et ports différents, diffusion
sur 127.0.0.1). La section GTK n'est testée que sous un écran virtuel
(xvfb-run)."""
import json
import os
from pathlib import Path
import runpy
import socket
import ssl
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
TOOL = HERE / "winlux-nearby.py"
failures = []


def ok(condition, text):
    print(("ok   " if condition else "FAIL ") + text)
    if not condition: failures.append(text)


def free_port():
    while True:
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as udp, socket.socket() as tcp:
            udp.bind(("127.0.0.1", 0))
            port = udp.getsockname()[1]
            try:
                tcp.bind(("127.0.0.1", port + 1))
                return port
            except OSError:
                continue


with tempfile.TemporaryDirectory() as scratch:
    scratch = Path(scratch)
    port = free_port()

    def pc(name, auto=None, profile="private"):
        home = scratch / name
        (home / "Téléchargements").mkdir(parents=True)
        fw = home / "firewall.conf"
        fw.write_text(f"profile={profile}\n")
        env = dict(os.environ, HOME=str(home), WINLUX_LANG="fr", WINLUX_NEARBY_PORT=str(port),
                   WINLUX_NEARBY_BROADCAST="127.0.0.1", WINLUX_NEARBY_NO_FIREWALL="1", WINLUX_NEARBY_NO_NOTIFY="1",
                   WINLUX_NEARBY_NO_SERVE="1", WINLUX_FIREWALL_CONF=str(fw), XDG_CONFIG_HOME=str(home / ".config"))
        env.pop("WINLUX_NEARBY_CONFIG", None)
        if auto is not None: env["WINLUX_NEARBY_AUTO_ACCEPT"] = auto
        return home, env

    def tool(env, *args, timeout=60, answer=""):
        return subprocess.run([sys.executable, "-B", str(TOOL), *args], env=env, capture_output=True, text=True,
                              timeout=timeout, input=answer)

    salon, salon_env = pc("salon", auto="1")
    bureau, bureau_env = pc("bureau")

    # ── Désactivé par défaut : pas de service, rien d'annoncé ──
    status = json.loads(tool(salon_env, "status").stdout)
    ok(status["enabled"] is False and status["folder"].endswith("Téléchargements"),
       f"désactivé par défaut, réception dans Téléchargements ({status})")
    idle = subprocess.run([sys.executable, "-B", str(TOOL), "serve"], env=salon_env, timeout=20)
    ok(idle.returncode == 0, "serve désactivé : s'arrête aussitôt")
    ok(tool(salon_env, "set", "folder", "relatif").returncode == 2, "dossier de réception relatif refusé")

    # ── Activation et service ──
    ok(tool(salon_env, "set", "enabled", "on").returncode == 0, "réception activée")
    ok(tool(salon_env, "set", "name", "PC du \"salon\"\x07").returncode == 0, "nom changé")
    settings = json.loads((salon / ".config/winlux/nearby/settings.json").read_text())
    ok(settings["name"] == "PC du salon", f"nom nettoyé ({settings['name']!r})")
    key = salon / ".config/winlux/nearby/key.pem"
    ok(key.exists() and oct(key.stat().st_mode & 0o777) == "0o600", "certificat créé, clé lisible par le compte seul")
    serve = subprocess.Popen([sys.executable, "-B", str(TOOL), "serve"], env=salon_env, stderr=subprocess.PIPE, text=True)
    time.sleep(1.5)
    try:
        found = json.loads(tool(bureau_env, "discover", "2").stdout)
        names = [entry["name"] for entry in found.values()]
        ok(names == ["PC du salon"], f"découverte : le bureau voit le salon ({found})")
        second = subprocess.run([sys.executable, "-B", str(TOOL), "serve"], env=salon_env, timeout=20)
        ok(second.returncode == 0, "un seul service par compte")

        # ── Envoi d'un fichier et d'un dossier ──
        docs = bureau / "Documents"
        (docs / "Vacances/2026").mkdir(parents=True)
        (docs / "rapport.pdf").write_bytes(os.urandom(300_000))
        (docs / "Vacances/plage.jpg").write_bytes(os.urandom(70_000))
        (docs / "Vacances/2026/notes.txt").write_text("à garder")
        (docs / "Vacances/.cache-cachée").write_text("x")
        (docs / "Vacances/lien").symlink_to("/etc/passwd")
        (salon / "Téléchargements/rapport.pdf").write_text("déjà là")
        # L'envoyeur compare le code et dit non : rien ne part, rien n'est écrit.
        result = tool(bureau_env, "push", f"127.0.0.1:{port + 1}", str(docs / "rapport.pdf"), answer="non\n")
        ok(result.returncode == 3 and "refused cancelled" in result.stdout, f"envoyeur : code refusé, envoi annulé ({result.stdout.strip()})")
        time.sleep(0.5)
        ok(sorted(p.name for p in (salon / "Téléchargements").iterdir()) == ["rapport.pdf"], "envoi annulé : rien d'écrit")
        result = tool(bureau_env, "push", f"127.0.0.1:{port + 1}", str(docs / "rapport.pdf"), str(docs / "Vacances"), answer="oui\n")
        ok(result.returncode == 0 and "sent 370" in result.stdout, f"envoi accepté ({result.stdout.strip()} {result.stderr.strip()[-200:]})")
        inbox = salon / "Téléchargements"
        ok((inbox / "rapport.pdf").read_text() == "déjà là", "fichier existant jamais écrasé")
        ok((inbox / "rapport (2).pdf").read_bytes() == (docs / "rapport.pdf").read_bytes(), "reçu sous « rapport (2).pdf », contenu identique")
        ok((inbox / "Vacances/plage.jpg").read_bytes() == (docs / "Vacances/plage.jpg").read_bytes()
           and (inbox / "Vacances/2026/notes.txt").read_text() == "à garder", "dossier reçu avec ses sous-dossiers")
        ok(not (inbox / "Vacances/lien").exists(), "lien symbolique jamais envoyé")
        ok((inbox / "Vacances/cache-cachée").exists(), "nom commençant par un point reçu sans le point")
        ok(not any(p.name.startswith(".winlux-nearby-") for p in inbox.iterdir()), "dossier provisoire retiré")

        # ── Code de vérification : le même des deux côtés ──
        mod = runpy.run_path(str(TOOL), run_name="nearby_test")
        code_line = next((l for l in result.stdout.splitlines() if l.startswith("code ")), "")
        ok(len(code_line) == 12, f"code à six chiffres affiché ({code_line!r})")
        cert = ssl.PEM_cert_to_DER_cert((salon / ".config/winlux/nearby/cert.pem").read_text())
        a, b, line = "00" * 16, "11" * 16, b'{"op":"offer"}'
        code = mod["pair_code"](cert, a, b, line)
        ok(code == mod["pair_code"](cert, a, b, line) and code != mod["pair_code"](cert[:-1] + b"\0", a, b, line)
           and code != mod["pair_code"](cert, a, "22" * 16, line) and code != mod["pair_code"](cert, a, b, line + b" "),
           "code : dépend du certificat, des deux nombres et de l'offre")
        ok(mod["strip_hidden"]("facture\u202efdp.exe") == "facturefdp.exe" and mod["clean_name"]("PC\u200b\u2028du salon") == "PC du salon",
           "caractères invisibles (sens d'écriture, espace nul, saut de ligne) retirés")
        ok(mod["safe_relpath"]("\u202e\u200b") is None, "nom fait seulement d'invisibles refusé")
        ok(mod["shorten"]("x" * 100 + ".pdf.exe").endswith("….exe"), "nom long raccourci au milieu, extension gardée")
        ok(mod["is_program"]("setup.EXE") and mod["is_program"]("run.sh") and not mod["is_program"]("photo.jpg"),
           "programmes repérés pour l'avertissement")

        # ── Chemins dangereux refusés, rien n'est écrit ──
        for bad in ("../evil.sh", "/etc/cron.d/x", "a/../../b", "..", "a/./b", "x\0y"):
            ok(mod["safe_relpath"](bad) is None, f"chemin refusé : {bad!r}")
        ok(mod["safe_relpath"]("Vacances\\plage.jpg") == ["Vacances", "plage.jpg"], "séparateur Windows accepté")

        def raw_offer(files, total, reveal=None):
            raw = socket.create_connection(("127.0.0.1", port + 1), timeout=10)
            conn = mod["client_context"]().wrap_socket(raw)
            mod["send_line"](conn, {"op": "offer", "v": 1, "from": "intrus", "commit": mod["commitment"]("ab" * 16),
                                    "total": total, "files": files})
            buffer = bytearray()
            answer = mod["read_line"](conn, buffer)
            if reveal and answer.get("op") == "challenge":
                mod["send_line"](conn, {"op": "reveal", "nonce": reveal})
                try:
                    answer = mod["read_line"](conn, buffer)
                except (ConnectionError, OSError, ValueError):
                    answer = {"closed": True}
            conn.close()
            return answer
        answer = raw_offer([{"path": "../../evil.sh", "size": 4}], 4)
        ok(answer.get("accept") is False and answer.get("reason") == "invalid", f"offre avec « .. » refusée ({answer})")
        ok(not (salon / "evil.sh").exists() and not (scratch / "evil.sh").exists(), "rien d'écrit hors du dossier")
        answer = raw_offer([{"path": "enorme.iso", "size": 1 << 60}], 1 << 60)
        ok(answer.get("reason") == "space", f"offre plus grande que la place libre refusée ({answer})")
        answer = raw_offer([{"path": "piege.txt", "size": 4}], 4, reveal="cd" * 16)
        ok(answer == {"closed": True} and not (salon / "Téléchargements/piege.txt").exists(),
           "nombre révélé différent de l'engagement : connexion coupée, rien d'écrit")
        # Essais avortés répétés (recherche du même code) : la réception se ferme.
        for _ in range(4):
            raw_offer([{"path": "piege.txt", "size": 4}], 4, reveal="cd" * 16)
        time.sleep(0.5)
        answer = raw_offer([{"path": "piege.txt", "size": 4}], 4)
        ok(answer.get("accept") is False and answer.get("reason") == "busy", f"5 essais avortés : réception fermée ({answer})")
    finally:
        serve.terminate(); serve.wait(timeout=10)

    # ── Refus par l'utilisateur ──
    salon_env["WINLUX_NEARBY_AUTO_ACCEPT"] = "0"
    serve = subprocess.Popen([sys.executable, "-B", str(TOOL), "serve"], env=salon_env, stderr=subprocess.DEVNULL)
    time.sleep(1.5)
    try:
        (bureau / "secret.txt").write_text("non")
        result = tool(bureau_env, "push", f"127.0.0.1:{port + 1}", str(bureau / "secret.txt"), answer="oui\n")
        ok(result.returncode == 3 and "refused declined" in result.stdout, f"refus de l'utilisateur ({result.stdout.strip()})")
        ok(not (salon / "Téléchargements/secret.txt").exists(), "refusé : rien n'est écrit")
    finally:
        serve.terminate(); serve.wait(timeout=10)

    # ── Réseau public : pas de réponse à la découverte ──
    (salon / "firewall.conf").write_text("profile=public\n")
    serve = subprocess.Popen([sys.executable, "-B", str(TOOL), "serve"], env=salon_env, stderr=subprocess.DEVNULL)
    time.sleep(1.5)
    try:
        found = json.loads(tool(bureau_env, "discover", "2").stdout)
        ok(found == {}, f"réseau public : ce PC ne s'annonce pas ({found})")
    finally:
        serve.terminate(); serve.wait(timeout=10)
    (salon / "firewall.conf").write_text("profile=private\n")

    # ── Désactivation : le service s'arrête de lui-même ──
    serve = subprocess.Popen([sys.executable, "-B", str(TOOL), "serve"], env=salon_env, stderr=subprocess.DEVNULL)
    time.sleep(1.5)
    tool(salon_env, "set", "enabled", "off")
    try:
        serve.wait(timeout=15)
        ok(True, "service arrêté après désactivation")
    except subprocess.TimeoutExpired:
        serve.kill(); ok(False, "service arrêté après désactivation")

    # ── Pare-feu : ports ouverts sur les réseaux privés seulement ──
    root = scratch / "root"
    (root / "etc/winlux").mkdir(parents=True)
    (root / "etc/winlux/firewall.conf").write_text("profile=private\nrule=12\tWeb\tin\tallow\ttcp\t80\t\tany\t1\nrule=9447\tTel\tin\tallow\ttcp\t1716\t\tprivate\t1\n")
    control = dict(os.environ, WINLUX_CONTROL_ROOT=str(root), WINLUX_CONTROL_NO_STATUS="1")
    subprocess.run(["sh", str(HERE / "winlux-control.sh"), "nearby-firewall-on"], env=control, check=True,
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    rules = (root / "etc/winlux/firewall.conf").read_text()
    ok("rule=9449\tPartage de proximite Winlux (TCP)\tin\tallow\ttcp\t47641\t\tprivate,domain\t1" in rules
       and "rule=9450\tPartage de proximite Winlux (UDP)\tin\tallow\tudp\t47640\t\tprivate,domain\t1" in rules,
       "pare-feu : TCP 47641 et UDP 47640, réseaux privés et de domaine")
    subprocess.run(["sh", str(HERE / "winlux-control.sh"), "nearby-firewall-off"], env=control, check=True,
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    rules = (root / "etc/winlux/firewall.conf").read_text()
    ok("9449" not in rules and "9450" not in rules and "rule=12" in rules and "rule=9447" in rules,
       "pare-feu : règles retirées, les autres gardées")
    from importlib.machinery import SourceFileLoader
    policy = SourceFileLoader("winlux_root", str(HERE / "winlux-root.py")).load_module()
    ok(policy.control_level(["nearby-firewall-on"]) == "user", "relais root : règle sans élévation")

    # ── Session, installation, Explorateur ──
    for name in ("winlux-native-session.sh", "winlux-user-session.sh"):
        line = next((l for l in (HERE / name).read_text().splitlines() if "winlux-nearby serve" in l), "")
        ok('"enabled": true' in line, f"{name} : service lancé seulement si activé")
    ok("'winlux-nearby.py:winlux-nearby'" in (HERE / "stage-desktop-components.sh").read_text(), "installé dans /usr/bin")
    explorer = (HERE.parent / "testexe/src/shell/explorer.rs").read_text(encoding="utf-8")
    ok("Item::SendNearby => send_nearby(p)" in explorer and 'b"winlux-nearby", b"send "' in explorer,
       "Explorateur : « Envoyer à un PC à proximité… » au clic droit")
    pages = (HERE / "winlux-settings-pages.py").read_text(encoding="utf-8")
    ok("nearby.settings_section(self)" in pages, "Paramètres : section dans Partage et transfert")

    missing = [k for k, v in mod["_TR"].items() if len(v) != 3 or not all(v)]
    ok(not missing, f"traductions complètes ({missing})")

    # ── Section GTK (sous xvfb-run) ──
    if os.environ.get("DISPLAY"):
        import gi
        gi.require_version("Gtk", "3.0")
        from gi.repository import Gtk
        os.environ.update(salon_env)
        pages_mod = runpy.run_path(str(HERE / "winlux-settings-pages.py"), run_name="pages_nearby")

        class Host(pages_mod["ExtraPages"], Gtk.Window):
            def __init__(self):
                Gtk.Window.__init__(self)
                self.body = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
                self.add(self.body)
        host = Host()
        switch = runpy.run_path(str(TOOL), run_name="nearby_page")["settings_section"](host)
        ok(switch.get_name() == "nearby-switch" and switch.get_active() is False, "section : interrupteur désactivé")
    else:
        print("skip section GTK (pas d'écran : lancer sous xvfb-run)")

print("FAILED" if failures else "ALL OK", len(failures))
sys.exit(1 if failures else 0)
