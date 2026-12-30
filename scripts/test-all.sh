#!/bin/sh
# Suite complète de tests locaux en une seule commande :
#   sh scripts/test-all.sh            tout ce que la CI lance sur l'hôte
#   sh scripts/test-all.sh --rapide   sans compilation ni tests PE (quelques minutes)
#   sh scripts/test-all.sh site       seulement les étapes dont le nom contient « site »
#                                     (filtre combinable avec --rapide)
#
# Les étapes sont lues dans .github/workflows/ci.yml : une vérification ajoutée
# à la CI est aussi lancée ici, sans liste à tenir à jour. Les étapes qui
# demandent sudo ou un outil absent (xvfb-run, mingw) sont sautées et listées
# à la fin. Les tests en VM (ISO complète) restent ceux de release.yml.
set -u
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root" || exit 1
quick=0 filter=
for argument in "$@"; do
    case "$argument" in --rapide) quick=1 ;; *) filter=$argument ;; esac
done
# Jamais sur l'écran de la session, et comme en CI, sans affichage : avec
# DISPLAY, des tests Rust (boîte de tâche, boîte Ouvrir) ouvraient de vraies
# fenêtres sur le bureau du développeur et attendaient un clic. Les étapes
# graphiques lancent leur propre serveur X (xvfb-run).
unset DISPLAY WAYLAND_DISPLAY
logs=$(mktemp -d "${TMPDIR:-/tmp}/winlux-tests.XXXXXX")
passed=0 failed=0 skipped=0
# Commandes déjà lancées : une même commande, venue de ci.yml et de
# test-all.d, ne tourne qu'une fois (#945).
deja=
failures= skips=

# Ressources (#991) : une étape ne démarre que si la machine a la mémoire
# qu'elle demande (scripts/test-memoire.tsv, 1024 Mo par défaut, plus une
# marge) et si le processeur n'est pas saturé (voir charge_trop_forte) ;
# sinon elle attend, au plus WINLUX_TEST_ATTENTE secondes
# (300 par défaut), puis part quand même. WINLUX_TEST_ATTENTE=0 désactive
# l'attente. Le pic mémoire de chaque étape est noté dans memoire.tsv du
# dossier des journaux, pour tenir la table à jour avec des mesures.
attente_max=${WINLUX_TEST_ATTENTE:-300}
marge_mo=${WINLUX_TEST_MARGE_MO:-512}
processeurs=$(nproc 2>/dev/null || echo 1)
attente_totale=0
memoire_libre_mo() { awk '/^MemAvailable:/ { print int($2 / 1024); exit }' /proc/meminfo 2>/dev/null || echo 0; }
# Processeur saturé : des tâches attendent le processeur plus de
# WINLUX_TEST_PRESSION % du temps sur 10 s (/proc/pressure/cpu, 10 par
# défaut), ou, sans cette mesure, la charge sur une minute dépasse les trois
# quarts des processeurs. La charge seule ne voyait pas les rafales de
# mksquashfs ou de cargo des jobs voisins (#991).
pression_max=${WINLUX_TEST_PRESSION:-10}
charge_trop_forte() {
    if test -r /proc/pressure/cpu; then
        awk -v m="$pression_max" '/^some/ { split($2, a, "="); exit !(a[2] + 0 > m) }' /proc/pressure/cpu
    else
        awk -v n="$processeurs" '{ exit !($1 * 4 > n * 3) }' /proc/loadavg 2>/dev/null
    fi
}
besoin_mo() {
    awk -F '\t' -v n="$1" '$1 == n { print $2; trouve = 1; exit } END { if (!trouve) print 1024 }' \
        "$root/scripts/test-memoire.tsv" 2>/dev/null || echo 1024
}
attendre_ressources() {
    test "$attente_max" -gt 0 2>/dev/null || return 0
    test -r /proc/meminfo || return 0
    besoin=$(( $(besoin_mo "$1") + marge_mo ))
    attendu=0
    while test "$attendu" -lt "$attente_max"; do
        if test "$(memoire_libre_mo)" -ge "$besoin" && ! charge_trop_forte; then break; fi
        sleep 5; attendu=$((attendu + 5))
    done
    attente_totale=$((attente_totale + attendu))
    test "$attendu" -gt 0 && printf '[attendu %ss] ' "$attendu"
    return 0
}
mesure=
test -x /usr/bin/time && mesure=1

step() {
    name=$1; shift
    case "$name $*" in *"$filter"*) ;; *) return 0 ;; esac
    cle=$(printf '%s' "$*" | sed -e 's#^timeout -k 30 2700 ##' -e 's#^sh -c ##' -e 's#/usr/bin/##g' -e "s/[\"']//g")
    if printf '%s\n' "$deja" | grep -qxF -- "$cle"; then
        skip "$name" "même commande déjà lancée plus haut"; return 0
    fi
    deja="$deja
$cle"
    log="$logs/$(printf '%s' "$name" | tr -c 'A-Za-z0-9._-' '_').log"
    attendre_ressources "$name"
    printf '%-60s' "$name"
    start=$(date +%s)
    if lancer "$@" >"$log" 2>&1; then
        passed=$((passed + 1)); printf ' OK (%ss)\n' "$(( $(date +%s) - start ))"
    else
        failed=$((failed + 1)); failures="$failures
  - $name (journal : $log)"
        printf ' ÉCHEC\n'; tail -n 15 "$log" | sed 's/^/      /'
    fi
}
# Lance l'étape et note son pic mémoire (Mo) si /usr/bin/time est là.
lancer() {
    if test -n "$mesure"; then
        /usr/bin/time -f '%M' -o "$logs/pic.txt" "$@"; code=$?
        printf '%s\t%s\n' "$name" "$(( $(tail -n 1 "$logs/pic.txt" 2>/dev/null | tr -cd 0-9) / 1024 ))" >>"$logs/memoire.tsv" 2>/dev/null
        return $code
    fi
    "$@"
}
skip() { case "$1" in *"$filter"*) ;; *) return 0 ;; esac; skipped=$((skipped + 1)); skips="$skips
  - $1 ($2)"; }

if test "$quick" = 0 && test -z "$filter"; then
    step "Compilation du runtime" cargo build --release -p winlux
    step "Tests unitaires Rust (cargo test)" cargo test -p winlux
    if command -v cargo >/dev/null && test -f scripts/build-tests.sh; then
        step "Programmes Windows de test (build-tests)" bash scripts/build-tests.sh
    fi
fi

# Noms courts acceptés par le filtre (« contraste », « site »…) : le filtre
# porte sur le nom de l'étape et sa commande.
# Commandes « scripts/test-… » de la CI (ci.yml, et les tests d'hôte de
# release.yml), une par ligne ; la boucle des fenêtres surgissantes est dépliée.
grep -hE '^\s*(run: )?(sudo |xvfb-run [^/]*)?(/usr/bin/)?(python3|sh|bash|dbus-run-session)[^#]*(scripts/test-|installation/tests/test)[A-Za-z0-9_.-]+' \
    .github/workflows/ci.yml .github/workflows/release.yml .github/workflows/installation.yml |
    sed -E 's/^\s*(run: )?//' | awk '!seen[$0]++' |
    while IFS= read -r line; do
        case "$line" in
            *'"$popup"'*) for popup in start volume power calendar; do printf '%s\n' "$line" | sed "s/\"\$popup\"/$popup/"; done ;;
            *) printf '%s\n' "$line" ;;
        esac
    done >"$logs/steps.txt"
while IFS= read -r command; do
    script=$(printf '%s\n' "$command" | grep -oE '(scripts/test-|installation/tests/test)[A-Za-z0-9_-]+\.(py|sh)( [a-z]+$)?' | tail -n 1)
    case "$command" in
        sudo*) skip "$script" "demande sudo"; continue ;;
        *-vm.sh*|*qemu*|*vm-guest*) skip "$script" "VM et ISO complète (release.yml)"; continue ;;
        *xvfb-run*) command -v xvfb-run >/dev/null 2>&1 || { skip "$script" "xvfb-run absent"; continue; } ;;
    esac
    case "$script" in
        scripts/test-runtime.sh|scripts/test-runtime-parallel.sh|scripts/test-image-memory.py|scripts/test-loadlibrary-personal-cwd.sh|scripts/test-integration.sh|scripts/test-mingw.sh)
            if test "$quick" = 1; then skip "$script" "mode rapide"; continue; fi
            test -d target/x86_64-pc-windows-msvc/release || { skip "$script" "programmes PE non compilés"; continue; } ;;
    esac
    if test "$script" = scripts/test-mingw.sh; then
        command -v x86_64-w64-mingw32-gcc >/dev/null 2>&1 || { skip "$script" "MinGW-w64 absent"; continue; }
        step "scripts/build-mingw-tests.sh" sh scripts/build-mingw-tests.sh
    fi
    # Au plus 45 min par étape (#1378) : test-games.py bloqué sous xvfb-run
    # a tenu le conteneur de la suite 30 h sur le 302.
    step "$script" timeout -k 30 2700 sh -c "$command"
done <"$logs/steps.txt"

# Fautes matérielles en exceptions SEH et suspension de threads (#269) :
# lancés en CI par test-mingw.sh ;
# ici aussi sans MinGW, dès que clang et le runtime compilé sont là.
if ! command -v x86_64-w64-mingw32-gcc >/dev/null 2>&1 && command -v clang >/dev/null 2>&1 && test -x target/release/winlux; then
    step "scripts/test-hw-exceptions.sh" sh scripts/test-hw-exceptions.sh
    step "scripts/test-io-cancel.sh" sh scripts/test-io-cancel.sh
    step "scripts/test-thread-control.sh" sh scripts/test-thread-control.sh
fi
# DuplicateHandle et mémoire entre processus (Chromium, Electron, #236) :
# lancé en CI par test-mingw.sh ; ici aussi dès que clang est là.
if ! command -v x86_64-w64-mingw32-gcc >/dev/null 2>&1 && command -v clang >/dev/null 2>&1 && test -x target/release/winlux; then
    step "scripts/test-duplication.sh" sh scripts/test-duplication.sh
    step "scripts/test-webview2.sh" sh scripts/test-webview2.sh
fi

# Fenêtre encore connue pendant WM_DESTROY et WM_NCDESTROY (#1079, Paint.NET) :
# test unitaire ciblé, lancé aussi en mode rapide.
step "Fenêtre vivante pendant WM_DESTROY (#1079)" cargo test -q -p winlux la_fenetre_existe_encore_pendant_wm_destroy

# Diagnostic et boîte d'erreur de Paint.NET (#1112, #1113) : nom de volume
# d'un lecteur, chemin et attributs des DLL système intégrées.
step "Volume et DLL intégrées vues par Paint.NET (#1112, #1113)" cargo test -q -p winlux -- nom_de_volume_d_une_racine_de_lecteur dll_integree_a_un_chemin_et_un_fichier_visible

# Langue des applications wxWidgets (#1125) : « dossier\*.* » liste les
# dossiers sans point, locale par nom de la session, SetThread*UILanguage(s).
step "Langue des applications wxWidgets : *.* et locale de la session (#1125)" cargo test -q -p winlux -- etoile_point_etoile_liste_aussi_les_noms_sans_point locale_par_defaut_suit_la_langue_de_la_session langue_d_interface_du_thread_et_langues_preferees

# Programme Windows absent (#1133) : CreateProcess rend FALSE et
# ERROR_FILE_NOT_FOUND, sans runtime enfant qui écrit sur stderr.
step "CreateProcess d'un .exe absent (#1133)" cargo test -q -p winlux -- programme_windows_absent_echoue_sans_lancer_de_runtime

# AltGr (#1151) : Ctrl gauche + Alt droit comme sous Windows, sans quoi
# AltGr+3 (« # ») déclenche le raccourci Alt+3 de Notepad++.
step "AltGr vu comme Ctrl+Alt, caractères AZERTY tapés (#1151)" cargo test -q -p winlux -- altgr_est_ctrl_gauche_plus_alt_droit

# Sockets .NET (#1146) : port de complétion, ConnectEx, WSASend/WSARecv avec
# OVERLAPPED, vrais codes Winsock (jamais -1) par WSAGetOverlappedResult.
step "Sockets avec OVERLAPPED et ConnectEx (#1146)" cargo test -q -p winlux -- connectex_wsasend_wsarecv_terminent_par_le_port_de_completion connexion_refusee_rend_wsaeconnrefused_et_jamais_moins_un fermeture_et_cancelioex_annulent_les_receptions_en_attente wsagetlasterror_et_getlasterror_partagent_la_meme_valeur mode_sans_paquet_si_fin_immediate_pour_libuv

# Listes : clic droit, Maj+F10, renommage en place (#1139) ; 7-Zip montré
# par SetWindowPlacement (#1159) ; extensions de Notepad++ (#1152) ;
# cases à cocher des lignes (#1153) ; longue boîte de message (#1161).
step "Menu contextuel et renommage des listes, SetWindowPlacement, ImageNtHeader, boîte de message (#1139, #1159, #1152, #1153, #1161)" cargo test -q -p winlux -- longue_boite_de_message_tient_dans_l_ecran clic_droit_menu_contextuel_et_renommage_dans_une_liste cases_a_cocher_des_lignes_d_une_liste placement_de_fenetre_deplace_et_affiche en_tetes_nt_d_une_image_projetee
# Reconnaissance de gestes de l'encre (#1132) : mshwgst.dll intégrée et clé
# TPG\System Recognizers lue par WPF (Éditeur de ScreenToGif, InkCanvas).
step "Gestes de l'encre pour WPF InkCanvas (#1132)" cargo test -q -p winlux -- reconnaissance_de_gestes_disponible_sans_geste_reconnu moteur_de_gestes_declare_pour_wpf

# Glisser-déposer depuis une liste ou une arborescence (#1138, FileZilla) :
# DragDetect, LVN_BEGINDRAG, TVN_BEGINDRAGW.
step "Glisser depuis une liste ou une arborescence (#1138)" cargo test -q -p winlux -- glisser_depuis_une_liste_ou_une_arborescence perte_du_focus_garde_les_boutons_de_souris
step "Icône standard par son emplacement (#1169)" cargo test -q -p winlux -- icone_standard_par_son_emplacement
step "Registre : clé Personalize présente (#1170)" cargo test -q -p winlux -- vue_dynamique_personnalisation_presente
step "Raccourci global RegisterHotKey et WM_HOTKEY (#1168)" cargo test -q -p winlux -- raccourci_global_unique_et_wm_hotkey
step "Shell_NotifyIconGetRect (#1191)" cargo test -q -p winlux -- rectangle_de_l_icone_pour_get_rect
step "WMI : WQL, classes Win32_*, parcours COM (#1198)" cargo test -q -p winlux -- wql_selection_et_filtres wmi_classes_du_systeme wmi_par_com

# Direct3D 10 et 10.1 sur Direct3D 11 (#1090, étape 2) : conversions des
# structures propres à Direct3D 10 ; les programmes x86 et x64 d3d1032/d3d1064
# passent par scripts/test-wow32.sh.
step "Direct3D 10 sur Direct3D 11 (#1090)" cargo test -q -p winlux -- blend_descs_round_trip mip_chain_counts so_entry_has_the_d3d11_layout device_table_has_101_methods

# Masques monochromes de wxWidgets (#1121) : une copie couleur vers une
# bitmap 1 bit rend blanc le fond du DC source ; graduation des vumètres.
step "Masque monochrome tiré de la couleur de fond (#1121)" cargo test -q -p winlux -- masque_monochrome_tire_de_la_couleur_de_fond maskblt_ne_copie_que_les_pixels_du_masque

# Utilisation du MTA par jetons (#1147, Flow Launcher, CsWinRT .NET) :
# CoIncrementMTAUsage / CoDecrementMTAUsage, aussi via combase et l'API set.
step "CoIncrementMTAUsage / CoDecrementMTAUsage (#1147)" cargo test -q -p winlux -- utilisation_du_mta_par_jetons api_sets_reutilisent_leurs_veritables_exports

# Direct3D 12 : shaders DXBC traduits sur OpenGL, signature racine et
# tampons de constantes (#1177). Le rendu demande un affichage : xvfb-run.
step "Direct3D 12 : signature racine et tampons de constantes (#1177)" cargo test -q -p winlux -- root_signature_round_trip root_arguments_become_constant_buffers echantillonneurs_des_tables_et_statiques
if command -v xvfb-run >/dev/null 2>&1; then
    step "Direct3D 12 : shaders traduits sur OpenGL (#1177)" xvfb-run -a cargo test -q -p winlux -- shaders_traduits_et_constantes_racine_opengl texture_et_echantillonneur_statique_opengl
fi

# Barre de titre dessinée par l'appli (#1131) : WM_NCCALCSIZE traité sans
# DefWindowProc retire le cadre du gestionnaire (WindowChrome de WPF).
step "Cadre retiré pour une barre de titre maison (#1131)" cargo test -q -p winlux -- wm_nccalcsize_traite_par_l_appli_retire_le_cadre
step "Cadre gardé tant que la fenêtre n'a pas de barre de titre (#1211)" cargo test -q -p winlux -- cadre_garde_tant_que_la_fenetre_n_a_pas_de_barre
step "Fenêtre sans cadre agrandie et glissée (#1476, #1477)" cargo test -q -p winlux -- fenetre_sans_cadre_agrandie_et_glissee
step "Événements SetWinEventHook livrés au thread du crochet (#1498)" cargo test -q -p winlux -- crochet_win_event_livre_au_thread_qui_le_pose
step "Zone de travail sans le panneau dans GetMonitorInfo (#1267)" cargo test -q -p winlux -- zone_de_travail_sans_le_panneau
# Liste des processus pour .NET (#1162) : NtQuerySystemInformation 5 et 88,
# d'où Process.GetProcesses et le contrôle d'instance unique.
step "Liste des processus pour .NET (#1162)" cargo test -q -p winlux -- liste_des_processus_comme_la_lit_dotnet

# HTTPS des applications .NET (#1183) : normaliz.dll, IdnToAscii et
# IdnToUnicode (RFC 3490 / 3492) pour le nom d'hôte de SslStream.
step "normaliz.dll pour le HTTPS .NET (#1183)" cargo test -q -p winlux -- noms_de_domaine_pour_le_tls_de_dotnet decodage_punycode_exemples_de_la_rfc_3492

# Fenêtres visibles entre processus (#1228, processus GPU de Chromium) :
# HWND uniques, annuaire du compte, IsWindow d'une fenêtre étrangère.
step "Fenêtres d'un autre processus (#1228)" cargo test -q -p winlux -- deux_processus_n_ont_jamais_le_meme_hwnd fenetre_d_un_autre_processus_dans_l_annuaire is_window_voit_la_fenetre_d_un_autre_processus
# SMBIOS brut (#1197) : GetSystemFirmwareTable('RSMB') et
# EnumSystemFirmwareTables, lus dans les tables du noyau ou leur copie.
step "GetSystemFirmwareTable 'RSMB' (#1197)" cargo test -q -p winlux -- smbios_brut_depuis_les_tables_du_noyau
# Instructions du processeur (#1195, Photoshop exige SSE 4.2) :
# IsProcessorFeaturePresent suit CPUID pour SSSE3, SSE4.1, SSE4.2, AVX-512F.
step "IsProcessorFeaturePresent : SSSE3, SSE4.1, SSE4.2, AVX-512F (#1195)" cargo test -q -p winlux -- instructions_sse4_et_avx512_suivent_cpuid

# Stylet (#1199) : WM_POINTER* avec pression et inclinaison depuis les
# valuateurs XInput, promotion souris de Windows, wintab32 maison.
step "Stylet, WM_POINTER et wintab32 (#1199)" cargo test -q -p winlux -- stylet_en_messages_pointeur_avec_pression valuateurs_du_stylet_depuis_xinput tablette_wintab_paquets_avec_pression

# Effets Direct2D personnalisés (#1206, Paint.NET) : le contexte passé à
# Initialize répond à ID2D1EffectContext1 et ID2D1EffectContext2.
step "Contexte d'effet Direct2D en version 2 (#1206)" cargo test -q -p winlux -- initialize_obtient_le_contexte_d_effet_2 vtables_have_windows_sizes

# Vérification des certificats HTTPS de .NET (#1207) : X509Chain.Build remplit
# un magasin en mémoire par CertAddCertificateLinkToStore.
step "CertAddCertificateLinkToStore pour X509Chain (#1207)" cargo test -q -p winlux -- chemin_schannel_de_curl

# Étapes déposées dans scripts/test-all.d/ : un fichier par issue
# (« 1234-sujet.sh »), lu par « . » dans l'ordre des noms, qui appelle step ou
# skip et peut tester $quick. Deux PR n'ajoutent plus leur étape au même
# endroit de ce fichier, donc ne sont plus en conflit entre elles.
deposees=0
for depot in scripts/test-all.d/*.sh; do
    test -f "$depot" || continue
    deposees=$((deposees + 1))
    . "./$depot"
done
step "scripts/test-all.d chargé ($deposees fichier(s))" test -f scripts/test-all.d/0000-dossier-charge.sh -a "$deposees" -ge 1

# Bibliothèques de types (#1108) : CreateTypeLib2/ICreateTypeInfo2, LayOut,
# ITypeLib/ITypeInfo, RegisterTypeLib puis LoadRegTypeLib, LoadTypeLib
# (stdole2.tlb intégrée) et Invoke d'une interface double.
step "Bibliothèques de types créées, inscrites et appelées (#1108)" cargo test -q -p winlux -- bibliotheque_de_types_creee_inscrite_et_appelee

# Bibliothèques de types (#1108) : CreateTypeLib2/ICreateTypeInfo2, LayOut,
# ITypeLib/ITypeInfo, RegisterTypeLib puis LoadRegTypeLib, LoadTypeLib
# (stdole2.tlb intégrée) et Invoke d'une interface double.
step "Bibliothèques de types créées, inscrites et appelées (#1108)" cargo test -q -p winlux -- bibliotheque_de_types_creee_inscrite_et_appelee

# Accent violet Prisme par défaut (#343), pas encore dans ci.yml.
step "scripts/test-avahi-printers.py" python3 -B scripts/test-avahi-printers.py
step "scripts/test-control-status-cost.py" python3 -B scripts/test-control-status-cost.py
step "scripts/test-notices.py" python3 -B scripts/test-notices.py
step "scripts/test-native-catalogue.py (raccourcis du menu, #992)" python3 -B scripts/test-native-catalogue.py
step "scripts/test-update-signature.py" python3 -B scripts/test-update-signature.py
step "scripts/test-update-kernel-assets.py" python3 -B scripts/test-update-kernel-assets.py
step "scripts/test-update-kernel-apt-path.py" python3 -B scripts/test-update-kernel-apt-path.py
step "scripts/test-ab-update.py (mises à jour A/B)" python3 -B scripts/test-ab-update.py
step "scripts/test-machine-identity.py (identité propre à chaque machine)" python3 -B scripts/test-machine-identity.py
step "scripts/test-disk-watch.py (disque presque plein)" python3 -B scripts/test-disk-watch.py
step "scripts/test-init-no-root-shell.py (pas de shell root sans mot de passe)" python3 -B scripts/test-init-no-root-shell.py
step "scripts/test-restore-point.py (points de restauration)" python3 -B scripts/test-restore-point.py
step "scripts/test-kernel-sets.py (jeux de démarrage, #182)" python3 -B scripts/test-kernel-sets.py
step "scripts/test-recovery-auth.py (menu de secours : mot de passe administrateur)" python3 -B scripts/test-recovery-auth.py

# Applis WinForms et WPF .NET autonomes (#664–#666, #268) : télécharge une fois le runtime
# .NET 9 de Paint.NET portable (132 Mo), donc pas en mode rapide.
if test "$quick" = 0; then
    step "scripts/test-winforms-bonjour.sh" sh scripts/test-winforms-bonjour.sh
    step "scripts/test-wpf-bonjour.sh" sh scripts/test-wpf-bonjour.sh
fi

# Site web et wiki (site.yml) : rendu Chromium sauté sans Node.js ni
# Playwright, sauf WINLUX_SITE_RENDER=required.
step "scripts/test-site.py (site web)" python3 -B scripts/test-site.py --render
step "wiki : liens entre pages" python3 -B -c '
import pathlib, re, sys
pages = {p.stem for p in pathlib.Path("wiki").glob("*.md")}
bad = 0
for page in sorted(pathlib.Path("wiki").glob("*.md")):
    text = re.sub(r"`[^`]*`", "", page.read_text(encoding="utf-8"))
    for target in re.findall(r"\]\(([A-Za-z0-9_-]+)(?:#[^)]*)?\)", text):
        if target not in pages:
            print(f"{page}: lien vers une page absente : {target}")
            bad = 1
sys.exit(bad)
'

total=$((passed + failed))
echo
echo "Résultat : $passed réussis, $failed échoués sur $total, $skipped sautés."
test "$attente_totale" -gt 0 && echo "Attente de mémoire ou de processeur libres : $attente_totale s (#991)."
if test -s "$logs/memoire.tsv"; then
    echo "Pics mémoire par étape : $logs/memoire.tsv"
    # En CI le dossier disparaît avec le conteneur : la table va au journal.
    test -n "${CI:-}" && sed 's/^/  mémoire\t/' "$logs/memoire.tsv"
fi
test -z "$skips" || printf 'Sautés :%s\n' "$skips"
test -z "$failures" || printf 'Échecs :%s\n' "$failures"
test "$failed" = 0
