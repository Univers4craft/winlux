#!/bin/sh
# winlux-sessions : sessions simultanées et changement rapide d'utilisateur.
#
# Chaque utilisateur connecté garde son propre bureau Winlux sur son propre
# serveur X et son propre terminal virtuel : changer d'utilisateur ne ferme
# rien, on bascule seulement de terminal (comme le « Changer d'utilisateur »
# de Windows). Le registre vit dans /run/winlux/sessions/<compte>.
#
# Usage :
#   winlux-sessions register COMPTE     (appelé par le bureau après connexion)
#   winlux-sessions unregister COMPTE
#   winlux-sessions switch COMPTE       (active la session, la crée au besoin)
#   winlux-sessions switch-locked COMPTE (même chose, session verrouillée : le
#                                        compte s'authentifie sur son écran)
#   winlux-sessions logoff COMPTE       (ferme la session de ce compte)
#   winlux-sessions list                (écrit /run/winlux/sessions.txt)
#   winlux-sessions display COMPTE      (affiche l'écran X de la session)
set -eu
root=${WINLUX_CONTROL_ROOT:-}
run="$root/run/winlux"
registry="$run/sessions"
xsock=${WINLUX_X11_SOCKETS:-/tmp/.X11-unix}
mkdir -p "$registry"

fail() { printf 'winlux-sessions : %s\n' "$*" >&2; exit 1; }
have() { command -v "$1" >/dev/null 2>&1; }
get() { test -r "$1" && sed -n "s/^$2=//p" "$1" | head -n 1 || true; }

check_user() {
    case "$1" in ''|*[!A-Za-z0-9._-]*|.*) fail "nom d'utilisateur invalide : $1" ;; esac
    # Seuls les comptes de l'écran de connexion Winlux ont un bureau.
    users="$root/etc/winlux/users.conf"
    if test -r "$users" && ! cut -d: -f1 "$users" | grep -qxF "$1"; then fail "compte inconnu : $1"; fi
}
current_vt() {
    if test -n "${WINLUX_TEST_VT:-}"; then printf '%s\n' "$WINLUX_TEST_VT"; return; fi
    if have fgconsole; then fgconsole 2>/dev/null && return; fi
    cat /sys/class/tty/tty0/active 2>/dev/null | sed 's/^tty//' || true
}
activate_vt() {
    test -n "$1" || return 0
    if test -n "${WINLUX_TEST_LOG:-}"; then printf 'chvt %s\n' "$1" >> "$WINLUX_TEST_LOG"; return 0; fi
    have chvt || fail "chvt indisponible : impossible de changer de terminal"
    chvt "$1"
}
alive() {
    # Une session vit tant que son écran X répond et que son bureau tourne.
    f="$registry/$1"
    test -f "$f" || return 1
    display=$(get "$f" display)
    test -S "$xsock/X${display#:}" || return 1
    pid=$(get "$f" pid)
    test -z "$pid" || kill -0 "$pid" 2>/dev/null
}
write() {
    user=$1; shift
    tmp="$registry/.$user.$$"
    printf '%s\n' "$@" > "$tmp"
    mv "$tmp" "$registry/$user"
}
home_of() {
    home=
    if test -r "$root/etc/passwd"; then home=$(awk -F: -v u="$1" '$1 == u { print $6; exit }' "$root/etc/passwd"); fi
    if test -z "$home"; then if test "$1" = root; then home=/root; else home="/home/$1"; fi; fi
    printf '%s\n' "$home"
}

# Dossier à ce compte (root en service) : un dossier ou un lien posé à
# l'avance par un autre compte est remplacé, et refusé s'il revient.
own_dir() {
    d=$1
    if test -L "$d" || { test -e "$d" && test "$(stat -c %u "$d")" != "$(id -u)"; }; then rm -rf "$d"; fi
    mkdir -p "$d"
    test ! -L "$d" && test "$(stat -c %u "$d")" = "$(id -u)" || fail "dossier $d détourné par un autre compte"
    chmod 755 "$d"
    printf '%s\n' "$d"
}

do_list() {
    out="$run/sessions.txt"
    active=$(current_vt)
    # Nom imprévisible (#633) : un fichier temporaire nommé d'avance par un
    # autre compte bloquait la liste.
    tmp=$(mktemp "$out.XXXXXX")
    for f in "$registry"/*; do
        test -f "$f" || continue
        user=${f##*/}
        if ! alive "$user"; then rm -f "$f"; continue; fi
        vt=$(get "$f" vt)
        state=background; test "$vt" != "$active" || state=active
        printf 'session=%s|%s|%s|%s\n' "$user" "$(get "$f" display)" "$vt" "$state"
    done > "$tmp"
    chmod 644 "$tmp"
    mv "$tmp" "$out"
    # Siège (#230) : le clavier, la souris et les manettes suivent la
    # session active (root seulement, pas en test).
    if test -z "$root" && test "$(id -u)" = 0 && test -x /usr/bin/winlux-seat; then
        /usr/bin/winlux-seat sync >/dev/null 2>&1 || true
    fi
}

do_register() {
    user=$1
    display=${DISPLAY:-:0}
    # Un écran n'a qu'un propriétaire : l'ancien est déconnecté de cet écran.
    for f in "$registry"/*; do
        test -f "$f" || continue
        if test "$(get "$f" display)" = "$display" && test "${f##*/}" != "$user"; then rm -f "$f"; fi
    done
    # Session déjà créée par « switch » sur cet écran : garder son suivi.
    if test -f "$registry/$user" && test "$(get "$registry/$user" display)" = "$display"; then do_list; return 0; fi
    # Le bureau principal n'a pas de PID suivi : il vit tant que son écran X vit.
    pid=${WINLUX_SESSION_PID:-}
    write "$user" "display=$display" "vt=$(current_vt)" "pid=$pid" "started=$(date +%s)"
    do_list
}

free_display() {
    n=1
    while test "$n" -lt 16; do
        if ! test -e "$xsock/X$n" && ! test -e "/tmp/.X$n-lock"; then printf '%s\n' "$n"; return; fi
        n=$((n + 1))
    done
    fail "trop de sessions ouvertes"
}

start_session() {
    user=$1
    n=$(free_display)
    vt=$((n + 1))
    test "$vt" -lt 7 || vt=$((n + 7))
    # Terminal libre : sur un système installé, le premier bureau occupe le
    # VT 2 (celui de l'init), le même que « :1 → VT 2 ». Le second Xorg ne
    # pouvait alors pas prendre l'affichage (drmSetMaster : Device or resource
    # busy) et l'écran restait noir.
    used=" $(current_vt) "
    for f in "$registry"/*; do test -f "$f" && used="$used$(get "$f" vt) "; done
    while case "$used" in *" $vt "*) true ;; *) false ;; esac; do vt=$((vt + 1)); done
    # Marqueurs de verrouillage de cet écran laissés par une session
    # précédente ou posés d'avance par un autre compte (#1301) : root les
    # retire avant que la nouvelle session n'existe.
    rm -rf -- "$run/lock/active-$n" "$run/lock/shown-$n" "$run/lock/power-$n" "$run/lock/release-$n" 2>/dev/null || true
    home=$(home_of "$user")
    mkdir -p "$root$home"
    for sub in Bureau Documents Images Musique Vidéos Téléchargements; do mkdir -p "$root$home/$sub"; done
    # Journaux du bureau et de Xorg dans un dossier à root (#633) : dans
    # /run/winlux (collant), un autre compte pouvait créer d'avance
    # session-<compte>.log ou Xorg.<n>.log et lire ce que root y écrivait ;
    # avec fs.protected_regular=2, root refuse ce fichier et la session ne
    # démarrait plus.
    logs=$(own_dir "$run/session-logs")
    log="$logs/session-$user.log"
    xlog="$logs/Xorg.$n.log"
    xorg=${WINLUX_XORG:-/usr/bin/Xorg}
    test -x "$xorg" || fail "serveur X introuvable : $xorg"
    # Écran protégé par un jeton à root (#71) : sans -auth, tout processus
    # local, d'un autre compte compris, pouvait s'y connecter, voir les
    # fenêtres et lire le clavier. Seuls root et le compte de la session y
    # sont ensuite autorisés (xhost +si:localuser).
    xauth_file=
    cookie=${WINLUX_XCOOKIE:-/usr/bin/winlux-xcookie}
    if test -x "$cookie"; then
        xauth_file="$root/run/winlux-x/X$n.auth"
        "$cookie" "$xauth_file" || fail "jeton de l'écran :$n impossible à créer"
        set -- -auth "$xauth_file"
    else
        set --
    fi
    # Parent chef de session (comme le Xorg :0 de l'init) : le setsid de
    # Xorg réussit, il prend son VT et rend l'affichage au retour.
    if have setsid; then
        # shellcheck disable=SC2016
        setsid /bin/sh -c 'trap "kill \$x 2>/dev/null" TERM INT HUP; "$@" & x=$!; wait "$x"' winlux-xorg \
            "$xorg" ":$n" "vt$vt" -noreset -nolisten tcp -logfile "$xlog" "$@" > "$log" 2>&1 &
    else
        "$xorg" ":$n" "vt$vt" -noreset -nolisten tcp -logfile "$xlog" "$@" > "$log" 2>&1 &
    fi
    xpid=$!
    tries=0
    while ! test -S "$xsock/X$n"; do
        tries=$((tries + 1))
        kill -0 "$xpid" 2>/dev/null || fail "le serveur X :$n s'est arrêté (journal $xlog)"
        test "$tries" -lt 100 || { kill "$xpid" 2>/dev/null || true; fail "le serveur X :$n ne répond pas"; }
        sleep 0.1
    done
    # Bureau natif (XFCE + Openbox) comme pour le premier compte ; l'ancien
    # bureau de démonstration ne sert que s'il est le seul installé.
    shell=${WINLUX_SESSION_SHELL:-}
    if test -z "$shell"; then
        shell=/usr/share/winlux/xsession-winlux
        if test -x /usr/bin/winlux-user-session && test -x /usr/bin/openbox; then shell=/usr/bin/winlux-user-session; fi
    fi
    uid=
    if test "$user" != root && have id; then uid=$(id -u "$user" 2>/dev/null || true); fi
    runtime=
    if test -n "$uid"; then
        # Dossiers créés ici par root : ils doivent appartenir au compte.
        gid=$(id -g "$user")
        chown "$uid:$gid" "$root$home" 2>/dev/null || true
        for sub in Bureau Documents Images Musique Vidéos Téléchargements; do chown "$uid:$gid" "$root$home/$sub" 2>/dev/null || true; done
        runtime="$root/run/user/$uid"
        mkdir -p "$runtime"
        chown "$uid:$gid" "$runtime" 2>/dev/null || true
        chmod 700 "$runtime"
    fi
    # Arrêter/Redémarrer depuis ce bureau : le compte n'est pas root, le
    # relais root de winlux-power transmet sa demande à l'init (sans pkexec).
    if test -n "$uid" && test -x "$root/usr/bin/winlux-power"; then
        (setsid "$root/usr/bin/winlux-power" serve >/dev/null 2>&1 &)
    fi
    (
        export DISPLAY=":$n" HOME="$home" USER="$user" LOGNAME="$user"
        # Lancée via le relais root (winlux-root) : ses variables ne
        # concernent que la commande relayée, pas le bureau du compte (#825).
        unset WINLUX_CONTROL_RELAYED WINLUX_PEER_USER
        export WINLUX_SESSION_USER="$user" WINLUX_NO_SPLASH=1
        # Ouverte depuis l'écran d'un autre compte (#343) : verrouillée, le
        # compte s'authentifie sur son propre écran.
        export WINLUX_LOCK_AT_START="${WINLUX_LOCK_AT_START:-0}"
        if test -n "$runtime"; then export XDG_RUNTIME_DIR="/run/user/$uid"; fi
        if test -n "$xauth_file"; then export XAUTHORITY="$xauth_file"; fi
        if have xhost; then xhost +si:localuser:root >/dev/null 2>&1 || true; fi
        if test -n "$uid" && have setpriv && have xhost; then
            xhost "+si:localuser:$user" >/dev/null 2>&1 || true
            # Le jeton reste à root : le compte entre par son identité.
            unset XAUTHORITY
            # Temps réel pour PipeWire sans RTKit (pas de systemd), comme le
            # premier compte (/init) : priorité 20, nice jusqu'à -11.
            if have prlimit; then
                exec prlimit --rtprio=20 --nice=31 setpriv --reuid="$uid" --regid="$(id -g "$user")" --init-groups "$shell"
            fi
            exec setpriv --reuid="$uid" --regid="$(id -g "$user")" --init-groups "$shell"
        fi
        exec "$shell"
    ) >> "$log" 2>&1 &
    spid=$!
    write "$user" "display=:$n" "vt=$vt" "pid=$spid" "xorg_pid=$xpid" "started=$(date +%s)"
    # Fin du bureau : son serveur X s'arrête avec lui.
    ( while kill -0 "$spid" 2>/dev/null; do sleep 1; done; kill "$xpid" 2>/dev/null || true; rm -f "$registry/$user" ${xauth_file:+"$xauth_file"} ) >/dev/null 2>&1 &
    printf '%s\n' "$vt"
}

do_switch() {
    user=$1
    if alive "$user"; then
        vt=$(get "$registry/$user" vt)
    else
        rm -f "$registry/$user"
        vt=$(start_session "$user")
    fi
    activate_vt "$vt"
    do_list
}

# Le verrou de ce compte est affiché sur l'écran de sa session : marqueur
# « shown » à son nom, écrit par un processus vivant de ce compte.
lock_shown() {
    suffix=; test "$2" = ":0" || suffix="-${2#:}"
    f="$run/lock/shown$suffix"
    test -f "$f" && ! test -L "$f" || return 1
    owner=$(stat -c %u "$f")
    test "$owner" = "$3" || return 1
    p=$(head -n 1 "$f" | tr -cd '0-9')
    test -n "$p" && test -d "/proc/$p" && test "$(stat -c %u "/proc/$p")" = "$3"
}

# « Changer d'utilisateur » vers un autre compte (#343) : son mot de passe ne
# se tape jamais sur l'écran de quelqu'un d'autre. Session ouverte : son
# verrou y est posé avant la bascule ; sinon elle s'ouvre verrouillée.
start_lock_of() {
    # Environnement neuf (env -i) : rien de l'appelant, surtout pas son
    # WINLUX_SESSION_USER, qui ferait du verrou celui d'un autre compte.
    n=${2#:}
    xa=; test -f "/run/winlux-xauth/users/$3.$n" && xa="/run/winlux-xauth/users/$3.$n"
    (setsid setpriv --reuid="$3" --regid="$(id -g "$1")" --init-groups \
        env -i PATH=/usr/bin:/bin DISPLAY="$2" XAUTHORITY="$xa" HOME="$(home_of "$1")" \
        USER="$1" LOGNAME="$1" WINLUX_SESSION_USER="$1" XDG_RUNTIME_DIR="/run/user/$3" \
        /usr/bin/winlux-lock now >/dev/null 2>&1 &)
}

wait_lock() {
    tries=0
    until lock_shown "$1" "$2" "$3"; do
        tries=$((tries + 1))
        test "$tries" -lt "$4" || return 1
        sleep 0.1
    done
}

do_switch_locked() {
    user=$1
    # Jamais vers root par cette voie sans mot de passe : son verrou
    # retiendrait un autre compte comme propriétaire.
    test "$user" != root || fail "bascule verrouillée refusée vers root"
    uid=$(id -u "$user" 2>/dev/null || true)
    if test -z "${WINLUX_TEST_LOG:-}" && test -z "$uid"; then fail "compte sans uid : $user"; fi
    if alive "$user"; then
        display=$(get "$registry/$user" display)
        vt=$(get "$registry/$user" vt)
        if test -n "$uid" && test -z "${WINLUX_TEST_LOG:-}"; then
            if ! lock_shown "$user" "$display" "$uid"; then
                start_lock_of "$user" "$display" "$uid"
                wait_lock "$user" "$display" "$uid" 100 || fail "la session de $user ne se verrouille pas : bascule refusée"
            fi
        fi
    else
        back=$(current_vt)
        rm -f "$registry/$user"
        vt=$(WINLUX_LOCK_AT_START=1 start_session "$user")
        # Xorg prend son terminal en démarrant : on revient tout de suite
        # sur l'écran verrouillé d'où vient la demande, et on n'affiche la
        # nouvelle session qu'une fois son propre verrou en place.
        activate_vt "$back"
        if test -n "$uid" && test -z "${WINLUX_TEST_LOG:-}"; then
            display=$(get "$registry/$user" display)
            if ! wait_lock "$user" "$display" "$uid" 600; then
                do_logoff "$user" >/dev/null 2>&1 || true
                activate_vt "$back"
                fail "la session de $user ne s'est pas verrouillée : fermée"
            fi
        fi
    fi
    activate_vt "$vt"
    do_list
}

do_logoff() {
    user=$1
    f="$registry/$user"
    test -f "$f" || { do_list; return 0; }
    display=$(get "$f" display)
    vt=$(get "$f" vt)
    pid=$(get "$f" pid)
    xpid=$(get "$f" xorg_pid)
    # Bureau principal (écran :0, sans PID suivi) : l'init l'a lancé et le
    # relance. On lui demande de fermer la session et de rouvrir l'écran de
    # connexion (#1564) ; l'entrée reste, l'écran :0 garde son compte.
    if test -z "$pid" && test -z "$xpid"; then
        printf 'logoff-session\n' > "$run/session-action"
        do_list
        return 0
    fi
    rm -f "$f"
    if test -n "$pid"; then kill "$pid" 2>/dev/null || true; fi
    if test -n "$xpid"; then kill "$xpid" 2>/dev/null || true; fi
    # Revenir sur une autre session ouverte, ou sur l'écran principal.
    if test "$vt" = "$(current_vt)"; then
        next=
        for g in "$registry"/*; do
            test -f "$g" || continue
            if alive "${g##*/}"; then next=$(get "$g" vt); break; fi
        done
        if test -n "$next"; then activate_vt "$next"; elif test "$display" != ":0"; then activate_vt "${WINLUX_PRIMARY_VT:-1}"; fi
    fi
    do_list
}

cmd=${1:-list}
case "$cmd" in
    register) check_user "${2:-}"; do_register "$2" ;;
    unregister) check_user "${2:-}"; rm -f "$registry/$2"; do_list ;;
    switch) check_user "${2:-}"; do_switch "$2" ;;
    switch-locked) check_user "${2:-}"; do_switch_locked "$2" ;;
    logoff) check_user "${2:-}"; do_logoff "$2" ;;
    list) do_list ;;
    display) check_user "${2:-}"; alive "$2" || fail "aucune session ouverte pour $2"; get "$registry/$2" display ;;
    *) sed -n '2,/^set -eu/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//' >&2; exit 2 ;;
esac
