#!/bin/sh
# Shim systemctl pour Winlux : traduit les commandes systemd en gestion de
# processus directe. Winlux utilise son propre init, pas systemd. Ce script
# permet aux paquets installés via APT de démarrer leurs services normalement.
set -eu

UNIT_DIRS="/etc/systemd/system /usr/lib/systemd/system /lib/systemd/system /run/systemd/system"
ENABLED_DIR="/etc/winlux/services-enabled"
RUN_DIR="/run/winlux/services"
LOG_DIR="/run/winlux"

usage() {
    echo "Usage: systemctl {start|stop|restart|reload|status|enable|disable|is-active|is-enabled|daemon-reload|mask|unmask|list-unit-files} [unit]"
    exit 1
}

find_unit_file() {
    name=$1
    case "$name" in *.service|*.socket|*.timer|*.target|*.mount|*.path) ;; *) name="$name.service" ;; esac
    for dir in $UNIT_DIRS; do
        if test -f "$dir/$name"; then
            printf '%s\n' "$dir/$name"
            return 0
        fi
    done
    return 1
}

unit_name() {
    name=$1
    case "$name" in *.service|*.socket|*.timer|*.target|*.mount|*.path) ;; *) name="$name.service" ;; esac
    printf '%s\n' "$name"
}

parse_unit() {
    unit_file=$1
    _exec_start=; _exec_stop=; _exec_reload=; _type=simple
    _user=; _group=; _workdir=; _pidfile=; _remain_after=no
    _env_files=; _env_vars=
    section=
    while IFS= read -r line; do
        case "$line" in
            '#'*|';'*|'') continue ;;
            '['*']') section=$line; continue ;;
        esac
        test "$section" = "[Service]" || continue
        key=${line%%=*}; value=${line#*=}
        case "$key" in
            ExecStart) _exec_start=$value ;;
            ExecStop) _exec_stop=$value ;;
            ExecReload) _exec_reload=$value ;;
            Type) _type=$value ;;
            User) _user=$value ;;
            Group) _group=$value ;;
            WorkingDirectory) _workdir=$value ;;
            PIDFile) _pidfile=$value ;;
            RemainAfterExit) _remain_after=$value ;;
            EnvironmentFile) _env_files="$_env_files $value" ;;
            Environment) _env_vars="$_env_vars $value" ;;
        esac
    done < "$unit_file"
}

is_masked() {
    name=$(unit_name "$1")
    test -L "/etc/systemd/system/$name" && test "$(readlink "/etc/systemd/system/$name")" = /dev/null
}

read_pid() {
    name=$(unit_name "$1")
    pidfile="$RUN_DIR/${name%.service}.pid"
    if test -n "${_pidfile:-}" && test -f "$_pidfile"; then
        pidfile=$_pidfile
    fi
    test -f "$pidfile" && cat "$pidfile"
}

# Un pid vide, non numérique ou nul (oneshot RemainAfterExit) n'est jamais
# « vivant » : kill -0 0 interrogerait tout le groupe de processus.
pid_alive() {
    case "${1:-}" in ''|*[!0-9]*) return 1 ;; esac
    test "$1" -gt 0 && kill -0 "$1" 2>/dev/null
}

is_running() {
    pid=$(read_pid "$1")
    pid_alive "$pid"
}

build_env() {
    env_cmd=""
    for ef in $_env_files; do
        case "$ef" in -*) ef=${ef#-}; test -f "$ef" || continue ;; esac
        if test -f "$ef"; then
            while IFS= read -r eline; do
                case "$eline" in '#'*|'') continue ;; esac
                env_cmd="$env_cmd $eline"
            done < "$ef"
        fi
    done
    for ev in $_env_vars; do
        ev=$(printf '%s' "$ev" | sed 's/^"//;s/"$//')
        env_cmd="$env_cmd $ev"
    done
}

# Ligne Exec* d'une unité : préfixes systemd (-, @, :, +, !) retirés, commande
# relative résolue dans PATH. La ligne garde ses guillemets : elle est confiée
# telle quelle à sh -c par run_exec, jamais découpée par le shell courant.
exec_command() {
    cmd=$1
    while :; do
        case "$cmd" in -*|@*|:*|+*|!*) cmd=${cmd#?} ;; *) break ;; esac
    done
    case "$cmd" in
        /*|'"'*) ;;
        *)
            program=${cmd%% *}
            if resolved=$(command -v "$program" 2>/dev/null) && test -n "$resolved"; then
                case "$cmd" in *' '*) cmd="$resolved ${cmd#* }" ;; *) cmd=$resolved ;; esac
            fi ;;
    esac
    printf '%s\n' "$cmd"
}

# Exécute une ligne Exec* dans un shell enfant (guillemets respectés, pas
# d'eval dans ce script), sous l'utilisateur de l'unité le cas échéant.
run_exec() {
    # run_exec_mode=exec : le shell courant devient la commande (service en
    # arrière-plan, voir do_start).
    if test -n "${run_as:-}"; then
        # shellcheck disable=SC2086 # env_prefix et run_as sont des listes de mots
        ${run_exec_mode:-} env $env_prefix $run_as "exec $1"
    else
        # shellcheck disable=SC2086
        ${run_exec_mode:-} env $env_prefix /bin/sh -c "exec $1"
    fi
}

do_start() {
    name=$(unit_name "$1")
    if is_masked "$1"; then
        echo "Unit $name is masked." >&2; return 1
    fi
    unit_file=$(find_unit_file "$1") || { echo "Unit $name not found." >&2; return 1; }
    if is_running "$1"; then return 0; fi
    parse_unit "$unit_file"
    test -n "$_exec_start" || { echo "Unit $name has no ExecStart." >&2; return 1; }
    cmd=$(exec_command "$_exec_start")

    build_env
    env_prefix=""
    for pair in $env_cmd; do
        env_prefix="$env_prefix $pair"
    done
    run_as=""
    if test -n "$_user"; then
        if command -v su >/dev/null 2>&1; then
            run_as="su -s /bin/sh $_user -c"
        fi
    fi
    if test -n "$_workdir" && test -d "$_workdir"; then
        cd "$_workdir"
    fi
    pidfile="$RUN_DIR/${name%.service}.pid"
    logfile="$LOG_DIR/service-${name%.service}.log"
    case "$_type" in
        oneshot)
            # Comme plus bas : rien de l'appelant ne reste aux processus
            # que la commande laisse derrière elle.
            (
                exec 3>&- 4>&- 5>&- 6>&- 7>&- 8>&- 9>&-
                run_exec_mode=exec run_exec "$cmd"
            ) </dev/null >>"$logfile" 2>&1
            if test "$_remain_after" = yes; then
                echo "0" > "$pidfile"
            fi
            ;;
        forking)
            (
                exec 3>&- 4>&- 5>&- 6>&- 7>&- 8>&- 9>&-
                run_exec_mode=exec run_exec "$cmd"
            ) </dev/null >>"$logfile" 2>&1
            if test -n "$_pidfile" && test -f "$_pidfile"; then
                cp "$_pidfile" "$pidfile"
            fi
            ;;
        simple|notify|dbus|idle|exec|*)
            # Le service remplace le sous-shell ($! est bien son pid) et ne
            # garde aucun descripteur de l'appelant (#183). Avant, la
            # redirection posée sur l'appel de fonction faisait sauvegarder
            # par dash la sortie d'origine en fd 10, hors de portée d'un
            # « exec 10>&- » ; le démon la gardait et quiconque lisait la
            # sortie de « systemctl start » (apt et son Post-Invoke, la
            # Boutique) attendait l'arrêt du service. Redirigé sur le
            # sous-shell, rien n'est sauvegardé ; 3 à 9 sont fermés.
            (
                exec 3>&- 4>&- 5>&- 6>&- 7>&- 8>&- 9>&-
                run_exec_mode=exec run_exec "$cmd"
            ) </dev/null >>"$logfile" 2>&1 &
            echo "$!" > "$pidfile"
            ;;
    esac
}

do_stop() {
    name=$(unit_name "$1")
    unit_file=$(find_unit_file "$1" 2>/dev/null) || true
    if test -n "$unit_file"; then
        parse_unit "$unit_file"
        if test -n "$_exec_stop"; then
            run_as=""; env_prefix=""
            run_exec "$(exec_command "$_exec_stop")" >>"$LOG_DIR/service-${name%.service}.log" 2>&1 || true
        fi
    fi
    pid=$(read_pid "$1")
    if pid_alive "$pid"; then
        kill "$pid" 2>/dev/null || true
        attempt=0
        while test "$attempt" -lt 20 && kill -0 "$pid" 2>/dev/null; do
            sleep 0.25
            attempt=$((attempt + 1))
        done
        if kill -0 "$pid" 2>/dev/null; then
            kill -9 "$pid" 2>/dev/null || true
        fi
    fi
    rm -f "$RUN_DIR/${name%.service}.pid"
}

do_reload() {
    name=$(unit_name "$1")
    unit_file=$(find_unit_file "$1") || { echo "Unit $name not found." >&2; return 1; }
    parse_unit "$unit_file"
    if test -n "$_exec_reload"; then
        run_as=""; env_prefix=""
        run_exec "$(exec_command "$_exec_reload")" >>"$LOG_DIR/service-${name%.service}.log" 2>&1
    else
        pid=$(read_pid "$1")
        if pid_alive "$pid"; then
            kill -HUP "$pid"
        fi
    fi
}

do_status() {
    name=$(unit_name "$1")
    unit_file=$(find_unit_file "$1" 2>/dev/null) || { echo "$name: not-found"; return 4; }
    if is_masked "$1"; then echo "$name: masked"; return 1; fi
    if is_running "$1"; then
        pid=$(read_pid "$1")
        echo "$name: active (running, pid=$pid)"
        return 0
    fi
    pidfile="$RUN_DIR/${name%.service}.pid"
    if test -f "$pidfile" && test "$(cat "$pidfile")" = 0; then
        echo "$name: active (exited)"
        return 0
    fi
    echo "$name: inactive"
    return 3
}

do_enable() {
    name=$(unit_name "$1")
    find_unit_file "$1" >/dev/null || { echo "Unit $name not found." >&2; return 1; }
    touch "$ENABLED_DIR/$name"
}

do_disable() {
    name=$(unit_name "$1")
    rm -f "$ENABLED_DIR/$name"
}

do_is_active() {
    name=$(unit_name "$1")
    if is_running "$1"; then echo "active"; return 0; fi
    pidfile="$RUN_DIR/${name%.service}.pid"
    if test -f "$pidfile" && test "$(cat "$pidfile")" = 0; then echo "active"; return 0; fi
    echo "inactive"; return 1
}

do_is_enabled() {
    name=$(unit_name "$1")
    if is_masked "$1"; then echo "masked"; return 1; fi
    if test -f "$ENABLED_DIR/$name"; then echo "enabled"; return 0; fi
    echo "disabled"; return 1
}

do_mask() {
    name=$(unit_name "$1")
    mkdir -p /etc/systemd/system
    ln -sf /dev/null "/etc/systemd/system/$name"
}

do_unmask() {
    name=$(unit_name "$1")
    if test -L "/etc/systemd/system/$name" && test "$(readlink "/etc/systemd/system/$name")" = /dev/null; then
        rm -f "/etc/systemd/system/$name"
    fi
}

do_list_unit_files() {
    for dir in $UNIT_DIRS; do
        test -d "$dir" || continue
        for f in "$dir"/*.service; do
            test -f "$f" || continue
            name=${f##*/}
            if is_masked "$name"; then state=masked
            elif test -f "$ENABLED_DIR/$name"; then state=enabled
            else state=disabled; fi
            printf '%-48s %s\n' "$name" "$state"
        done
    done | sort -u
}

boot_start_enabled() {
    test -d "$ENABLED_DIR" || return 0
    for entry in "$ENABLED_DIR"/*; do
        test -f "$entry" || continue
        name=${entry##*/}
        do_start "$name" || echo "winlux-systemctl: failed to start $name" >&2
    done
}

# Arrêt et redémarrage (#2273). Sur Ubuntu, systemd-sysv fait de reboot,
# poweroff, halt et shutdown des liens vers systemctl, qui reconnaît son nom
# d'appel. Ce shim les remplace : sans ce choix par argv0, « reboot » tombait
# sur usage() et ne redémarrait rien. L'arrêt passe par winlux-power execute,
# qui vérifie qu'aucune mise à jour n'est en cours puis signale l'init (TERM
# redémarre, USR2 éteint). Choix Winlux : halt éteint la machine, l'init ne
# sait pas arrêter le processeur sans couper l'alimentation.
power_action() {
    action=$1; shift
    for option in "$@"; do
        case "$option" in
            -w|--wtmp-only) return 0 ;;  # n'écrit que le journal wtmp : aucun arrêt
            -f|--force|-ff|-n|--no-sync|-d|--no-wtmp|--no-wall|-i|-p|--poweroff|-q|--quiet) ;;
            --reboot) action=reboot ;;
            --halt) action=poweroff ;;
            --help) echo "Usage: ${invoked} [--no-wall]"; return 0 ;;
            *) echo "${invoked} : option non prise en charge sous Winlux : $option" >&2; return 1 ;;
        esac
    done
    winlux-power execute "$action"
}

# shutdown [-r|-h|-P|-H] now : seul l'arrêt immédiat existe sous Winlux.
# Sans « now », shutdown(8) programme l'arrêt dans une minute ; un délai, un
# message ou -k ne doivent donc jamais éteindre la machine sur-le-champ.
shutdown_command() {
    action=poweroff; when=
    for option in "$@"; do
        case "$option" in
            -r|--reboot) action=reboot ;;
            -h|-P|-H|--poweroff|--halt|--no-wall) ;;
            now|+0) when=now ;;
            -c) echo "shutdown : aucun arrêt programmé sous Winlux." >&2; return 1 ;;
            --help) echo "Usage: shutdown [-r|-h] now"; return 0 ;;
            *) test "$when" = now && continue  # message affiché aux sessions : ignoré
               when=; break ;;  # une heure (+5, 22:00) : arrêt différé
        esac
    done
    if test "$when" != now; then
        echo "shutdown : seul l'arrêt immédiat (shutdown -h now, shutdown -r now) est pris en charge sous Winlux." >&2
        return 1
    fi
    winlux-power execute "$action"
}

invoked=${0##*/}
case "$invoked" in
    reboot) power_action reboot "$@"; exit $? ;;
    poweroff|halt) power_action poweroff "$@"; exit $? ;;
    shutdown) shutdown_command "$@"; exit $? ;;
esac
# systemctl reboot|poweroff|halt : même chemin, avant le mkdir des dossiers de
# services, qu'un compte non root ne peut pas créer.
case "${1:-}" in
    reboot) invoked="systemctl reboot"; shift; power_action reboot "$@"; exit $? ;;
    poweroff|halt) invoked="systemctl $1"; shift; power_action poweroff "$@"; exit $? ;;
esac

mkdir -p "$ENABLED_DIR" "$RUN_DIR"

# Options avant la commande (#1634) : deb-systemd-helper appelle
# « systemctl --root=/ preset … », deb-systemd-invoke « --quiet --system … ».
# Une autre racine (chroot, image disque) n'est pas gérée ici.
while test "$#" -ge 1; do
    case "$1" in
        --root=/|--system|--quiet|-q|--no-reload|--no-block|--no-ask-password|--no-pager|--no-legend|--full|-l) shift ;;
        --root)
            test "${2:-}" = / || { echo "systemctl: --root ${2:-} non géré" >&2; exit 1; }
            shift 2 ;;
        --root=*) echo "systemctl: $1 non géré" >&2; exit 1 ;;
        *) break ;;
    esac
done

test "$#" -ge 1 || usage
command=$1; shift
# Options après la commande (enable --now x, start --no-block x) : jamais
# prises pour un nom de service ; --now démarre ou arrête en plus.
now=
units=
set -f
for word in "$@"; do
    case "$word" in
        --now) now=1 ;;
        -*) ;;
        *) units="$units $word" ;;
    esac
done
# shellcheck disable=SC2086
set -- $units
set +f

case "$command" in
    start)      test "$#" -ge 1 || usage; for u in "$@"; do do_start "$u"; done ;;
    stop)       test "$#" -ge 1 || usage; for u in "$@"; do do_stop "$u"; done ;;
    restart)    test "$#" -ge 1 || usage; for u in "$@"; do do_stop "$u"; do_start "$u"; done ;;
    reload)     test "$#" -ge 1 || usage; for u in "$@"; do do_reload "$u"; done ;;
    reload-or-restart) test "$#" -ge 1 || usage; for u in "$@"; do do_reload "$u" 2>/dev/null || { do_stop "$u"; do_start "$u"; }; done ;;
    try-restart) test "$#" -ge 1 || usage; for u in "$@"; do is_running "$u" && { do_stop "$u"; do_start "$u"; } || true; done ;;
    status)     test "$#" -ge 1 || usage; rc=0; for u in "$@"; do do_status "$u" || rc=$?; done; exit $rc ;;
    enable)     test "$#" -ge 1 || usage; for u in "$@"; do do_enable "$u"; test -z "$now" || do_start "$u"; done ;;
    disable)    test "$#" -ge 1 || usage; for u in "$@"; do do_disable "$u"; test -z "$now" || do_stop "$u"; done ;;
    is-active)  test "$#" -ge 1 || usage; rc=0; for u in "$@"; do do_is_active "$u" || rc=$?; done; exit $rc ;;
    is-enabled) test "$#" -ge 1 || usage; rc=0; for u in "$@"; do do_is_enabled "$u" || rc=$?; done; exit $rc ;;
    mask)       test "$#" -ge 1 || usage; for u in "$@"; do do_mask "$u"; done ;;
    unmask)     test "$#" -ge 1 || usage; for u in "$@"; do do_unmask "$u"; done ;;
    list-unit-files) do_list_unit_files ;;
    daemon-reload|daemon-reexec|reset-failed|preset) exit 0 ;;
    show)       exit 0 ;;
    cat)        test "$#" -ge 1 || usage; find_unit_file "$1" | xargs cat ;;
    is-system-running) echo "running"; exit 0 ;;
    --version)  echo "systemctl shim (winlux)"; exit 0 ;;
    --boot-start) boot_start_enabled ;;
    *)          echo "systemctl: unsupported command: $command" >&2; exit 1 ;;
esac
