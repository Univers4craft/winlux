#!/usr/bin/python3
"""Barre des tâches d'un compte ouvert par « Changer d'utilisateur ».

Relevé VM du 5 novembre 2026 : le compte camille, créé après la mise à jour
et ouvert en 2e session, avait le bouton Démarrer à x≈838, ni à gauche
(TASKBAR_ALIGN=left) ni au milieu. Ordre de ses greffons :
3 1 2 8 10 12 4 7 9 13 (depuis #703). C'est la copie figée de xfce4-panel.xml, avec le
séparateur 3 étiré et le contrepoids 13 au bout. winlux-user-session
n'appliquait l'alignement que dans la 1re session.

1. winlux-user-session applique l'alignement dans toute session.
2. Sur l'état de camille (xfconf simulé), align-left et align-center donnent
   le bon ordre et le bon étirement, sans relancer la barre.

Plus loin : Vue des tâches et Rechercher recopiés par la barre sous un nom
numéroté gardés dans l'ordre (#885), genmon vide hors du bloc attendu par le
contrepoids et valeur du cache rendue sans attendre (#887).
"""
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parent.parent
failures = []


def ok(condition, label):
    print(("OK   " if condition else "ÉCHEC ") + label)
    if not condition:
        failures.append(label)


# ── 1. Toute session applique l'alignement ──────────────────────────────────
session = (ROOT / "scripts/winlux-user-session.sh").read_text()
block = session[session.index('if test "$primary" != 1 && test -x /usr/bin/winlux-control; then ('):]
block = block[:block.index("\nfi\n")]
ok('winlux-control "align-$alignment"' in block and "TASKBAR_ALIGN" in block,
   "2e session : l'alignement de la barre est appliqué")
ok(session.index('if test "$primary" != 1 && test -x /usr/bin/winlux-control') >
   session.index("start panel.log taskbar"),
   "alignement après le lancement de la barre (xfconf la met à jour en direct)")

# ── 2. État de camille corrigé par winlux-control ───────────────────────────
template = (ROOT / "integration/native/config/xfce4/xfconf/xfce-perchannel-xml/xfce4-panel.xml").read_text()
ok('<value type="int" value="3"/><value type="int" value="13"/>' in template
   and 'name="plugin-3" type="string" value="separator"><property name="expand" type="bool" value="true"/>' in template,
   "modèle : contrepoids 13 juste après le séparateur 3, à sa place dans les deux alignements (#920)")

FAKE = r'''#!/usr/bin/python3
import json, os, sys
store = os.environ["FAKE_XFCONF"]
data = json.load(open(store))
args = sys.argv[1:]
prop = args[args.index("-p") + 1]
values = [args[i + 1] for i, a in enumerate(args) if a == "-s"]
with open(os.environ["FAKE_XFCONF_LOG"], "a") as log:
    log.write(" ".join(args) + "\n")
if values:
    data[prop] = values if "-a" in args else values[0]
    json.dump(data, open(store, "w"))
    sys.exit(0)
if prop not in data:
    sys.exit(1)
value = data[prop]
if isinstance(value, list):
    print(f"Value is an array with {len(value)} items:\n")
    print("\n".join(value))
else:
    print(value)
'''

with tempfile.TemporaryDirectory() as directory:
    work = Path(directory)
    (work / "bin").mkdir()
    (work / "root/etc/winlux").mkdir(parents=True)
    (work / "home").mkdir()
    fake = work / "bin/xfconf-query"
    fake.write_text(FAKE)
    fake.chmod(0o755)
    for tool in ("pgrep", "xfce4-panel"):
        (work / "bin" / tool).write_text(f'#!/bin/sh\necho "{tool} $*" >> "$FAKE_XFCONF_LOG"\nexit 1\n')
        (work / "bin" / tool).chmod(0o755)
    store, log = work / "xfconf.json", work / "xfconf.log"

    def camille():
        state = {"/panels/panel-1/plugin-ids": "3 1 2 8 10 12 4 7 9 13".split(),
                 "/plugins/plugin-3": "separator", "/plugins/plugin-3/expand": "true",
                 "/plugins/plugin-10": "systray", "/plugins/plugin-12": "genmon"}
        for number in (4, 7, 9, 13):  # barre de #703 : réseau/son/batterie = 4
            state[f"/plugins/plugin-{number}"] = "genmon"
        store.write_text(json.dumps(state))
        log.write_text("")

    def align(how):
        result = subprocess.run(
            ["sh", str(ROOT / "scripts/winlux-control.sh"), f"align-{how}"],
            env={**os.environ, "PATH": f"{work}/bin:/usr/bin:/bin", "WINLUX_CONTROL_ROOT": str(work / "root"),
                 "HOME": str(work / "home"), "XDG_CONFIG_HOME": str(work / "home/.config"),
                 "WINLUX_CONTROL_NO_STATUS": "1", "WINLUX_ROOT_SOCKET": str(work / "absent.sock"),
                 "FAKE_XFCONF": str(store), "FAKE_XFCONF_LOG": str(log)},
            capture_output=True, text=True, timeout=30)
        state = json.loads(store.read_text())
        return result, " ".join(state["/panels/panel-1/plugin-ids"]), state["/plugins/plugin-3/expand"]

    camille()
    result, ids, expand = align("left")
    ok(result.returncode == 0, f"align-left réussit ({result.stderr.strip()[:200]})")
    ok(ids == "3 13 1 2 8 46 10 12 4 7 9" and expand == "false",
       f"à gauche : séparateur 3 non étiré, Démarrer contre le bord (ids {ids}, expand {expand})")
    ok("xfce4-panel -r" not in log.read_text(), "pas de relance de la barre (13 déjà chargé)")

    camille()
    result, ids, expand = align("center")
    ok(result.returncode == 0, "align-center réussit")
    ok(ids.startswith("3 13 1 2 8") and expand == "true",
       f"centrée : contrepoids 13 juste après le séparateur 3 (ids {ids})")
    ok(re.fullmatch(r"3 13 1 2 8 46 10 12 4 7 9", ids) is not None, "centrée : zone de notification et clavier gardés")
    ok("xfce4-panel -r" not in log.read_text(), "centrée : pas de relance de la barre")

# ── 3. Fichiers propres au compte (relevé VM du 7 novembre 2026) ───────────
# /run/winlux est collant : action.txt du 1er compte (0600) ne pouvait pas
# être remplacé par camille, winlux-control s'arrêtait sur « Opération en
# cours… » avant d'agir, et la barre restait avec 13 au bout.
control = (ROOT / "scripts/winlux-control.sh").read_text()
ok('mine="$run/control-$uid"' in control and 'log="$mine/action.log"' in control
   and 'mkdir "$mine/control.lock"' in control, "winlux-control : message, journal et verrou par compte")
ok('control_tmp=$(fresh "$status_file")' in control and 'publish "$control_tmp" "$status_file"' in control
   and 'status_file="$mine/control.txt"' in control,
   "relevé d'état propre au compte (#74), publié sans faire échouer l'action")
with tempfile.TemporaryDirectory() as directory:
    work = Path(directory)
    for sub in ("bin", "root/etc/winlux", "home"):
        (work / sub).mkdir(parents=True)
    fake = work / "bin/xfconf-query"
    fake.write_text(FAKE)
    fake.chmod(0o755)
    for tool in ("pgrep", "xfce4-panel"):
        (work / "bin" / tool).write_text("#!/bin/sh\nexit 1\n")
        (work / "bin" / tool).chmod(0o755)
    run = work / "root/run/winlux"
    run.mkdir(parents=True)
    store, log = work / "xfconf.json", work / "xfconf.log"
    state = {"/panels/panel-1/plugin-ids": "3 1 15 14 2 8 10 12 4 7 9 13".split(),
             "/plugins/plugin-3": "separator", "/plugins/plugin-3/expand": "true",
             "/plugins/plugin-10": "systray", "/plugins/plugin-12": "genmon",
             "/plugins/plugin-15": "launcher", "/plugins/plugin-15/items": ["winlux-search.desktop"],
             "/plugins/plugin-14": "launcher", "/plugins/plugin-14/items": ["winlux-taskview.desktop"]}
    store.write_text(json.dumps(state))
    log.write_text("")
    # Le compte de test n'est pas root (en root sur ce poste : nobody).
    as_user = []
    if os.getuid() == 0:
        as_user = ["setpriv", "--reuid=65534", "--regid=65534", "--clear-groups"]
        subprocess.run(["chmod", "-R", "a+rwX", str(work)], check=True)
        os.chmod(work, 0o777)
    uid = 65534 if as_user else os.getuid()
    (run / f"control-{uid}").mkdir()
    if as_user:
        os.chown(run / f"control-{uid}", 65534, 65534)
    # Fichiers du 1er compte, que camille ne peut pas remplacer : dossier
    # partagé fermé en écriture, comme pour un autre propriétaire.
    (run / "action.txt").write_text("message du premier compte\n")
    os.chmod(run / "action.txt", 0o600)
    os.chmod(run, 0o555)
    try:
        result = subprocess.run(
            as_user + ["sh", str(ROOT / "scripts/winlux-control.sh"), "align-center"],
            env={**os.environ, "PATH": f"{work}/bin:/usr/bin:/bin", "WINLUX_CONTROL_ROOT": str(work / "root"),
                 "WINLUX_CONTROL_PER_ACCOUNT": "1", "HOME": str(work / "home"),
                 "XDG_CONFIG_HOME": str(work / "home/.config"), "WINLUX_CONTROL_NO_STATUS": "1",
                 "WINLUX_ROOT_SOCKET": str(work / "absent.sock"), "FAKE_XFCONF": str(store), "FAKE_XFCONF_LOG": str(log)},
            capture_output=True, text=True, timeout=30)
    finally:
        os.chmod(run, 0o755)
    ids = " ".join(json.loads(store.read_text())["/panels/panel-1/plugin-ids"])
    ok(result.returncode == 0, f"camille : align-center réussit malgré action.txt du 1er compte ({result.stderr.strip()[:300]})")
    ok(ids.startswith("3 13 1 15 14 2 8"), f"camille : contrepoids 13 juste après le séparateur 3 (ids {ids})")
    mine = run / f"control-{uid}"
    ok((mine / "action.txt").read_text().strip() == "Opération terminée." if (mine / "action.txt").exists() else False,
       "camille : son message dans /run/winlux/control-<uid>/action.txt")
    ok((run / "action.txt").read_text() == "message du premier compte\n" and not list(run.glob("action.txt.tmp.*")),
       "le message du 1er compte reste, aucun action.txt.tmp.* laissé")
    ok(not (mine / "control.lock").exists(), "verrou du compte libéré")

# Icônes de la barre : un dossier par compte, repli dans ~/.cache.
tray = (ROOT / "scripts/winlux-tray.py").read_text()
ok('Path(f"/run/winlux/tray-{os.getuid()}")' in tray and 'os.access(candidate, os.W_OK)' in tray,
   "winlux-tray : dossier d'icônes par compte, repli si non inscriptible")
with tempfile.TemporaryDirectory() as directory:
    home = Path(directory)
    blocked = home / "blocked"
    blocked.mkdir()
    env = {k: v for k, v in os.environ.items() if k != "WINLUX_TRAY_DIR"}
    env.update(HOME=str(home), XDG_CACHE_HOME=str(home / "cache"), PATH="/usr/bin:/bin")
    probe = subprocess.run(["python3", "-B", "-c", f"""
import os, runpy, sys
from pathlib import Path
os.environ['WINLUX_TRAY_DIR'] = {str(blocked)!r}
os.chmod({str(blocked)!r}, 0o555)
sys.argv = ['winlux-tray', 'balance']
try:
    runpy.run_path({str(ROOT / 'scripts/winlux-tray.py')!r}, run_name='__main__')
except SystemExit:
    pass
"""], env=env, capture_output=True, text=True, timeout=30)
    os.chmod(blocked, 0o755)
    out = probe.stdout.strip()
    if os.getuid() == 0:
        ok(probe.returncode == 0 and "spacer-0.svg" in out, f"winlux-tray balance sans erreur ({out or probe.stderr[-200:]})")
    else:
        ok(probe.returncode == 0 and f"{home}/cache/winlux/tray/spacer-0.svg" in out,
           f"dossier d'icônes non inscriptible : repli dans ~/.cache, pas de PermissionError ({out or probe.stderr[-300:]})")

# ── 5. Vue des tâches recopiée sous un nom numéroté (#885) ──────────────────
# Portable de damien, 8 novembre 2026 : launcher-15/17941231871.desktop, dont
# items ne nomme plus winlux-taskview.desktop ; align-center retirait le 15.
with tempfile.TemporaryDirectory() as directory:
    work = Path(directory)
    for sub in ("bin", "root/etc/winlux", "home/.config/xfce4/panel/launcher-15", "home/.config/xfce4/panel/launcher-16"):
        (work / sub).mkdir(parents=True)
    fake = work / "bin/xfconf-query"
    fake.write_text(FAKE)
    fake.chmod(0o755)
    for tool in ("pgrep", "xfce4-panel"):
        (work / "bin" / tool).write_text("#!/bin/sh\nexit 1\n")
        (work / "bin" / tool).chmod(0o755)
    panel = work / "home/.config/xfce4/panel"
    (panel / "launcher-15/17941231871.desktop").write_text(
        "[Desktop Entry]\nName=Vue des tâches\nExec=winlux-taskview\n"
        "X-XFCE-Source=file:///usr/share/applications/winlux-taskview.desktop\n")
    (panel / "launcher-16/123.desktop").write_text("[Desktop Entry]\nName=Rechercher\nExec=winlux-search\n")
    store, log = work / "xfconf.json", work / "xfconf.log"
    for how, expected in (("center", "3 13 1 16 15 2 8 46 10 12 4 7 9"), ("left", "3 13 1 16 15 2 8 46 10 12 4 7 9")):
        state = {"/panels/panel-1/plugin-ids": "3 1 2 8 10 12 4 7 9 13".split(),
                 "/plugins/plugin-3": "separator", "/plugins/plugin-3/expand": "true",
                 "/plugins/plugin-10": "systray", "/plugins/plugin-12": "genmon",
                 "/plugins/plugin-15": "launcher", "/plugins/plugin-15/items": ["17941231871.desktop"],
                 "/plugins/plugin-16": "launcher", "/plugins/plugin-16/items": ["123.desktop"]}
        for number in (4, 7, 9, 13):
            state[f"/plugins/plugin-{number}"] = "genmon"
        store.write_text(json.dumps(state))
        log.write_text("")
        result = subprocess.run(
            ["sh", str(ROOT / "scripts/winlux-control.sh"), f"align-{how}"],
            env={**os.environ, "PATH": f"{work}/bin:/usr/bin:/bin", "WINLUX_CONTROL_ROOT": str(work / "root"),
                 "HOME": str(work / "home"), "XDG_CONFIG_HOME": str(work / "home/.config"),
                 "WINLUX_CONTROL_NO_STATUS": "1", "WINLUX_ROOT_SOCKET": str(work / "absent.sock"),
                 "FAKE_XFCONF": str(store), "FAKE_XFCONF_LOG": str(log)},
            capture_output=True, text=True, timeout=30)
        ids = " ".join(json.loads(store.read_text())["/panels/panel-1/plugin-ids"])
        ok(result.returncode == 0 and ids == expected,
           f"align-{how} : Rechercher (16) et Vue des tâches (15) reconnus à leur fichier recopié ({ids})")

# ── 6. Contrepoids : genmon vide et cache repris tout de suite (#887) ───────
import ast
import time as _time
tree = ast.parse(tray)
wanted = {"_genmon_blank", "_settled_balance", "balance_width"}
scope = {"re": re, "os": os, "subprocess": subprocess, "time": _time, "Path": Path}
exec(compile(ast.Module(body=[node for node in tree.body if isinstance(node, ast.FunctionDef) and node.name in wanted],
                        type_ignores=[]), "winlux-tray.py", "exec"), scope)
with tempfile.TemporaryDirectory() as directory:
    work = Path(directory)
    for name, output in (("vide", "<txt></txt><tool></tool>"), ("image", "<img>/tmp/x.svg</img>"), ("texte", "<txt>12:00</txt>")):
        script = work / name
        script.write_text(f"#!/bin/sh\necho '{output}'\n")
        script.chmod(0o755)
    blank = scope["_genmon_blank"]
    ok(blank(str(work / "vide")) and not blank(str(work / "image")) and not blank(str(work / "texte")) and not blank(""),
       "genmon sans image ni texte (clavier tactile sans écran tactile) : hors du bloc attendu")
    cache = work / "taskbar-balance"
    ids = [3, 13, 1, 15, 2, 8, 10, 12, 4, 7, 9]
    cache.write_text("1920:" + ",".join(map(str, ids)) + " 317\n")
    calls = []
    scope.update(_panel_children=lambda: (calls.append(1), ([(12, 1600, 1)], 1920))[1],
                 _seconds_since_start=lambda pid: 1.0, _balance_cache=lambda: cache)
    began = _time.monotonic()
    width = scope["_settled_balance"](ids, {10, 12, 4, 7, 9}, set())
    ok(width == 317 and _time.monotonic() - began < 1,
       f"même écran, même ordre : contrepoids du cache rendu sans attendre ({width}, {_time.monotonic() - began:.1f} s)")

# ── 7. Barre flottante en deux capsules (#889, maquette 5-B) ────────────────
# STYLE=floating : Démarrer, Rechercher, Vue des tâches et fenêtres dans le
# panneau 1 (longueur ajustée, centré ou en bas à gauche) ; zone de
# notification, état, heure et cloche dans un panneau 2 en bas à droite.
# Retour au style classique : panneau 2 retiré, rien de perdu.
with tempfile.TemporaryDirectory() as directory:
    work = Path(directory)
    for sub in ("bin", "root/etc/winlux", "home/.config/winlux"):
        (work / sub).mkdir(parents=True)
    fake = work / "bin/xfconf-query"
    fake.write_text(FAKE)
    fake.chmod(0o755)
    for tool in ("pgrep", "xfce4-panel"):
        (work / "bin" / tool).write_text("#!/bin/sh\nexit 1\n")
        (work / "bin" / tool).chmod(0o755)
    store, log = work / "xfconf.json", work / "xfconf.log"
    conf = work / "home/.config/winlux/taskbar.conf"
    state = {"/panels": ["1"], "/panels/panel-1/plugin-ids": "3 13 1 2 8 46 10 12 4 7 9".split(),
             "/panels/panel-1/size": "40", "/panels/panel-1/length": "100",
             "/plugins/plugin-3": "separator", "/plugins/plugin-3/expand": "true",
             "/plugins/plugin-10": "systray", "/plugins/plugin-12": "genmon"}
    for number in (4, 7, 9, 13):
        state[f"/plugins/plugin-{number}"] = "genmon"
    store.write_text(json.dumps(state))

    def run(how):
        log.write_text("")
        result = subprocess.run(
            ["sh", str(ROOT / "scripts/winlux-control.sh"), f"align-{how}"],
            env={**os.environ, "PATH": f"{work}/bin:/usr/bin:/bin", "WINLUX_CONTROL_ROOT": str(work / "root"),
                 "HOME": str(work / "home"), "XDG_CONFIG_HOME": str(work / "home/.config"),
                 "WINLUX_CONTROL_NO_STATUS": "1", "WINLUX_ROOT_SOCKET": str(work / "absent.sock"),
                 "FAKE_XFCONF": str(store), "FAKE_XFCONF_LOG": str(log)},
            capture_output=True, text=True, timeout=30)
        return result, json.loads(store.read_text())

    for how, anchor in (("center", "p=10;x=0;y=0"), ("left", "p=8;x=0;y=0")):
        conf.write_text(f"STYLE=floating\nALIGN={how}\n")
        result, state = run(how)
        main, side = " ".join(state["/panels/panel-1/plugin-ids"]), " ".join(state.get("/panels/panel-2/plugin-ids", []))
        ok(result.returncode == 0 and main == "3 44 1 2 45 8" and side == "40 42 10 12 4 7 9 43 41"
           and state["/panels"] == ["1", "2"],
           f"flottante {how} : deux capsules ({main} | {side}) {result.stderr.strip()[:200]}")
        ok(state["/panels/panel-1/length"] == "1" and state["/panels/panel-1/length-adjust"] == "true"
           and state["/panels/panel-1/position"] == anchor,
           f"flottante {how} : capsule principale à la longueur de son contenu, ancrée {anchor}")
        ok(state["/panels/panel-2/position"] == "p=4;x=0;y=0" and state["/panels/panel-2/size"] == "40"
           and state["/panels/panel-2/length-adjust"] == "true",
           "flottante : capsule d'état en bas à droite, même hauteur")
        ok(all(state[f"/plugins/plugin-{n}"] == "separator" for n in range(40, 46)),
           "flottante : marges et réserves des coins (40 à 45) créées")
    conf.write_text("STYLE=classic\nALIGN=center\n")
    result, state = run("center")
    main = " ".join(state["/panels/panel-1/plugin-ids"])
    ok(result.returncode == 0 and state["/panels"] == ["1"] and main == "3 13 1 2 8 46 10 12 4 7 9"
       and state["/panels/panel-1/length"] == "100" and state["/panels/panel-1/position"] == "p=10;x=0;y=0",
       f"retour au style classique : un seul panneau pleine largeur, rien de perdu ({main})")

# ── 8. Bascule gauche ↔ centre en direct, sans relance (#920) ──────────────
# Portable de damien : chaque bascule relançait la barre (~0,9 s) puis le
# contrepoids sautait. Même ordre dans les deux alignements : seuls
# plugin-3/expand et le contrepoids (rafraîchi tout de suite) changent.
with tempfile.TemporaryDirectory() as directory:
    work = Path(directory)
    for sub in ("bin", "root/etc/winlux", "home/.config"):
        (work / sub).mkdir(parents=True)
    fake = work / "bin/xfconf-query"
    fake.write_text(FAKE)
    fake.chmod(0o755)
    store, log = work / "xfconf.json", work / "xfconf.log"
    # Barre lancée : pgrep la trouve, xfce4-panel note ses appels.
    (work / "bin/pgrep").write_text("#!/bin/sh\necho 4242\n")
    (work / "bin/xfce4-panel").write_text('#!/bin/sh\necho "xfce4-panel $*" >> "$FAKE_XFCONF_LOG"\n')
    # Nom org.xfce.Panel pris sur le bus, sauf si FAKE_PANEL_OFF_BUS est posé.
    (work / "bin/gdbus").write_text('#!/bin/sh\nif test -n "${FAKE_PANEL_OFF_BUS:-}"; then echo "(false,)"; else echo "(true,)"; fi\n')
    for tool in ("pgrep", "xfce4-panel", "gdbus"):
        (work / "bin" / tool).chmod(0o755)
    state = {"/panels/panel-1/plugin-ids": "3 13 1 2 8 46 10 12 4 7 9".split(),
             "/plugins/plugin-3": "separator", "/plugins/plugin-3/expand": "true",
             "/plugins/plugin-10": "systray", "/plugins/plugin-12": "genmon"}
    for number in (4, 7, 9, 13):
        state[f"/plugins/plugin-{number}"] = "genmon"
    store.write_text(json.dumps(state))
    env = {**os.environ, "PATH": f"{work}/bin:/usr/bin:/bin", "WINLUX_CONTROL_ROOT": str(work / "root"),
           "HOME": str(work / "home"), "XDG_CONFIG_HOME": str(work / "home/.config"),
           "WINLUX_CONTROL_NO_STATUS": "1", "WINLUX_ROOT_SOCKET": str(work / "absent.sock"),
           "FAKE_XFCONF": str(store), "FAKE_XFCONF_LOG": str(log)}
    for how, expand in (("left", "false"), ("center", "true"), ("left", "false")):
        log.write_text("")
        result = subprocess.run(["sh", str(ROOT / "scripts/winlux-control.sh"), f"align-{how}"], env=env,
                                capture_output=True, text=True, timeout=30)
        data = json.loads(store.read_text())
        calls = log.read_text()
        saved = (work / "root/etc/winlux/preferences.conf").read_text()
        ok(result.returncode == 0 and " ".join(data["/panels/panel-1/plugin-ids"]) == "3 13 1 2 8 46 10 12 4 7 9"
           and data["/plugins/plugin-3/expand"] == expand,
           f"align-{how} en direct : même ordre, séparateur 3 étiré = {expand} {result.stderr.strip()[:200]}")
        ok("xfce4-panel -r" not in calls and "--plugin-event=genmon-13:refresh:bool:true" in calls,
           f"align-{how} en direct : barre pas relancée, contrepoids rafraîchi tout de suite")
        ok(f"TASKBAR_ALIGN={how}" in saved, f"align-{how} : alignement enregistré pour le contrepoids")

    # Ouverture de session : le processus xfce4-panel existe (pgrep le voit)
    # mais n'a pas encore pris org.xfce.Panel. Aucun --plugin-event ne doit
    # partir, sinon xfce4-panel ouvre « Impossible d'envoyer un message D-Bus ».
    log.write_text("")
    result = subprocess.run(["sh", str(ROOT / "scripts/winlux-control.sh"), "align-center"],
                            env={**env, "FAKE_PANEL_OFF_BUS": "1"}, capture_output=True, text=True, timeout=30)
    data = json.loads(store.read_text())
    ok(result.returncode == 0 and data["/plugins/plugin-3/expand"] == "true"
       and "--plugin-event" not in log.read_text(),
       f"barre pas encore sur le bus : réglage appliqué, aucun message D-Bus envoyé {result.stderr.strip()[:200]}")

if failures:
    raise SystemExit(f"{len(failures)} échec(s)")
print("OK: barre d'une 2e session alignée comme la 1re")
