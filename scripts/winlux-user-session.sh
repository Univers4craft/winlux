#!/bin/sh
# Bureau natif d'un compte, lancé sous l'identité de ce compte.
#
# Deux usages :
# - le bureau principal d'un système installé : l'init démarre Xorg et les
#   services système (winlux-system-services, relais root winlux-root et
#   winlux-power), puis lance ce script par setpriv sous le compte créé à
#   l'installation (WINLUX_PRIMARY_SESSION=1) ;
# - un autre compte ouvert par le changement rapide d'utilisateur (#119) :
#   winlux-sessions démarre un serveur X par compte puis ce script.
#
# On ne démarre ici que ce qui appartient à la session de l'utilisateur, avec
# son propre bus D-Bus, son son (PipeWire), son gestionnaire de fenêtres, sa
# barre des tâches et son bureau. Ce qui touche au système passe par le
# relais root (winlux-control → winlux-root).
set -eu
export PATH="/usr/local/bin:/usr/bin:/bin:/usr/local/sbin:/usr/sbin:/sbin:$PATH:/usr/games:/usr/local/games"
uid=$(id -u)
# Demande de relevé d'état (#3126), propre au compte : /run/winlux est
# collant, seul ce compte peut écrire dans control-<uid> (créé par
# winlux-control). Les fenêtres qui lisent control.txt en continu la touchent.
control_demand="/run/winlux/control-$uid/demande"
# En root : dans /run (à root), jamais dans /run/winlux collant.
if test "$uid" = 0; then control_demand=/run/winlux-control-demande; fi
WINLUX_CONTROL_DEMAND=$control_demand
export WINLUX_CONTROL_DEMAND
# Relevé d'état du compte (#74) pour les programmes PE lancés sans
# winlux-shell-app (visionneuse, lecteur ouverts depuis un fichier).
if test "$uid" != 0; then
    WINLUX_CONTROL_STATUS_PE="Z:\\run\\winlux\\control-$uid\\control.txt"
    export WINLUX_CONTROL_STATUS_PE
fi
export XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-/run/user/$uid}
if ! mkdir -p "$XDG_RUNTIME_DIR" 2>/dev/null || ! test -w "$XDG_RUNTIME_DIR"; then
    XDG_RUNTIME_DIR=$(mktemp -d "/tmp/winlux-runtime-$uid.XXXXXX")
fi
chmod 700 "$XDG_RUNTIME_DIR"
export DBUS_SYSTEM_BUS_ADDRESS=unix:path=/run/dbus/system_bus_socket
export XDG_CURRENT_DESKTOP=XFCE XDG_SESSION_DESKTOP=winlux XDG_MENU_PREFIX=xfce-
# Liens web des programmes qui lisent $BROWSER (outils en ligne de commande,
# Python webbrowser) : le navigateur installé, comme xdg-open et les .exe.
export BROWSER="${BROWSER:-/usr/bin/winlux-browser}"
export XDG_CONFIG_DIRS=/etc/xdg
export XDG_DATA_DIRS="$HOME/.local/share/flatpak/exports/share:/var/lib/flatpak/exports/share:/usr/local/share:/usr/share"
export WINLUX_NATIVE_SHELL=1
if test -z "${LANG:-}"; then
    if test -d /usr/lib/locale/fr_FR.utf8; then export LANG=fr_FR.UTF-8; else export LANG=C.UTF-8; fi
fi
# Langue choisie dans Paramètres (#479) : enregistrée dans
# /etc/winlux/locale.conf (fr, en, es, de), elle vaut pour tout le bureau
# (xfdesktop, Thunar, applications), pas seulement pour les outils Winlux.
# Une langue système de la même langue (fr_BE, en_GB…) est gardée.
saved_lang=$(sed -n 's/^LANG=//p' /etc/winlux/locale.conf 2>/dev/null | head -n 1)
case "$saved_lang" in
    fr) wanted_locale=fr_FR ;;
    en) wanted_locale=en_US ;;
    es) wanted_locale=es_ES ;;
    de) wanted_locale=de_DE ;;
    *) wanted_locale= ;;
esac
if test -n "$wanted_locale"; then
    case "${LANG:-}" in
        "$saved_lang"_*) ;;
        *)
            if locale -a 2>/dev/null | grep -qix "$wanted_locale.utf-\{0,1\}8"; then
                export LANG="$wanted_locale.UTF-8"
            fi ;;
    esac
    # LANGUAGE choisit la langue des textes même si la locale manque ;
    # LC_ALL passerait avant tout le reste.
    export LANGUAGE="$saved_lang"
    unset LC_ALL
fi
primary=${WINLUX_PRIMARY_SESSION:-0}
logs=${WINLUX_SESSION_LOGS:-"$XDG_RUNTIME_DIR/winlux"}
# Démons Python résidents lancés depuis leur bytecode en cache (#3107) : sans
# lui, chacun garde toute la session la mémoire de sa propre compilation.
py=
if test -x /usr/lib/winlux/winlux-python; then py=/usr/lib/winlux/winlux-python; fi
mkdir -p "$logs"
# Dossier d'état partagé par nos outils (#3082) : privé au compte, créé ici
# en 0700 avant qu'un outil ne le crée en 0755 pour tous les autres.
state_dir=${XDG_STATE_HOME:-$HOME/.local/state}/winlux
(umask 077 && mkdir -p "$state_dir") 2>/dev/null
chmod 700 "$state_dir" 2>/dev/null || true
cd "$HOME" 2>/dev/null || true

pids=
bus_pid=
cleanup() {
    # Fermer la session : tout ce qu'elle a lancé s'arrête avec elle.
    for pid in $pids; do kill "$pid" 2>/dev/null || true; done
    if test -n "$bus_pid"; then kill "$bus_pid" 2>/dev/null || true; fi
}
trap cleanup EXIT
trap 'exit 0' INT TERM HUP
start() {
    # start JOURNAL COMMANDE… : en arrière-plan, arrêté avec la session.
    journal=$1; shift
    "$@" >"$logs/$journal" 2>&1 &
    pids="$pids $!"
}
wait_bus_name() {
    for attempt in $(seq 1 150); do
        if /usr/bin/gdbus call --session --dest org.freedesktop.DBus \
            --object-path /org/freedesktop/DBus --method org.freedesktop.DBus.NameHasOwner \
            --timeout 2 "$1" 2>/dev/null | grep -q true; then return 0; fi
        kill -0 "$2" 2>/dev/null || return 1
        sleep 0.2
    done
    return 1
}

# Bus de session propre au compte : ses applications ne parlent pas à celles
# d'un autre bureau.
if test -x /usr/bin/dbus-daemon; then
    bus="$XDG_RUNTIME_DIR/bus"
    rm -f "$bus"
    /usr/bin/dbus-daemon --session --fork --address="unix:path=$bus" --print-pid=1 > "$logs/bus.pid" 2>"$logs/session-bus.log"
    bus_pid=$(cat "$logs/bus.pid" 2>/dev/null || true)
    export DBUS_SESSION_BUS_ADDRESS="unix:path=$bus"
fi
# Le relais root agit sur cet écran pour les réglages d'écran et de pavé
# tactile (xrandr, xinput) : root y est autorisé, personne d'autre.
if test -x /usr/bin/xhost; then /usr/bin/xhost +si:localuser:root >/dev/null 2>&1 || true; fi

# Réglages par défaut du bureau, copiés une fois dans le dossier du compte.
if test -x /usr/bin/winlux-native-config; then /usr/bin/winlux-native-config >"$logs/native-config.log" 2>&1 || true; fi

# Gestionnaire de fenêtres lancé tout de suite : il démarre pendant le son
# et le service de fichiers, attendu seulement avant la barre des tâches.
# Openbox de Winlux, ou celui d'Ubuntu en repli (#3064).
rc="$HOME/.config/openbox/rc.xml"
wm=/usr/lib/winlux/winlux-openbox
test -x "$wm" || wm=/usr/bin/openbox
wmctrl=/usr/bin/wmctrl
if test -f "$rc"; then
    "$wm" --sm-disable --config-file "$rc" >"$logs/window-manager.log" 2>&1 &
else
    "$wm" --sm-disable >"$logs/window-manager.log" 2>&1 &
fi
wm_pid=$!
pids="$pids $wm_pid"
# Une fenêtre affichée pendant le démarrage d'openbox ne doit pas attendre un
# autre événement X (#3190) : réveils tant qu'il démarre.
if test -x /usr/bin/winlux-wm-reveil; then (/usr/bin/winlux-wm-reveil "$wm_pid" </dev/null >/dev/null 2>&1 &); fi
# Son (#115) : PipeWire du compte, un flux par programme (volume par appli).
if test -x /usr/bin/pipewire && test -x /usr/bin/wireplumber && ! pgrep -u "$uid" -x pipewire >/dev/null 2>&1; then
    start pipewire.log /usr/bin/pipewire
    # Socket de PipeWire attendu avant WirePlumber, sinon il s'arrête et le
    # compte n'a plus aucune carte son (Forgejo #191). 5 s au plus.
    waited=0
    while ! test -S "$XDG_RUNTIME_DIR/pipewire-0" && test "$waited" -lt 50; do sleep 0.1; waited=$((waited + 1)); done
    start wireplumber.log /usr/bin/wireplumber
    if test -x /usr/bin/pipewire-pulse; then start pipewire-pulse.log /usr/bin/pipewire-pulse; fi
fi
# Service de fichiers du bureau (ouverture des fichiers depuis le bureau).
# Le bureau de Winlux (#799) ouvre lui-même ses fichiers : plus de Thunar.
if ! test -x /usr/bin/winlux-desktop-shell && test -x /usr/bin/Thunar; then
    /usr/bin/Thunar --daemon >"$logs/file-manager.log" 2>&1 &
    thunar_pid=$!
    pids="$pids $thunar_pid"
    # Une ouverture demandée par le bureau avant que Thunar ait pris son nom
    # attend simplement sur le bus : le bureau ne l'attend donc pas. Seuls
    # les tests automatiques, qui cliquent dès la première seconde, attendent
    # sa réponse complète (Ping).
    thunar_ready() {
        wait_bus_name org.xfce.FileManager "$thunar_pid" && \
            /usr/bin/gdbus call --session --dest org.xfce.FileManager \
                --object-path /org/xfce/FileManager --method org.freedesktop.DBus.Peer.Ping \
                --timeout 90 >>"$logs/file-manager.log" 2>&1
    }
    if grep -qw 'winlux.native-smoke=1' /proc/cmdline 2>/dev/null; then
        thunar_ready || true
    else
        (thunar_ready </dev/null >/dev/null 2>&1 &)
    fi
fi
# Raccourcis du Bureau approuvés en arrière-plan : seule leur ouverture en
# dépend, pas l'affichage du bureau.
if test -x /usr/bin/winlux-trust-shortcuts; then (/usr/bin/winlux-trust-shortcuts </dev/null >"$logs/trust-shortcuts.log" 2>&1 &); fi
# Réglages XSETTINGS (thème, icônes, polices, échelle) du compte, servis
# par xsettingsd ; répétition des touches et touches d'accessibilité.
if test -x /usr/bin/winlux-xsettings; then
    /usr/bin/winlux-xsettings apply >/dev/null 2>&1 || true
    /usr/bin/winlux-xsettings keys >/dev/null 2>&1 || true
    if test -x /usr/bin/xsettingsd; then
        start xsettings.log /usr/bin/xsettingsd -c "${XDG_CONFIG_HOME:-$HOME/.config}/winlux/xsettingsd.conf"
    fi
fi
# Thème d'icônes Winlux par défaut, sans écraser un choix de l'utilisateur :
# Winlux-Sombre en mode sombre (le défaut), Winlux en mode clair. Un compte
# resté sur l'un des deux suit le mode de Personnalisation, sinon celui du
# système (THEME= de /etc/winlux/preferences.conf).
# Le défaut XFCE (elementary-xfce-dark) n'est pas livré : un thème configuré
# mais absent laissait les silhouettes noires d'Adwaita.
icon_theme=$(/usr/bin/winlux-xsettings get /Net/IconThemeName 2>/dev/null || true)
icon_wanted=Winlux-Sombre
if test -f "$HOME/.config/winlux/appearance.json"; then
    if grep -q '"theme": *"light"' "$HOME/.config/winlux/appearance.json" 2>/dev/null; then icon_wanted=Winlux; fi
elif grep -qx 'THEME=light' /etc/winlux/preferences.conf 2>/dev/null; then
    icon_wanted=Winlux
fi
test -d "/usr/share/icons/$icon_wanted" || icon_wanted=Winlux
case "$icon_theme" in Winlux|Winlux-Sombre|'') icon_reset=1 ;; *) icon_reset=0; test -d "/usr/share/icons/$icon_theme" || icon_reset=1 ;; esac
if test -d "/usr/share/icons/$icon_wanted" && test -x /usr/bin/winlux-xsettings && test "$icon_reset" = 1 && test "$icon_theme" != "$icon_wanted"; then
    /usr/bin/winlux-xsettings set /Net/IconThemeName string "$icon_wanted" || true
fi
# Thème GTK : le défaut d'XFCE (Greybird) n'est pas livré et GTK retombait
# sur Adwaita clair, même en thème sombre (Boutique, Jeux, éditeur…). Un thème
# absent est remplacé par Adwaita.
gtk_theme=$(/usr/bin/winlux-xsettings get /Net/ThemeName 2>/dev/null || true)
# Thème absent (défaut XFCE Greybird, « Adwaita-dark » d'anciennes versions) :
# le thème Winlux du compte est créé d'après Personnalisation (clair ou
# sombre), sinon Adwaita. Une installation neuve restait claire en mode sombre.
case "$gtk_theme" in Adwaita|HighContrast|HighContrastInverse) ;; *)
    # Thèmes du compte (Winlux-dark-1… écrits par Personnalisation) compris.
    if test -z "$gtk_theme" || ! { test -d "/usr/share/themes/$gtk_theme/gtk-3.0" || test -d "$HOME/.local/share/themes/$gtk_theme/gtk-3.0" || test -d "$HOME/.themes/$gtk_theme/gtk-3.0"; }; then
        mode=dark
        if grep -qx 'THEME=light' /etc/winlux/preferences.conf 2>/dev/null; then mode=light; fi
        if ! { test -x /usr/bin/winlux-personalize && WINLUX_PERSONALIZE_NO_SYSTEM=1 /usr/bin/winlux-personalize theme "$mode" >/dev/null 2>&1; }; then
            /usr/bin/winlux-xsettings set /Net/ThemeName string Adwaita 2>/dev/null || true
        fi
    fi ;;
esac
# Le gestionnaire doit répondre avant la barre des tâches. Mort, ou vivant
# mais muet après 15 s : la session s'arrête en le disant, avec son journal,
# au lieu de s'ouvrir sans gestionnaire de fenêtres (#3401). L'attente reste
# sous les 20 s au-delà desquels l'init ne compte plus un échec de session
# comme rapide (build-live-iso.sh) : trois échecs mènent à son écran de
# secours (voir #3148) au lieu d'une relance sans fin.
attendre_gestionnaire() {
    attente=${WINLUX_WM_WAIT_TENTHS:-150}
    essai=0
    while test "$essai" -lt "$attente"; do
        "$wmctrl" -m >/dev/null 2>&1 && return 0
        if ! kill -0 "$wm_pid" 2>/dev/null; then
            echo "winlux-user-session : le gestionnaire de fenêtres $wm s'est arrêté au démarrage" >&2
            cat "$logs/window-manager.log" >&2 2>/dev/null || true
            return 1
        fi
        sleep 0.1
        essai=$((essai + 1))
    done
    echo "winlux-user-session : le gestionnaire de fenêtres $wm (pid $wm_pid) est vivant mais n'a pas répondu à « wmctrl -m » en $((attente / 10)) s" >&2
    cat "$logs/window-manager.log" >&2 2>/dev/null || true
    kill "$wm_pid" 2>/dev/null || true
    return 1
}
attendre_gestionnaire || exit 1
# Sans connexion automatique, la session s'ouvre verrouillée : le mot de passe
# du compte est demandé avant d'afficher le bureau.
if test "${WINLUX_LOCK_AT_START:-0}" = 1 && test -x /usr/bin/winlux-lock; then
    (setsid /usr/bin/winlux-lock now >"$logs/lock-start.log" 2>&1 &)
fi
# Fond d'écran par écran, fixé avant la barre des tâches : l'identité Winlux, sinon le fond de l'image.
# « Winlux Aurore » (#596) dans la définition la plus proche de chaque écran.
aurora_wallpaper() {
    base=/usr/share/winlux/wallpapers/winlux-prisme-aurore
    picked=$base.png
    if test "${1:-0}" -ge 1800 && test -f "$base-3840x2160.png"; then picked=$base-3840x2160.png
    elif test "${1:-0}" -ge 1260 && test -f "$base-2560x1440.png"; then picked=$base-2560x1440.png; fi
    test -f "$picked" || picked=/usr/share/winlux/wallpapers/winlux-prisme-nuit.png
    test -f "$picked" || picked=/usr/share/winlux/wallpaper.bmp
    echo "$picked"
}
if test -x /usr/bin/xfconf-query && test -x /usr/bin/xrandr; then
    /usr/bin/xrandr --query | awk '$2 == "connected" {h = 0; for (i = 3; i <= NF; i++) if (match($i, /^[0-9]+x[0-9]+\+/)) {split($i, d, /[x+]/); h = d[2]; break}; print $1, h}' |
    while read -r output height; do
        default_wallpaper=$(aurora_wallpaper "$height")
        property="/backdrop/screen0/monitor$output/workspace0/last-image"
        if ! /usr/bin/xfconf-query -c xfce4-desktop -p "$property" >/dev/null 2>&1; then
            /usr/bin/xfconf-query -c xfce4-desktop -p "$property" -n -t string -s "$default_wallpaper" || true
            /usr/bin/xfconf-query -c xfce4-desktop -p "/backdrop/screen0/monitor$output/workspace0/image-style" -n -t int -s 5 || true
        fi
    done
fi
# Bureau de Windows 11 : la Corbeille seule (#30). Les autres icônes
# d'xfdesktop s'activent dans Paramètres ; un choix existant est gardé.
if test -x /usr/bin/xfconf-query; then
    for icon in trash:true filesystem:false home:false removable:false; do
        property="/desktop-icons/file-icons/show-${icon%%:*}"
        /usr/bin/xfconf-query -c xfce4-desktop -p "$property" >/dev/null 2>&1 ||
            /usr/bin/xfconf-query -c xfce4-desktop -p "$property" -n -t bool -s "${icon#*:}" || true
    done
fi
# Compositeur facultatif : sans lui, un déplacement laisse des traînées.
# Relancé s'il s'arrête (#502) : picom peut s'arrêter sur une assertion
# pendant sa remise à zéro, et la session restait sans ombres ni coins, avec
# des bandes noires (#68). Trois arrêts de suite après moins de 30 s : on le
# laisse arrêté. Son numéro courant est dans compositor.pid (remise à zéro).
compositor() {
    picom_pid=
    trap 'test -z "$picom_pid" || kill "$picom_pid" 2>/dev/null; exit 0' INT TERM HUP
    quick=0
    while :; do
        born=$(date +%s)
        /usr/bin/picom --config "$HOME/.config/picom/picom.conf" &
        picom_pid=$!
        printf '%s\n' "$picom_pid" >"$logs/compositor.pid"
        if wait "$picom_pid"; then break; fi
        echo "winlux-user-session : compositeur arrêté, relance" >&2
        if test $(($(date +%s) - born)) -lt 30; then quick=$((quick + 1)); else quick=0; fi
        test "$quick" -lt 3 || break
        sleep 1
    done
}
if test -x /usr/bin/picom && test "${WINLUX_COMPOSITOR:-1}" != 0 && test -f "$HOME/.config/picom/picom.conf"; then
    start compositor.log compositor
    compositor_pid=$!
    # Coins carrés des fenêtres agrandies : l'état est recopié sur le cadre
    # openbox, seul lu par les règles de picom (#582).
    if test -x /usr/bin/winlux-maximized-watch; then start maximized-watch.log $py /usr/bin/winlux-maximized-watch; fi
fi
# Icône du clavier tactile (tablette sans clavier) écrite AVANT le lancement
# de la barre : un xfce4-panel déjà lancé ne chargeait pas le greffon ajouté
# ensuite, et une tablette restait sans aucun moyen de taper.
if test -x /usr/bin/winlux-osk; then WINLUX_OSK_NO_RESTART=1 /usr/bin/winlux-osk panel >"$logs/osk-panel.log" 2>&1 || true; fi
# Tablettes et convertibles : l'écran suit l'accéléromètre (s'arrête aussitôt
# sans accéléromètre ou sur un PC qui n'est pas une tablette).
if test -x /usr/bin/winlux-rotation; then start rotation.log /usr/bin/winlux-rotation watch; fi
# xfce4-panel, sur une image qui n'a pas encore la barre de Winlux :
# relancé s'il s'arrête (#244) : manque de mémoire,
# greffon planté. « xfce4-panel -r » (winlux-control) remplace le panneau par
# un autre qui n'est pas notre enfant : tant qu'il vit, on le surveille au
# lieu d'en lancer un second. Un arrêt normal sans autre panneau (quitter)
# n'est pas relancé ; trois arrêts de suite après moins de 30 s : abandon.
taskbar() {
    panel_pid=
    trap 'test -z "$panel_pid" || kill "$panel_pid" 2>/dev/null; exit 0' INT TERM HUP
    quick=0
    uid=$(id -u)
    while :; do
        if pgrep -u "$uid" -x xfce4-panel >/dev/null 2>&1; then
            sleep 5
            continue
        fi
        born=$(date +%s)
        /usr/bin/xfce4-panel --disable-wm-check &
        panel_pid=$!
        if wait "$panel_pid"; then
            panel_pid=
            pgrep -u "$uid" -x xfce4-panel >/dev/null 2>&1 || break
            continue
        fi
        panel_pid=
        echo "winlux-user-session : barre des tâches arrêtée, relance" >&2
        if test $(($(date +%s) - born)) -lt 30; then quick=$((quick + 1)); else quick=0; fi
        test "$quick" -lt 3 || break
        sleep 2
    done
}
# Barre des tâches de Winlux (#799), relancée si elle s'arrête ; xfce4-panel
# seulement sur une image qui n'a pas encore la barre maison.
if test -x /usr/bin/winlux-taskbar; then
    start panel.log /usr/bin/winlux-taskbar --keep
elif test -x /usr/bin/xfce4-panel; then
    start panel.log taskbar
fi
# Menu Démarrer construit caché quelques secondes après la barre, comme dans
# la session native : le premier appui sur Windows ne démarre plus Python et
# GTK à froid. Seule la session native le préchargeait (#2996).
if test -x /usr/lib/winlux/winlux-start-menu; then
    start start-menu.log /bin/sh -c 'sleep 3; exec /usr/lib/winlux/winlux-start-menu --preload'
fi
# Clavier ou souris USB branché pendant la session : disposition (AZERTY…)
# et réglages réappliqués, sinon un clavier branché à chaud tape en QWERTY.
if test -x /usr/bin/winlux-input-watch; then
    start input-watch.log /usr/bin/winlux-input-watch
fi
if test -x /usr/bin/winlux-notifications; then
    start notifications.log $py /usr/bin/winlux-notifications
fi
# Préférences de l'utilisateur : alignement de la barre, souris, processeur,
# restaurées en arrière-plan pendant que le bureau s'affiche.
# Alignement de la barre : dans CHAQUE session, y compris celle d'un compte
# ouvert par « Changer d'utilisateur ». Sans cela, ce compte gardait la copie
# figée de xfce4-panel.xml (séparateur 3 étiré, contrepoids 13 au bout) : le
# bouton Démarrer tombait vers x≈838, ni à gauche ni au milieu.
if test "$primary" != 1 && test -x /usr/bin/winlux-control; then (
    export WINLUX_CONTROL_NO_STATUS=1
    # Alignement propre au compte (#32), à défaut celui du système.
    alignment=$(sed -n 's/^ALIGN=//p' "${XDG_CONFIG_HOME:-$HOME/.config}/winlux/taskbar.conf" 2>/dev/null | head -n 1)
    case "$alignment" in left|center) ;; *) alignment=$(sed -n 's/^TASKBAR_ALIGN=//p' /etc/winlux/preferences.conf 2>/dev/null || true) ;; esac
    export WINLUX_ALIGN_RESTORE=1
    case "$alignment" in left|center) /usr/bin/winlux-control "align-$alignment" ;; esac
    ) </dev/null >"$logs/session-settings.log" 2>&1 &
fi
if test "$primary" = 1 && test -x /usr/bin/winlux-control; then (
    # L'état est publié par la boucle de la session : pas de sondes ici.
    export WINLUX_CONTROL_NO_STATUS=1
    # Alignement propre au compte (#32), à défaut celui du système.
    alignment=$(sed -n 's/^ALIGN=//p' "${XDG_CONFIG_HOME:-$HOME/.config}/winlux/taskbar.conf" 2>/dev/null | head -n 1)
    case "$alignment" in left|center) ;; *) alignment=$(sed -n 's/^TASKBAR_ALIGN=//p' /etc/winlux/preferences.conf 2>/dev/null || true) ;; esac
    export WINLUX_ALIGN_RESTORE=1
    case "$alignment" in left|center) /usr/bin/winlux-control "align-$alignment" >/dev/null 2>&1 || true ;; esac
    speed=$(sed -n 's/^MOUSE_SPEED=//p' /etc/winlux/input.conf 2>/dev/null || true)
    case "$speed" in
        25) /usr/bin/winlux-control mouse-slow >/dev/null 2>&1 || true ;;
        50) /usr/bin/winlux-control mouse-normal >/dev/null 2>&1 || true ;;
        75) /usr/bin/winlux-control mouse-fast >/dev/null 2>&1 || true ;;
    esac
    if test -s /etc/winlux/cpu.conf; then /usr/bin/winlux-control cpu-restore >/dev/null 2>&1 || true; fi
    ) </dev/null >"$logs/session-settings.log" 2>&1 &
fi
# Bienvenue : à la première ouverture de CHAQUE compte, y compris un compte
# ouvert par « Changer d'utilisateur » (#875) ; l'état est propre au compte.
if test ! -f "$HOME/.config/winlux/welcome-complete" && test "${WINLUX_NO_WELCOME:-0}" != 1 && test -x /usr/bin/winlux-welcome; then
    # Bienvenue s'ouvre une fois le bureau dessiné : ouverte avant, sa
    # fenêtre restait parfois noire (cadre vide au centre de l'écran).
    (
        for attempt in $(seq 1 100); do
            /usr/bin/xdotool search --onlyvisible --classname '^(xfdesktop|winlux-desktop)$' >/dev/null 2>&1 && break
            sleep 0.2
        done
        exec /usr/bin/winlux-welcome
    ) </dev/null >"$logs/welcome.log" 2>&1 &
fi
# Bureau visible : xdotool trouve la fenêtre du bureau (20 s au plus).
wait_desktop() {
    for attempt in $(seq 1 100); do
        /usr/bin/xdotool search --onlyvisible --classname '^(xfdesktop|winlux-desktop)$' >/dev/null 2>&1 && return 0
        sleep 0.2
    done
    return 0
}
# Démarrage décalé : ce qui n'est pas le bureau lui-même (agents de la zone
# de notification, presse-papiers, lecteurs réseau, programmes au démarrage,
# économiseur et verrouillage, catalogue, relevé d'état, suivi des écrans)
# attend que le bureau soit affiché, pour ne pas lui disputer le processeur.
# Ce sous-shell suit ses propres processus et les arrête avec la session.
(
    pids=
    bus_pid=
    trap cleanup EXIT
    trap 'exit 0' INT TERM HUP
    if test -x /usr/bin/xdotool; then wait_desktop; fi
    has_bluetooth=false
    if test "$(cat /run/winlux/hw/has-bluetooth 2>/dev/null)" = 1; then has_bluetooth=true
    elif test -d /sys/class/bluetooth && test -n "$(ls -A /sys/class/bluetooth/ 2>/dev/null)"; then has_bluetooth=true; fi
    if "$has_bluetooth" && test -x /usr/bin/blueman-applet; then start bluetooth-agent.log /usr/bin/blueman-applet; fi
    # Presse-papiers commun : copier dans un .exe, coller dans une appli Linux.
    if test -x /usr/bin/winlux; then start clipboard-bridge.log /usr/bin/winlux --clipboard-bridge; fi
    # Historique du presse-papiers (Windows + V).
    if test -x /usr/bin/winlux-clipboard; then start clipboard-history.log $py /usr/bin/winlux-clipboard daemon; fi
    # Lecteurs réseau : reconnexion au démarrage et surveillance hors ligne.
    if test -x /usr/bin/winlux-drives; then start netdrives.log /usr/bin/winlux-drives watch; fi
    if test -x /usr/bin/nm-applet; then start network-agent.log /usr/bin/nm-applet --indicator; fi
    # Téléphone connecté : seulement si un téléphone est associé à ce compte.
    if test -x /usr/bin/winlux-phone; then start phone.log /usr/bin/winlux-phone serve --if-paired; fi
    # Trousseau de secrets (libsecret) et programmes « au démarrage » (#1488).
    # Sans PAM de connexion, le trousseau « login » est ouvert ici pour un
    # compte sans mot de passe, et par l'écran de verrouillage avec le mot de
    # passe sinon. Une session ouverte verrouillée lance ses programmes après
    # la connexion : avant, ils demandaient en boucle de créer un trousseau.
    (
        lock_state=$(/usr/bin/winlux-lock status 2>/dev/null || true)
        case "$lock_state" in
            *lock_password=0*)
                if test -x /usr/bin/winlux-keyring; then printf '' | /usr/bin/winlux-keyring unlock >"$logs/keyring.log" 2>&1 || true; fi ;;
            *lock_password=1*)
                if test "${WINLUX_LOCK_AT_START:-0}" = 1; then
                    seen=0
                    for attempt in $(seq 1 7200); do
                        case "$(/usr/bin/winlux-lock status 2>/dev/null)" in
                            *lock_active=1*) seen=1 ;;
                            *) if test "$seen" = 1 || test "$attempt" -ge 20; then break; fi ;;
                        esac
                        sleep 0.5
                    done
                fi ;;
        esac
        if test -x /usr/bin/winlux-session-startup; then /usr/bin/winlux-session-startup </dev/null >"$logs/startup-apps.log" 2>&1; fi &
        # Logiciels demandés depuis Bienvenue et interrompus par la fin de session.
        if command -v winlux-store >/dev/null 2>&1; then
            winlux-store starter --resume >"$logs/starter.log" 2>&1 &
        fi
    ) </dev/null >/dev/null 2>&1 &
    if test -x /usr/bin/xscreensaver; then
        if test "$(cat /run/winlux/hw/gpu-count 2>/dev/null || echo 0)" -gt 0; then
            start screensaver.log /usr/bin/xscreensaver -no-splash
        else
            start screensaver.log env LIBGL_ALWAYS_SOFTWARE=1 /usr/bin/xscreensaver -no-splash
        fi
    fi
    # Horloge : alarmes, minuteurs et fin des sessions de concentration, même fenêtre fermée.
    if test -x /usr/bin/winlux-alarms; then start alarms.log $py /usr/bin/winlux-alarms daemon; fi
    # Éclairage nocturne : planning et couleurs de l'écran (rien sans rampe gamma).
    if test -x /usr/bin/winlux-ambiance; then start ambiance.log $py /usr/bin/winlux-ambiance daemon; fi
    # Ancrage à la souris : bords, coins, barre des dispositions, survol d'Agrandir (#460).
    if test -x /usr/bin/winlux-snap; then start snap-watch.log $py /usr/bin/winlux-snap watch; fi
    # Écran gardé allumé pendant l'installation d'une mise à jour, même automatique (#634).
    if test -x /usr/bin/winlux-screensaver-inhibit; then start update-screen.log $py /usr/bin/winlux-screensaver-inhibit watch-updates; fi
    # Touche Windows seule : ouvre ou ferme Démarrer, sans gêner Windows+Gauche (#605).
    if test -x /usr/bin/winlux-super-key; then start super-key.log $py /usr/bin/winlux-super-key; fi
    # Verrouillage après inactivité et au retour de veille.
    if test -x /usr/bin/winlux-lock; then start lock.log $py /usr/bin/winlux-lock daemon; fi
    # Catalogue des applications (raccourcis .lnk, programmes installés) et
    # relevé d'état en basse priorité : ils ne passent jamais devant le bureau.
    status_nice=
    if test -x /usr/bin/nice; then status_nice='/usr/bin/nice -n 10'; fi
    # Catalogue résident : refait seulement quand un raccourci, le registre ou
    # un navigateur change, au lieu de relancer Python toutes les 5 s (#214).
    $status_nice $py /usr/bin/winlux-applications watch </dev/null >>"$logs/catalogue.log" 2>&1 &
    pids="$pids $!"
    (
        while :; do
            # Choix du navigateur demandé par ce compte (#2243), principal ou non.
            if test -O "/run/winlux/browser-chooser-$uid"; then
                rm -f "/run/winlux/browser-chooser-$uid"
                /usr/bin/winlux-shell-app settings 11 >"$logs/browser-settings.log" 2>&1 &
            fi
            # Lien demandé sans navigateur : ouvert dès qu'un navigateur est installé.
            if test -f "/run/winlux/browser-pending-$uid"; then /usr/bin/winlux-browser --pending >/dev/null 2>&1 & fi
            # Mise à jour disponible ou redémarrage requis (#881) : une notification
            # par avis du moteur ; Python ne démarre que si l'avis a changé.
            if test -f /run/winlux/update-notice && test -x /usr/bin/winlux-update-page &&
                test /run/winlux/update-notice -nt "$HOME/.local/state/winlux/update-notice-seen"; then
                /usr/bin/winlux-update-page notify >>"$logs/update-notice.log" 2>&1 &
            fi
            # Disque presque plein (seuil de winlux-report) : une minute sur
            # douze tours ; Python ne démarre que si df voit un disque sous le
            # seuil ou qu'un avis est noté.
            disk_tick=$(( ${disk_tick:-0} % 12 + 1 ))
            if test "$disk_tick" = 1 && test -x /usr/bin/winlux-disk-watch &&
                { test -s "${XDG_RUNTIME_DIR:-/tmp/winlux-$uid}/winlux-disk-low" ||
                  df -Pk / "$HOME" 2>/dev/null | awk 'NR > 1 && ($4 < 2097152 || $4 * 20 < $2) { low = 1 } END { exit !low }'; }; then
                /usr/bin/winlux-disk-watch check >>"$logs/disk-watch.log" 2>&1 &
            fi
            sleep 5
        done
    ) </dev/null >/dev/null 2>&1 &
    pids="$pids $!"
    # État publié pour les Paramètres (#3126) : un relevé à l'ouverture
    # de session, puis seulement quand une fenêtre qui le lit le demande
    # en touchant $WINLUX_CONTROL_DEMAND (Paramètres ouverts, bureau PE).
    # Bureau immobile : aucun programme lancé hormis le sleep, et plus de
    # « xrandr --query » qui resondait les écrans toutes les 3 s. Les
    # actions de winlux-control refont leur propre relevé complet.
    # Chaque session publie le sien (#74), celle d'un compte ouvert par
    # « Changer d'utilisateur » comprise : seul le premier compte en
    # publiait un, que les fenêtres du second lisaient.
    (
        served="$control_demand-servie"
        WINLUX_CONTROL_PERIODIC=1 $status_nice /usr/bin/winlux-control status >/dev/null 2>&1 || true
        # Dossier du compte (créé par winlux-control) : jamais celui d'un autre.
        if test "$uid" = 0 || test -O "${control_demand%/*}"; then : >"$served" 2>/dev/null || true; fi
        while :; do
            sleep 3
            test "$control_demand" -nt "$served" || continue
            test "$uid" = 0 || test -O "${control_demand%/*}" || continue
            : >"$served" 2>/dev/null || true
            WINLUX_CONTROL_PERIODIC=1 $status_nice /usr/bin/winlux-control status >/dev/null 2>&1 || true
        done
    ) </dev/null >/dev/null 2>&1 &
    pids="$pids $!"
    if test "$primary" = 1; then
        # Écrans : branchement à chaud, capot et taille de la fenêtre VM.
        if test -x /usr/bin/winlux-display; then
            (
                while :; do
                    /usr/bin/winlux-display watch 2>>"$logs/display.log" || true
                    sleep 1
                done
            ) </dev/null >/dev/null 2>&1 &
            pids="$pids $!"
        fi
    fi

    wait
) </dev/null >/dev/null 2>&1 &
pids="$pids $!"

# Échelle des applications GTK (#29), comme XFCE : facteur entier pour GTK
# (200 % en 4K), le reste par la densité des polices (150 % → 144 ppp).
# Un réglage fait à la main dans xsettings est gardé.
gtk_scale() {
    test -x /usr/bin/winlux-xsettings || return 0
    marker="$HOME/.local/share/winlux/gtk-scale"
    case "$1" in 1|1.25|1.5|1.75|2|2.5|3) ;; *) return 0 ;; esac
    factor=$(awk -v s="$1" 'BEGIN { print (s >= 2) ? 2 : 1 }')
    dpi=$(awk -v s="$1" -v f="$factor" 'BEGIN { printf "%d", 96 * s / f + 0.5 }')
    current=$(/usr/bin/winlux-xsettings get /Xft/DPI 2>/dev/null || true)
    previous=$(cat "$marker" 2>/dev/null || true)
    # Réglage manuel : une valeur différente de celle que nous avons posée.
    # Sans marqueur, 96 est la valeur par défaut de xsettings, pas un choix (#3437).
    if test -n "$current" && test "$current" != "${previous#*:}" &&
        { test -n "$previous" || test "$current" != 96; }; then return 0; fi
    test "$previous" = "$factor:$dpi" && test "$current" = "$dpi" && return 0
    for setting in "/Gdk/WindowScalingFactor:$factor" "/Xft/DPI:$dpi"; do
        /usr/bin/winlux-xsettings set "${setting%:*}" int "${setting##*:}" || true
    done
    mkdir -p "${marker%/*}" && printf '%s:%s\n' "$factor" "$dpi" >"$marker"
}
# Le bureau (fond d'écran, icônes) est relancé s'il s'arrête ; la session
# vit tant que son gestionnaire de fenêtres vit.
while kill -0 "$wm_pid" 2>/dev/null; do
    if test "$primary" = 1; then
        keyboard_layout=$(sed -n 's/^XKB_LAYOUT=//p' /etc/winlux/input.conf 2>/dev/null || true)
        # Clavier et pavé tactile appliqués pendant que le bureau se dessine.
        (
            case "$keyboard_layout" in fr|us|de|es|gb|it|pt|be|br|ch|ca) /usr/bin/setxkbmap "$keyboard_layout" 2>/dev/null || true ;; esac
            if test -x /usr/bin/winlux-touchpad; then /usr/bin/winlux-touchpad apply 2>/dev/null || true; fi
            # Souris : précision, défilement, gaucher, double-clic, couleur, traînée.
            if test -x /usr/bin/winlux-mouse; then /usr/bin/winlux-mouse apply 2>/dev/null || true; fi
        ) </dev/null >/dev/null 2>&1 &
        ui_scale=$(/usr/bin/winlux-display session-scale 2>/dev/null || true)
        case "$ui_scale" in 1|1.25|1.5|1.75|2|2.5|3) ;; *) ui_scale=1 ;; esac
        WINLUX_THEME=$(sed -n 's/^THEME=//p' /etc/winlux/preferences.conf 2>/dev/null || true)
        export WINLUX_UI_SCALE="$ui_scale" WINLUX_THEME
        gtk_scale "$ui_scale"
    fi
    # Bureau de Winlux (#799) ; xfdesktop sur une image qui ne l'a pas.
    desktop=
    if test -x /usr/bin/winlux-desktop-shell; then desktop=/usr/bin/winlux-desktop-shell
    elif test -x /usr/bin/xfdesktop; then desktop="/usr/bin/xfdesktop --disable-wm-check"; fi
    if test -n "$desktop"; then
        $desktop >>"$logs/desktop.log" 2>&1 &
        desktop_pid=$!
        echo "WINLUX_DESKTOP_READY pid=$desktop_pid user=$(id -un)"
        # picom garde des fenêtres noires quand le fond du bureau change sous
        # lui : remise à zéro (SIGUSR1) une fois la fenêtre du bureau là.
        if test -n "${compositor_pid:-}" && test -x /usr/bin/wmctrl; then
            (
                for attempt in $(seq 1 240); do
                    /usr/bin/wmctrl -l -x 2>/dev/null | grep -Eq ' (xfdesktop\.Xfdesktop|winlux-desktop\.Winlux-desktop) ' && break
                    kill -0 "$desktop_pid" 2>/dev/null || exit 0
                    sleep 0.5
                done
                sleep 1
                picom_now=$(cat "$logs/compositor.pid" 2>/dev/null || true)
                test -z "$picom_now" || kill -USR1 "$picom_now" 2>/dev/null || true
                # Fond Aurore animé (#3079), seulement s'il est activé dans Paramètres.
                if test -x /usr/bin/winlux-fond-anime; then /usr/bin/winlux-fond-anime ensure; fi
            ) </dev/null >/dev/null 2>&1 &
        fi
        # Attente sans « sleep 1 » à chaque seconde (#3297) : avec un piège
        # sur SIGCHLD, « wait » rend la main dès qu'un enfant se termine, le
        # bureau ou le gestionnaire de fenêtres (POSIX, wait : un signal piégé
        # interrompt l'attente). Un enfant qui finirait entre le test et le
        # wait est rattrapé par un réveil toutes les 10 s (un sleep, pas dix).
        # Un enfant qui finit tue le réveil : le wait du réveil rend la main
        # aussitôt, même si le signal arrive juste avant le wait (#1009).
        ticker=
        trap 'kill "$ticker" 2>/dev/null || true' CHLD
        # Enfant parti hors du wait : le shell ne l'a pas encore récolté, il
        # reste zombie et kill -0 réussit ; le wait suivant le récoltait sans
        # rendre la main, jusqu'au réveil de 10 s (#484). L'état est lu dans
        # /proc, sans lancer de programme.
        vivant() {
            test -n "$1" || return 1
            read -r etat 2>/dev/null <"/proc/$1/stat" || return 1
            etat=${etat##*") "}
            case ${etat%% *} in Z|X) return 1 ;; esac
        }
        while vivant "$desktop_pid" && vivant "$wm_pid"; do
            if ! vivant "$ticker"; then
                sleep 10 &
                ticker=$!
                # Fin arrivée entre le lancement du réveil et ticker=$! : le
                # piège a visé l'ancien réveil, on revérifie (#1009).
                vivant "$desktop_pid" && vivant "$wm_pid" || kill "$ticker" 2>/dev/null || true
            fi
            # Interrompu par SIGCHLD, wait rend 128+17 : sous set -e, la
            # session entière s'arrêtait dès qu'un de ses enfants finissait (#864).
            wait "$ticker" 2>/dev/null || true
        done
        trap - CHLD
        kill "$ticker" 2>/dev/null || true
        kill "$desktop_pid" 2>/dev/null || true
        wait "$desktop_pid" 2>/dev/null || true
    else
        wait "$wm_pid" 2>/dev/null || true
    fi
    sleep 1
done
