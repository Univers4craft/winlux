#!/usr/bin/python3
"""Stockage et nettoyage automatique (#1327) : désactivé par défaut, ne retire
que ce qui est choisi, jamais hors des trois dossiers ni à travers un lien,
garde les fichiers ouverts, et la veille ne tourne que si on l'active.

Sans écran : la page GTK n'est construite que si DISPLAY est présent
(lancer sous xvfb-run)."""
import json
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
TOOL = HERE / "winlux-storage.py"
failures = []


def ok(condition, text):
    print(("ok   " if condition else "FAIL ") + text)
    if not condition: failures.append(text)


def age(path, days):
    when = time.time() - days * 86400
    os.utime(path, (when, when), follow_symlinks=False)


def run(env, *args):
    result = subprocess.run([sys.executable, "-B", str(TOOL), *args], env=env, capture_output=True, text=True, timeout=60)
    return result.returncode, result.stdout, result.stderr


with tempfile.TemporaryDirectory() as scratch:
    scratch = Path(scratch)
    home = scratch / "home"
    outside = scratch / "outside"
    outside.mkdir()
    precious = outside / "precious.txt"
    precious.write_text("ne pas toucher")
    env = dict(os.environ, HOME=str(home), WINLUX_LANG="fr", WINLUX_STORAGE_NO_NOTIFY="1",
               WINLUX_STORAGE_NO_WATCH="1", XDG_RUNTIME_DIR=str(scratch / "run"))
    for key in ("XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME", "WINLUX_STORAGE_CONFIG", "WINLUX_STORAGE_STATE"):
        env.pop(key, None)
    (scratch / "run").mkdir()
    os.environ.update(env)
    for key in ("XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME"):
        os.environ.pop(key, None)
    tool = runpy.run_path(str(TOOL), run_name="storage_test")

    # ── Dossiers de test ──
    temp = home / "AppData/Local/Temp"
    temp.mkdir(parents=True)
    old_tmp = temp / "setup-old.tmp"; old_tmp.write_bytes(b"x" * 5000); age(old_tmp, 3)
    new_tmp = temp / "fresh.tmp"; new_tmp.write_bytes(b"y" * 100)
    old_dir = temp / "winlux-msi-1234"; old_dir.mkdir(); (old_dir / "a.cab").write_bytes(b"z" * 3000)
    age(old_dir / "a.cab", 5); age(old_dir, 5)
    mixed = temp / "mixed"; mixed.mkdir(); (mixed / "old").write_text("o"); (mixed / "new").write_text("n")
    age(mixed / "old", 9); age(mixed, 9)
    held = temp / "held.log"; held.write_text("ouvert"); age(held, 4)
    link = temp / "link-out"; link.symlink_to(precious); age(link, 4)
    link_dir = temp / "link-dir"; link_dir.symlink_to(outside, target_is_directory=True); age(link_dir, 4)

    trash = home / ".local/share/Trash"
    (trash / "files").mkdir(parents=True); (trash / "info").mkdir()
    def trashed(name, days, content=b"t" * 2000):
        (trash / "files" / name).write_bytes(content)
        stamp = time.strftime("%Y-%m-%dT%H:%M:%S", time.localtime(time.time() - days * 86400))
        (trash / "info" / f"{name}.trashinfo").write_text(f"[Trash Info]\nPath=/home/x/{name}\nDeletionDate={stamp}\n")
    trashed("vieux.odt", 45)
    trashed("recent.odt", 3)
    (trash / "files" / "lien").symlink_to(precious)
    stamp = time.strftime("%Y-%m-%dT%H:%M:%S", time.localtime(time.time() - 90 * 86400))
    (trash / "info" / "lien.trashinfo").write_text(f"[Trash Info]\nPath=/x\nDeletionDate={stamp}\n")
    (trash / "info" / "..%2F..%2Fescape.trashinfo").write_text(f"[Trash Info]\nPath=/x\nDeletionDate={stamp}\n")

    downloads = home / "Téléchargements"
    (downloads / "sous").mkdir(parents=True)
    old_dl = downloads / "facture-2025.pdf"; old_dl.write_bytes(b"p" * 4000); age(old_dl, 100)
    old_sub = downloads / "sous" / "vieux.zip"; old_sub.write_bytes(b"q" * 4000); age(old_sub, 100)
    new_dl = downloads / "nouveau.iso"; new_dl.write_bytes(b"r" * 10)
    (home / ".config").mkdir(parents=True, exist_ok=True)
    (home / ".config/user-dirs.dirs").write_text('XDG_DOWNLOAD_DIR="$HOME/Téléchargements"\n')

    # ── Réglages par défaut : désactivé, Téléchargements jamais ──
    config = tool["load_config"]()
    ok(config == {"auto": False, "when": "lowspace", "temp": True, "trash_days": 30, "downloads_days": 0},
       f"réglages par défaut : nettoyage automatique désactivé, Téléchargements jamais ({config})")
    ok(tool["due"](config, {}, {"total": 100 << 30, "free": 1 << 20, "used": 0}) is None,
       "désactivé : jamais lancé, même disque plein")
    ok(tool["downloads_dir"]() == downloads, "Téléchargements trouvé par user-dirs.dirs")

    # ── Réglages refusés ──
    for key, value in (("when", "hourly"), ("trash_days", "7"), ("downloads_days", "-1"), ("auto", "maybe"), ("rm", "/")):
        code, _, _ = run(env, "set", key, value)
        ok(code == 2, f"réglage refusé : {key} {value}")
    ok(not tool["config_path"]().exists(), "aucun réglage refusé n'est enregistré")

    # ── Un fichier ouvert reste : processus qui garde held.log ──
    keeper = subprocess.Popen([sys.executable, "-c", "import sys,time;f=open(sys.argv[1]);time.sleep(60)", str(held)])
    time.sleep(0.5)
    try:
        code, out, _ = run(env, "run", "--dry-run")
        dry = json.loads(out)
        ok(code == 0 and dry["dry_run"] and dry["items"] > 0, f"essai à blanc : {dry}")
        ok(old_tmp.exists() and (trash / "files/vieux.odt").exists(), "essai à blanc : rien n'est retiré")

        code, out, _ = run(env, "run")
        result = json.loads(out)
        ok(code == 0 and result["freed"] > 0, f"nettoyage manuel : {result}")
    finally:
        keeper.kill(); keeper.wait()

    ok(not old_tmp.exists() and not old_dir.exists(), "temporaires de plus d'un jour retirés (fichier et dossier)")
    ok(new_tmp.exists(), "temporaire récent gardé")
    ok(mixed.exists() and (mixed / "new").exists(), "dossier temporaire avec un fichier récent gardé en entier")
    ok(held.exists(), "temporaire ouvert par un programme gardé")
    ok(not link.is_symlink() and not link_dir.is_symlink(), "liens symboliques du dossier temporaire retirés eux-mêmes")
    ok(precious.exists() and precious.read_text() == "ne pas toucher", "cible d'un lien jamais touchée")
    ok(not (trash / "files/vieux.odt").exists() and not (trash / "info/vieux.odt.trashinfo").exists(),
       "Corbeille : élément de plus de 30 jours retiré avec sa fiche")
    ok((trash / "files/recent.odt").exists(), "Corbeille : élément récent gardé")
    ok(not (trash / "files/lien").is_symlink(), "Corbeille : lien retiré lui-même")
    ok(old_dl.exists() and old_sub.exists(), "Téléchargements jamais touchés par défaut")
    state = tool["load_state"]()
    ok(state.get("last_reason") == "manual" and state.get("last_freed", 0) > 0, f"dernier nettoyage noté : {state}")

    # ── Téléchargements à 60 jours ──
    code, _, _ = run(env, "set", "downloads_days", "60")
    ok(code == 0, "Téléchargements réglés sur 60 jours")
    run(env, "run")
    ok(not old_dl.exists() and not old_sub.exists(), "Téléchargements : fichiers de plus de 60 jours retirés")
    ok(new_dl.exists() and downloads.is_dir(), "Téléchargements : fichier récent et dossier racine gardés")
    ok(not (downloads / "sous").exists(), "Téléchargements : sous-dossier vidé retiré")

    # ── Veille : quand le lancer ──
    config = dict(tool["DEFAULTS"], auto=True)
    full = {"total": 100 << 30, "free": 1 << 30, "used": 99 << 30}
    roomy = {"total": 100 << 30, "free": 60 << 30, "used": 40 << 30}
    now = time.time()
    ok(tool["due"](config, {}, full, now) == "lowspace", "peu de place : nettoyage lancé")
    ok(tool["due"](config, {}, roomy, now) is None, "assez de place : rien")
    ok(tool["due"](config, {"last_run": now - 600}, full, now) is None, "peu de place : pas deux fois dans l'heure")
    weekly = dict(config, when="weekly")
    ok(tool["due"](weekly, {"last_run": now - 3 * 86400}, roomy, now) is None, "chaque semaine : pas avant 7 jours")
    ok(tool["due"](weekly, {"last_run": now - 8 * 86400}, roomy, now) == "weekly", "chaque semaine : relancé après 7 jours")
    ok(tool["space_is_low"]({"total": 1000 << 30, "free": 50 << 30, "used": 0}), "moins de 10 % libres : peu de place")
    ok(tool["human"](1536 * 1024) == "1,5 Mo", f"taille lisible : {tool['human'](1536 * 1024)}")

    # ── tick : désactivé → rien ; activé et dû → nettoie et note la raison ──
    code, out, _ = run(env, "tick")
    ok(out.strip() == "null", "tick désactivé : rien")
    run(env, "set", "auto", "on"); run(env, "set", "when", "daily")
    state_file = tool["state_path"]()
    saved = json.loads(state_file.read_text()); saved["last_run"] = int(now - 2 * 86400)
    state_file.write_text(json.dumps(saved))
    code, out, _ = run(env, "tick")
    ok(code == 0 and out.strip() != "null" and json.loads(state_file.read_text())["last_reason"] == "daily",
       "tick activé, chaque jour, dernier passage il y a 2 jours : nettoyage")

    # ── La veille s'arrête seule une fois désactivée, et reste unique ──
    watch_env = dict(env, WINLUX_STORAGE_INTERVAL="1", WINLUX_STORAGE_DELAY="0")
    first = subprocess.Popen([sys.executable, "-B", str(TOOL), "watch"], env=watch_env)
    time.sleep(1)
    second = subprocess.run([sys.executable, "-B", str(TOOL), "watch"], env=watch_env, timeout=10)
    ok(second.returncode == 0 and first.poll() is None, "une seule veille par compte")
    run(env, "set", "auto", "off")
    try:
        first.wait(timeout=90)
        ok(True, "veille arrêtée après désactivation")
    except subprocess.TimeoutExpired:
        first.kill(); ok(False, "veille arrêtée après désactivation")

    # ── Session : la veille n'est lancée que si le nettoyage est activé ──
    for name in ("winlux-native-session.sh", "winlux-user-session.sh"):
        text = (HERE / name).read_text(encoding="utf-8")
        line = next((l for l in text.splitlines() if "winlux-storage watch" in l), "")
        ok('"auto": true' in line, f"{name} : veille lancée seulement si activée")
    ok("'winlux-storage.py:winlux-storage'" in (HERE / "stage-desktop-components.sh").read_text(), "installé dans /usr/bin")

    # ── Paramètres : page 44, Système, nom ms-settings ──
    settings = (HERE / "winlux-settings.py").read_text(encoding="utf-8")
    pages = (HERE / "winlux-settings-pages.py").read_text(encoding="utf-8")
    ok('_t("Stockage")]' in settings and "[8, 16, 43, 23, 44," in settings and '"storagesense": 44' in settings,
       "Paramètres : page Stockage (44) dans Système, ms-settings:storagesense")
    ok("PAGE_STORAGE = 44" in pages and 'PAGE_STORAGE: "page_storage"' in pages, "page branchée dans winlux-settings-pages")

    # ── Traductions : chaque texte affiché a ses trois langues ──
    missing = [k for k, v in tool["_TR"].items() if len(v) != 3 or not all(v)]
    ok(not missing, f"traductions complètes ({missing})")

    # ── Page GTK (sous xvfb-run) ──
    if os.environ.get("DISPLAY"):
        import gi
        gi.require_version("Gtk", "3.0")
        from gi.repository import Gtk
        pages_mod = runpy.run_path(str(HERE / "winlux-settings-pages.py"), run_name="pages_test")

        class Host(pages_mod["ExtraPages"], Gtk.Window):
            def __init__(self):
                Gtk.Window.__init__(self)
                self.body = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
                self.add(self.body)
            def show_error(self, *a): failures.append(f"erreur : {a}")
        host = Host()
        panel = runpy.run_path(str(TOOL), run_name="storage_page")["page"](host)
        names = set()
        def walk(widget):
            names.add(widget.get_name())
            if hasattr(widget, "get_children"):
                for child in widget.get_children(): walk(child)
        walk(host)
        ok({"storage-auto", "storage-when", "storage-temp", "storage-trash", "storage-downloads", "storage-bar"} <= names,
           "page Stockage : interrupteur, fréquence, catégories et jauge")
        ok(panel.auto.get_active() is False and not panel.when.get_sensitive(), "page Stockage : désactivé, fréquence grisée")
    else:
        print("skip page GTK (pas d'écran : lancer sous xvfb-run)")

print("FAILED" if failures else "ALL OK", len(failures))
sys.exit(1 if failures else 0)
