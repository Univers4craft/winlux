#!/bin/sh
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
runtime=${WINLUX_BIN:-$root/target/release/winlux}
testdir=${WINLUX_TESTDIR:-$root/target/x86_64-pc-windows-msvc/release}

test -x "$runtime" || { echo "runtime absent : $runtime" >&2; exit 1; }
# Binaires GUI autonomes – ne peuvent pas tourner en CI headless,
# mais doivent être mentionnés ici pour satisfaire le contrôle d'hygiène :
# audioplayer calc imageviewer mediaplayer pdfviewer postit screenshot sysinfo taskmgr
# infobulle_suivie : sous xvfb-run, par test-infobulle-suivie.sh, qui en prend une capture (#938).
# cadre_tardif : sous xvfb-run, openbox lancé pendant sa pause, par test-cadre-gestionnaire-tardif.sh (Forgejo #1724).
# feuille_proprietes : sous xvfb-run avec openbox, cliquée par test-feuille-proprietes.sh (Forgejo #1684).
# loadlib_search : lancé depuis un Bureau factice par test-loadlibrary-personal-cwd.sh (#1019).
# taille_affichage : sous xvfb-run et openbox, par test-taille-affichage.sh (Forgejo #1725).
# souris_apparition : sous xvfb-run, sans gestionnaire de fenêtres, par test-souris-apparition.sh.
# legende_sdl : sous xvfb-run et openbox, par test-legende-sdl.sh (Forgejo #1056).
# clavier_putty : sous xvfb-run, sans gestionnaire de fenêtres, par test-clavier-putty.sh (#928).
# taskdialog_texte : boîte TaskDialog à regarder sous un gestionnaire de fenêtres (Forgejo #53), lancée à la main.

# Faux sysfs pour power_api : batterie à 75 %, 30 Wh restants à 10 W.
power_root="${TMPDIR:-/tmp}/winlux-power-test.$$"
battery="$power_root/sys/class/power_supply/BAT0"
mkdir -p "$battery" "$power_root/run/winlux" "$power_root/etc/winlux"
trap 'rm -rf "$power_root"' EXIT
printf 'Battery\n' > "$battery/type"
printf 'Discharging\n' > "$battery/status"
printf '75\n' > "$battery/capacity"
printf '30000000\n' > "$battery/energy_now"
printf '40000000\n' > "$battery/energy_full"
printf '10000000\n' > "$battery/power_now"

# winpaths : dossier personnel jetable, Documents XDG nommé « Mes documents »,
# et un fichier Linux au nom impossible sous Windows.
paths_home="$power_root/home"
mkdir -p "$paths_home/.config" "$paths_home/Mes documents"
printf 'XDG_DOCUMENTS_DIR="$HOME/Mes documents"\n' > "$paths_home/.config/user-dirs.dirs"
printf 'linux' > "$paths_home/Mes documents/réunion 10:30.txt"


# Assistant de zone de notification factice : à la première icône, il répond
# par un clic droit (relâchement) en (5, 6), comme le ferait le panneau.
notify_helper="$power_root/notify-icon-helper"
cat >"$notify_helper" <<'HELPER'
#!/bin/sh
IFS= read -r line || exit 0
key=$(printf '%s\n' "$line" | cut -f2)
sleep 1  # Après NIM_SETVERSION, comme un vrai clic.
printf '%s\trup\t5\t6\n' "$key"
cat >/dev/null
HELPER
chmod 755 "$notify_helper"

# Bancs de mesure, lancés à la main et jamais ici (ce ne sont pas des tests :
# ils affichent des durées sans rien vérifier) : print_bench (WM_PRINTCLIENT
# et recopie à l'écran, docs/BUILD.md).
for name in hello exitcode p1_suite dll_import dll_deps ntdll_exports register_wait fil_etranger taches_compte chromium_compat cabinet_lz delay_import findfiles winpaths uac_suite crt_suite gui_suite controls_suite comctl_suite bars_suite commdlg_suite menu_suite gui_demo explorer_regression voicerecorder power_api audio_suite d3d_suite gl_vk_suite system32_suite tls_suite print_suite palette_suite cadre_menu_suite periph_probe noms_unicode pile_garde; do
    exe="$testdir/$name.exe"
    test -f "$exe" || { echo "exécutable absent : $exe" >&2; exit 1; }
    printf '\n== %s ==\n' "$name"
    if [ "$name" = exitcode ]; then expected=42; else expected=0; fi
    set +e
    # Sortie audio nulle cadencée : pas de carte son sur les runners CI.
    if [ "$name" = system32_suite ]; then
        # Lecteur C: jetable : la suite écrit dans C:\Windows\System32.
        mkdir -p "$power_root/c"
        WINLUX_DRIVE_C="$power_root/c" WINLUX_GUI=headless "$runtime" "$exe"
    elif [ "$name" = tls_suite ]; then
        # Serveur HTTPS local jetable pour la poignée de main Schannel.
        sh "$root/scripts/run-tls-suite.sh" "$runtime" "$exe"
    elif [ "$name" = taches_compte ]; then
        # Magasin des tâches sous une racine jetable, jamais le vrai (#2230).
        mkdir -p "$power_root/taches"
        WINLUX_ADMIN_ROOT="$power_root/taches" WINLUX_GUI=headless "$runtime" "$exe"
    elif [ "$name" = noms_unicode ]; then
        # Dossier jetable : la suite y crée puis supprime ses fichiers.
        mkdir -p "$power_root/noms_unicode"
        (cd "$power_root/noms_unicode" && WINLUX_GUI=headless "$runtime" "$exe")
    elif [ "$name" = fil_etranger ]; then
        # L'enfant écrit fil_etranger.tid dans le dossier courant : un dossier
        # jetable, car celui du test live peut être en lecture seule.
        mkdir -p "$power_root/fil_etranger"
        (cd "$power_root/fil_etranger" && WINLUX_GUI=headless "$runtime" "$exe")
    elif [ "$name" = winpaths ]; then
        WINLUX_HOME="$paths_home" WINLUX_DRIVE_C="$paths_home" XDG_CONFIG_HOME="$paths_home/.config" WINLUX_WINPATHS_KEEP=1 \
            WINLUX_GUI=headless "$runtime" "$exe"
    else
        # QT_QPA_PLATFORMTHEME : comme la session, que p1_suite ne doit pas voir (#1773).
        QT_QPA_PLATFORMTHEME=gtk3 WINLUX_UAC=allow WINLUX_AUDIO=null WINLUX_TEST=salut WINLUX_GUI=headless WINLUX_POWER_ROOT="$power_root" \
            WINLUX_NOTIFY_ICON_HELPER="$notify_helper" "$runtime" "$exe"
    fi
    actual=$?
    if [ "$name" = winpaths ] && [ "$actual" -eq 0 ]; then
        # Côté Linux : vrai nom accentué, dans le dossier XDG, sans « écriture pour tous ».
        report="$paths_home/Mes documents/Été 2026 — rapport.txt"
        test "$(cat "$report" 2>/dev/null)" = bonjour || { echo "winpaths : $report absent ou faux" >&2; actual=1; }
        mode=$(stat -c %a "$report" 2>/dev/null || echo 777)
        test $(( 0$mode & 2 )) -eq 0 || { echo "winpaths : $report inscriptible par tous ($mode)" >&2; actual=1; }
    fi
    set -e
    test "$actual" -eq "$expected" || {
        echo "$name : code $actual attendu $expected" >&2
        exit 1
    }
done
# Lancement croisé dans l'autre sens : un script Linux lit la sortie d'un .exe.
printf '\n== sortie d un .exe lue par un script Linux ==\n'
captured=$("$runtime" "$testdir/hello.exe" | head -n 1)
test "$captured" = "Bonjour depuis un .exe Windows, execute par Winlux !" || {
    echo "sortie de hello.exe non récupérée : $captured" >&2
    exit 1
}
echo "OK"
# Calculatrice sans fenêtre : signe des résultats, touches ± et % (#209).
printf '\n== calc.exe --selftest ==\n'
WINLUX_GUI=headless "$runtime" "$testdir/calc.exe" --selftest || {
    echo "calc.exe : ± ou % ou résultat négatif faux" >&2
    exit 1
}
echo "OK"
# UAC refusée : uac_suite (requireAdministrator) ne doit pas démarrer.
# 1223 (ERROR_CANCELLED) devient 199 en code de sortie Linux sur 8 bits.
# root est toujours administrateur : le refus ne se teste qu'en utilisateur.
if [ "$(id -u)" -ne 0 ]; then
    printf '\n== uac_suite (refus) ==\n'
    set +e
    WINLUX_UAC=deny WINLUX_GUI=headless "$runtime" "$testdir/uac_suite.exe" >/dev/null
    actual=$?
    set -e
    test "$actual" -eq 199 || { echo "uac_suite refusé : code $actual attendu 199" >&2; exit 1; }
    echo "  OK     programme non démarré après refus"
fi
# Contrôle enfant en hauteur 0 : GetClientRect la relit telle quelle (#2992).
# Sous X, le même PE passe aussi par scripts/test-libelle-vide.sh.
printf '\n== libelle_vide_suite ==\n'
WINLUX_GUI=headless "$runtime" "$testdir/libelle_vide_suite.exe" || {
    echo "libelle_vide_suite : hauteur 0 non conservée" >&2
    exit 1
}
echo "Tous les tests runtime passent."
