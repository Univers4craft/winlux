#!/bin/sh
# Compression de la mémoire (zram) des petites machines (#242).
#
# Sans espace d'échange, une machine de 2 Go fermait des applications au bout
# d'une heure d'usage ordinaire (Firefox tué, puis la barre des tâches).
# Réglage dans /etc/winlux/memory.conf, visible dans Paramètres > Matériel :
#   ZRAM=auto (défaut) : activée si la machine a moins de 3 Gio de mémoire ;
#   ZRAM=on / ZRAM=off : toujours / jamais.
# Taille : autant que la mémoire, 8 Gio au plus (zstd compresse environ
# 3 pour 1 : la zone n'occupe qu'une partie de la RAM) ; zstd si le noyau le
# propose ; priorité 100, au-dessus d'une swap sur disque.
#
#   winlux-memory status        état (clé=valeur)
#   winlux-memory apply         au démarrage : active ou non selon le réglage
#   winlux-memory set on|off|auto   enregistre le réglage et l'applique
set -u
conf=${WINLUX_MEMORY_CONF:-/etc/winlux/memory.conf}
meminfo=${WINLUX_MEMORY_MEMINFO:-/proc/meminfo}
swaps=${WINLUX_MEMORY_SWAPS:-/proc/swaps}
sysblock=${WINLUX_MEMORY_SYSBLOCK:-/sys/block}
log=${WINLUX_MEMORY_LOG:-/run/winlux/zram.log}
# 3 Gio : une machine de 4 Go (environ 3,7 Gio vus par le système) n'est pas
# concernée.
threshold_kib=${WINLUX_MEMORY_THRESHOLD_KIB:-3145728}

setting() {
    value=$(sed -n 's/^ZRAM=//p' "$conf" 2>/dev/null | tail -n 1)
    case "$value" in on|off|auto) echo "$value" ;; *) echo auto ;; esac
}
total_kib() { awk '/^MemTotal:/ { print $2; exit }' "$meminfo" 2>/dev/null; }
wanted() {
    case "$(setting)" in
        on) return 0 ;;
        off) return 1 ;;
    esac
    total=$(total_kib)
    test -n "$total" && test "$total" -lt "$threshold_kib"
}
active() { grep -q '^/dev/zram' "$swaps" 2>/dev/null; }

start() {
    active && return 0
    modprobe zram num_devices=1 2>/dev/null || true
    if ! test -e "$sysblock/zram0/disksize"; then
        echo "zram: module absent" >"$log" 2>/dev/null; return 1
    fi
    size=$(awk '/^MemTotal:/ { size = $2; if (size > 8388608) size = 8388608; print size }' "$meminfo")
    for algorithm in zstd lz4 lzo-rle lzo; do
        grep -qw "$algorithm" "$sysblock/zram0/comp_algorithm" 2>/dev/null || continue
        echo "$algorithm" >"$sysblock/zram0/comp_algorithm" 2>/dev/null && break
    done
    if echo "${size}K" >"$sysblock/zram0/disksize" 2>/dev/null &&
       mkswap -L winlux-zram /dev/zram0 >/dev/null 2>&1 &&
       swapon -p 100 /dev/zram0 2>/dev/null; then
        echo "zram: $size Kio, $(cat "$sysblock/zram0/comp_algorithm" 2>/dev/null)" >"$log" 2>/dev/null
        return 0
    fi
    echo "zram: activation impossible" >"$log" 2>/dev/null
    return 1
}
stop() {
    active || return 0
    # swapoff ramène les pages en mémoire : refusé s'il n'y a pas la place.
    swapoff /dev/zram0 2>/dev/null || return 1
    echo 1 >"$sysblock/zram0/reset" 2>/dev/null || true
    echo "zram: arrêtée" >"$log" 2>/dev/null
}

case "${1:-status}" in
    status)
        echo "zram_setting=$(setting)"
        echo "zram_wanted=$(wanted && echo 1 || echo 0)"
        echo "zram_active=$(active && echo 1 || echo 0)"
        echo "mem_total_kib=$(total_kib)"
        echo "zram_threshold_kib=$threshold_kib"
        ;;
    apply)
        if wanted; then start; else stop; fi
        ;;
    set)
        case "${2:-}" in on|off|auto) ;; *) echo "usage: winlux-memory set on|off|auto" >&2; exit 2 ;; esac
        mkdir -p "$(dirname "$conf")"
        tmp="$conf.tmp.$$"
        { grep -v '^ZRAM=' "$conf" 2>/dev/null; echo "ZRAM=$2"; } >"$tmp" && chmod 644 "$tmp" && mv -f "$tmp" "$conf"
        if wanted; then start; else stop; fi
        ;;
    *) echo "usage: winlux-memory status|apply|set on|off|auto" >&2; exit 2 ;;
esac
