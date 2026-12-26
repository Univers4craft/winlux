#!/usr/bin/python3
"""Refonte des pages Paramètres les plus visitées (#898).

Réseau : carte de connexion lisible (plus de « enp0s3 10.0.2.15/24 » brut),
hors ligne dit clairement, lignes vers les pages voisines seulement quand
elles existent. Comptes : carte d'en-tête du compte ouvert. Personnalisation :
aperçu du bureau aux couleurs du mode et de l'accentuation, fond et couleur
choisis marqués par un liseré. Textes nouveaux en quatre langues.
"""
from pathlib import Path
import json
import os
import runpy
import sys
import tempfile

HERE = Path(__file__).resolve().parent
failures = []


def check(condition, message):
    if not condition:
        failures.append(message)


pages = runpy.run_path(str(HERE / "winlux-settings-pages.py"), run_name="redesign_test")
summary = pages["network_summary"]
with tempfile.TemporaryDirectory() as tmp:
    net = Path(tmp)
    (net / "wlp2s0/wireless").mkdir(parents=True)
    (net / "enp0s3").mkdir()
    title, line, glyph = summary({"network": "enp0s3 10.0.2.15/24", "network_connected": "1"}, net)
    check((title, glyph) == ("Ethernet", "ethernet") and "10.0.2.15" in line and "/24" not in line and "enp0s3" not in line,
          f"Ethernet lisible : {title!r} {line!r}")
    title, line, glyph = summary({"network": "wlp2s0 192.168.1.5/24", "network_connected": "1"}, net)
    check((title, glyph) == ("Wi-Fi", "wifi") and "192.168.1.5" in line, f"Wi-Fi reconnu : {title!r}")
    title, line, glyph = summary({"network": "Hors ligne - aucune route par defaut", "network_connected": "0"}, net)
    check(glyph == "offline" and title == "Hors ligne" and "defaut" not in line, f"hors ligne lisible : {line!r}")
    check(summary({}, net)[2] == "offline", "relevé absent : hors ligne")

# Pictogrammes et tuiles Prisme : SVG chargeables à la bonne taille.
for glyph in ("ethernet", "wifi", "offline", "vpn", "hotspot", "drive", "share", "user", "backup"):
    tile = pages["svg_pixbuf"](pages["tile_svg"](glyph, "#9b7bff", "#6a3df0"), 64)
    icon = pages["svg_pixbuf"](pages["line_svg"](glyph, "#6a3df0"), 24)
    check(tile.get_width() == 64 and icon.get_width() == 24, f"pictogramme {glyph}")

# Compte neuf (#101) : appearance.json ne nomme pas le fond, la page lit celui
# du bureau, wallpaper.json (#799), sinon le fond par défaut.
with tempfile.TemporaryDirectory() as tmp:
    image = Path(tmp) / "fond.png"
    image.write_bytes(b"png")
    share = Path(tmp) / "share"
    (share / "wallpapers").mkdir(parents=True)
    (share / "wallpapers/winlux-prisme-aurore.png").write_bytes(b"png")
    config = Path(tmp) / "config"
    (config / "winlux").mkdir(parents=True)
    saved_env = {k: os.environ.get(k) for k in ("XDG_CONFIG_HOME", "WINLUX_SHARE")}
    os.environ["XDG_CONFIG_HOME"], os.environ["WINLUX_SHARE"] = str(config), str(share)
    try:
        (config / "winlux/wallpaper.json").write_text(json.dumps({"outputs": {"Virtual-1": str(image)}}))
        check(pages["desktop_wallpaper"]() == str(image), "#101 : fond du bureau lu dans wallpaper.json")
        (config / "winlux/wallpaper.json").write_text(json.dumps({"default": str(Path(tmp) / "absent.png")}))
        check(pages["desktop_wallpaper"]() == str(share / "wallpapers/winlux-prisme-aurore.png"),
              "#101 : fond absent ignoré, fond par défaut du bureau")
    finally:
        for k, v in saved_env.items():
            if v is None: os.environ.pop(k, None)
            else: os.environ[k] = v
source = (HERE / "winlux-settings-pages.py").read_text()
check('current = prefs.get("wallpaper") or desktop_wallpaper()' in source, "#101 : la page Fond d'écran retombe sur le fond du bureau")

# Aperçu du bureau : barre des tâches et première icône aux couleurs choisies.
preview = pages["desktop_preview"](None, True, "#6a3df0")
check((preview.get_width(), preview.get_height()) == (240, 135), "aperçu 240×135")
pixels, stride, channels = preview.get_pixels(), preview.get_rowstride(), preview.get_n_channels()
def pixel(x, y):
    at = y * stride + x * channels
    return "#%02x%02x%02x" % tuple(pixels[at:at + 3])
check(pixel(240 // 2 - 26, 135 - 7) == "#6a3df0", f"icône à l'accentuation : {pixel(240 // 2 - 26, 135 - 7)}")
check(pixel(5, 135 - 3) == "#202027", "barre sombre en mode sombre")
light = pages["desktop_preview"](None, False, "#0078d4")
pixels, stride = light.get_pixels(), light.get_rowstride()
check(pixel(5, 135 - 3) == "#eceef3", "barre claire en mode clair")

# Textes nouveaux : anglais, espagnol, allemand.
tr = pages["_TR"]
for key in ("Ethernet", "Lecteurs réseau", "Partage et transfert", "Point d’accès sans fil mobile",
            "Renouveler la connexion", "adresse {address}", "Compte local", "Paramètres associés", "Couleur unie",
            "Aucune connexion. Branchez un câble réseau ou choisissez un réseau Wi-Fi.",
            "Ajouter, connecter et déconnecter un VPN.", "Partager la connexion de ce PC en Wi-Fi.",
            "Dossiers partagés d’autres PC, ouverts dans l’Explorateur.",
            "Partager un dossier, envoyer des fichiers à un PC proche.",
            "Copier vos documents sur un disque ou un dossier partagé."):
    check(len(tr.get(key, ())) == 3 and all(tr[key]), f"« {key} » sans ses trois traductions")

source = (HERE / "winlux-settings-pages.py").read_text()
settings = (HERE / "winlux-settings.py").read_text()
check('(_t("Connexion"), "network")' not in settings and '"network-renew")],' not in settings,
      "Réseau : plus de carte « Connexion » brute ni de bouton isolé")
check('self.execute("network-renew")' in source and "if self.page == 2: self.refresh_network_hero(status)" in settings,
      "Réseau : renouveler depuis la carte, carte relue chaque seconde")
check("page_available(row[0], self.status)" in source, "Réseau : pages voisines absentes non proposées")
check('self.hero("user", name, detail' in source, "Comptes : carte du compte ouvert")
check('add_class("chosen")' in source and "button.chosen" in settings and '"✓ " if str(path) == current' not in source,
      "fond et couleur choisis : liseré, plus de coche dans le titre")
check('self.label(crumb + "  ›" if fold(crumb) != fold(PAGES[self.current]) else " ", "subtitle")' in settings
      and "len(self.shown_pages(category)) > 1:\n            self.label(CATEGORIES" not in settings,
      "fil d'Ariane sur toutes les pages, titre toujours au même endroit (#904)")

# Navigateurs (#923) : confirmation avec éditeur, version, source et empreinte.
settings_module = runpy.run_path(str(HERE / "winlux-settings.py"), run_name="redesign_browsers")
fetcher = runpy.run_path(str(HERE / "prepare-browser-packages.py"), run_name="redesign_fetch")
confirmation, hosts = settings_module["browser_confirmation"], settings_module["BROWSER_HOSTS"]
from urllib.parse import urlparse
check(hosts == {**{ident: urlparse(row[1]).hostname for ident, row in fetcher["SOURCES"].items()},
               fetcher["TOR_ID"]: fetcher["TOR_HOST"]},
      "sources affichées = dépôts réellement utilisés par le téléchargeur")
_, shown = confirmation("firefox", {"version": "147.0.1", "sha256": "ab" * 32})
check("Mozilla" in shown and "147.0.1" in shown and "packages.mozilla.org" in shown and "SHA-256" in shown,
      f"confirmation Firefox : {shown!r}")
_, shown = confirmation("chrome", {})
check("Google" in shown and "connue au téléchargement" in shown and "dl.google.com" in shown, f"version inconnue dite : {shown!r}")
tr = settings_module["_TR"]
for key in ("Installer {name} ?", "Annuler", "Éditeur : {publisher}", "Version : {version}", "Source : https://{host}"):
    check(len(tr.get(key, ())) == 3, f"« {key} » sans ses traductions")
check('button.connect("clicked", lambda _, value=action: self.execute(value))' in settings
      and settings.count("def confirm_browser(") == 1 and settings.count("\nBROWSER_PUBLISHERS = ") == 1
      and "self.browser_confirmed = \"browser-install-\" + ident" in settings,
      "« Installer … » demande confirmation, refus possible, avant tout téléchargement (une seule boîte)")
_box = settings[settings.index("def confirm_browser(self, ident):"):]
_box = _box[:_box.index("dialog.show_all()")]
check("dialog.set_default_response(Gtk.ResponseType.CANCEL)" in _box and "install.set_sensitive(False)" in _box,
      "confirmation : Annuler par défaut, Installer grisé tant que l'index n'est pas lu")
for key in ("Installer", "Recherche de la version chez l’éditeur…",
            "Version : connue au téléchargement (index de l’éditeur injoignable pour l’instant)", "Taille : {size} Mo"):
    check(len(tr.get(key, ())) == 3, f"« {key} » sans ses traductions")

# Menus jamais vides (#998) : politique d'affichage non choisie (display_policy=
# vide) = « follow » ; délai hors liste ajouté avec son libellé ; 4 langues.
check(settings_module["display_policy"]({"display_policy": ""}) == "follow"
      and settings_module["display_policy"]({}) == "follow"
      and settings_module["display_policy"]({"display_policy": "fixed"}) == "fixed", "politique d'affichage effective")
import os, subprocess
probe = r"""
import os, runpy, sys
m = runpy.run_path(sys.argv[1], run_name="probe")
Gtk = m["Gtk"]
box = Gtk.Box()
w = m["Settings"].__new__(m["Settings"])
combo = m["Settings"].choice_row(w, box, "x", [("follow", m["_t"]("Suivre la taille de la VM")), ("fixed", m["_t"]("Définition fixe"))], m["display_policy"]({"display_policy": ""}), "display-")
empty = m["Settings"].choice_row(w, box, "x", [("a", "A"), ("b", "B")], "", "p-")
delay = m["Settings"].choice_row(w, box, "x", [(s, m["delay_text"](s)) for s in m["POWER_DELAYS"]], 1200, "p-", m["delay_text"])
print(combo.get_active_text() or "", "|", empty.get_active_text() or "", "|", delay.get_active_text() or "")
"""
for lang in ("fr", "en", "es", "de"):
    env = dict(os.environ, WINLUX_LANG=lang, LANG=f"{lang}_FR.UTF-8" if lang == "fr" else "C.UTF-8", NO_AT_BRIDGE="1")
    # Vrais menus GTK : il faut un écran (CI : xvfb-run, comme les autres tests GTK).
    result = subprocess.run([sys.executable, "-c", probe, str(HERE / "winlux-settings.py")], env=env,
                            capture_output=True, text=True, timeout=60)
    out = result.stdout.strip().splitlines()
    parts = [p.strip() for p in (out[-1] if out else "").split("|")]
    check(len(parts) == 3 and all(parts), f"menu vide en {lang} : {parts} {result.stderr.strip()[-300:]}")

# Recherche par le contenu des pages (#1447) : « barre des tâches », « mot de
# passe » ou « veille » ne sont le titre d'aucune page ; une recherche sans
# réponse le dit au lieu de laisser la liste vide.
main = runpy.run_path(str(HERE / "winlux-settings.py"), run_name="search_test")
fold, page_matches, all_pages = main["fold"], main["page_matches"], main["PAGES"]


def found(text):
    query = fold(text.strip())
    return {page for page in range(len(all_pages)) if page_matches(page, query)}


for text, page in (("barre des taches", 21), ("Taskbar", 21), ("menu démarrer", 21), ("mode sombre", 21),
                   ("mot de passe", 33), ("PIN", 33), ("veille", 23), ("luminosité", 8), ("volume", 16),
                   ("fuseau horaire", 14), ("wifi", 35), ("verrouillage", 18), ("pilotes", 34),
                   ("réinitialiser", 31), ("désinstaller", 39)):
    check(page in found(text), f"recherche « {text} » : {all_pages[page]!r} attendu, {sorted(found(text))}")
check(8 in found("Écran"), "le titre d'une page la trouve toujours")
check(not found("zzzz introuvable"), "rien ne répond à une recherche absurde")
listed = {page for _, members in main["CATEGORIES"] for page in members}
check(set(main["SEARCH_TERMS"]) <= listed, f"mots-clés sur des pages absentes du menu : {sorted(set(main['SEARCH_TERMS']) - listed)}")
source = (HERE / "winlux-settings.py").read_text(encoding="utf-8")
check("set_placeholder" in source and "'Aucun réglage trouvé'" in source, "recherche sans réponse : message traduit")

if failures:
    print("ÉCHEC :\n  " + "\n  ".join(failures), file=sys.stderr)
    sys.exit(1)
print("OK : Réseau, Comptes et Personnalisation refaits (#898), recherche par contenu (#1447)")
