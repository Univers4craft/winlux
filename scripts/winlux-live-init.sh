#!/bin/sh
# Small initramfs: load storage drivers, then enter the real disk/live root.
export PATH=/bin
B=/bin/busybox
# Échec du démarrage : un shell root seulement avec winlux.debug=1 (#235).
# Sinon le message reste à l'écran : /newroot peut déjà être monté en
# écriture, un shell ici donnait tout le disque à qui était devant.
fail() {
    echo "Winlux boot: $*" >&2
    if "$B" grep -qw 'winlux.debug=1' /proc/cmdline 2>/dev/null; then exec "$B" sh; fi
    # Nouveau noyau à l'essai (#182) : GRUB ne le tente qu'une fois. Ici il
    # ne trouve pas le disque, ou ne peut pas le monter : redémarrer revient
    # tout seul sur le noyau de référence, au lieu d'attendre sans fin.
    if "$B" grep -qw 'winlux.kernel_try=1' /proc/cmdline 2>/dev/null; then
        echo 'Le nouveau noyau ne démarre pas : retour sur le noyau précédent dans 10 secondes.' >&2
        "$B" sleep 10
        "$B" sync
        "$B" reboot -f
    fi
    echo 'Winlux ne peut pas démarrer. Redémarrez ; si cela revient, utilisez la clé de secours Winlux.' >&2
    while :; do "$B" sleep 3600; done
}
"$B" mount -t proc proc /proc
"$B" mount -t sysfs sysfs /sys
"$B" mount -t devtmpfs devtmpfs /dev 2>/dev/null || true
while read -r module; do "$B" insmod "/$module" 2>/dev/null || true; done </modules-to-load
"$B" mdev -s
root_device=
recovery=0
check_iso=0
luks_device=
boot_device=
for argument in $("$B" cat /proc/cmdline); do
    case "$argument" in
        root=*) root_device=${argument#root=} ;;
        winlux.recovery=1) recovery=1 ;;
        winlux.check-iso=1) check_iso=1 ;;
        winlux.luks=*) luks_device=${argument#winlux.luks=} ;;
        winlux.boot=*) boot_device=${argument#winlux.boot=} ;;
    esac
done
verify_medium() {
    # winlux.sha256 lists every file of the ISO except itself (an image cannot hold its own hash).
    echo "Winlux : vérification de l'intégrité du média $1..."
    if (cd /media && "$B" sha256sum -c -s winlux.sha256); then
        echo 'Média intègre : toutes les sommes SHA-256 correspondent.'
        "$B" sleep 2
        return
    fi
    echo 'ERREUR : le média est corrompu ou modifié. Ne lancez pas l installation.'
    echo 'Entrée : continuer quand même ; Ctrl+Alt+Suppr : redémarrer.'
    read -r _ </dev/console
}
resolve_device() {
    case "$1" in UUID=*|LABEL=*) "$B" findfs "$1" 2>/dev/null || true ;; *) echo "$1" ;; esac
}
if test -n "$luks_device"; then
    test -x /bin/cryptsetup || fail 'disque chiffré mais cryptsetup absent de l initramfs'
    test -f /etc/boot.kmap && "$B" loadkmap </etc/boot.kmap 2>/dev/null
    "$B" mkdir -p /run/cryptsetup
    export DM_DISABLE_UDEV=1
    for attempt in $("$B" seq 1 60); do
        device=$(resolve_device "$luks_device")
        test -b "$device" && break
        "$B" sleep 0.5
    done
    test -b "$device" || fail "disque chiffré introuvable : $luks_device"
    # /dev/console is the serial port when console=ttyS0 comes last; ask on the screen.
    tty=/dev/console
    test -c /dev/tty1 && tty=/dev/tty1
    unlocked=0
    for attempt in 1 2 3 4 5; do
        # Our own prompt only: cryptsetup's English "Enter passphrase for
        # /dev/…" no longer shows (#1258). The phrase goes through a pipe.
        printf 'Winlux : saisissez la phrase secrète du disque chiffré : ' >"$tty"
        # One open of the tty for stty and read: a VT resets its settings when
        # its last open file closes, so a separate "stty -echo <tty" was undone
        # before read and the phrase showed on screen (#1461).
        {
            "$B" stty -echo 2>/dev/null
            IFS= read -r phrase
            "$B" stty echo 2>/dev/null
        } <"$tty"
        echo >"$tty"
        if printf '%s' "$phrase" | /bin/cryptsetup open --type luks --key-file=- "$device" winlux_crypt >"$tty" 2>/dev/null; then
            unlocked=1
            break
        fi
        echo 'Phrase secrète incorrecte, réessayez.' >"$tty"
    done
    phrase=
    test "$unlocked" = 1 || fail 'déverrouillage du disque chiffré impossible'
fi
if test -n "$root_device"; then
    # Disque sondé toutes les 0,1 s (30 s au plus) : le SSD/NVMe est souvent
    # prêt dès le premier tour, l'ancien pas de 0,5 s faisait attendre pour rien.
    for attempt in $("$B" seq 1 300); do
        device=$root_device
        case "$device" in UUID=*|LABEL=*) device=$("$B" findfs "$device" 2>/dev/null || true) ;; esac
        if test -b "$device" && "$B" mount -t ext4 -o rw "$device" /newroot; then break; fi
        "$B" sleep 0.1
    done
    "$B" awk '$2 == "/newroot" {mounted=1} END {exit !mounted}' /proc/mounts || fail "persistent root not found: $root_device"
    if test -n "$boot_device"; then
        device=$(resolve_device "$boot_device")
        "$B" mkdir -p /newroot/boot
        test -b "$device" && "$B" mount -t ext4 -o rw "$device" /newroot/boot || fail "partition /boot introuvable : $boot_device"
    fi
    # Réinitialiser ce PC (#283) : échange préparé par winlux-reset, terminé
    # ici avant que le système ne démarre ; un échange interrompu reprend.
    if test -f /reset-apply.sh; then
        . /reset-apply.sh
        WINLUX_RESET_TTY=/dev/tty1
        winlux_reset_apply /newroot || fail 'réinitialisation interrompue (redémarrez pour la reprendre)'
    fi
    # « Redémarrer sur le menu de secours » ne vaut que pour un démarrage.
    test "$recovery" = 1 || "$B" rm -f /newroot/boot/winlux-next-recovery
    if test "$recovery" = 1; then
        "$B" mkdir -p /newroot/dev /newroot/proc /newroot/sys /newroot/run
        for directory in dev proc sys; do
            "$B" mount --bind "/$directory" "/newroot/$directory" || fail "recovery mount failed: $directory"
        done
        "$B" mount -t tmpfs -o mode=0755 tmpfs /newroot/run || fail 'recovery runtime mount failed'
        # Le menu de secours ne s'interrompt pas (Ctrl+C ne mène plus à la
        # console ci-dessous) ; quand il se termine, la machine redémarre.
        # Sans lui (ancienne installation), la console demande winlux.debug=1
        # (#235) : elle donnait root sur le disque installé à qui était devant.
        trap '' INT QUIT TSTP
        # Le menu se lit et se tape à l'écran (#1391) : avec console=ttyS0 en
        # dernier, /dev/console est le port série, et l'écran ne montrait que
        # le journal du noyau, menu invisible et clavier sans effet, sur tout
        # PC qui a un port série (et en VM). Le port série garde un mot.
        tty=/dev/console
        if test -c /dev/tty1; then
            tty=/dev/tty1
            echo 'Winlux : menu de secours affiché sur l’écran (tty1).' >/dev/console 2>/dev/null
        fi
        exec <"$tty" >"$tty" 2>&1
        if test -f /newroot/usr/share/winlux/winlux-recovery.sh; then
            "$B" chroot /newroot /bin/sh /usr/share/winlux/winlux-recovery.sh
            "$B" sync
            "$B" reboot -f
        fi
        debug=0
        "$B" grep -qw 'winlux.debug=1' /proc/cmdline && debug=1
        while :; do
            echo
            if test "$debug" = 1; then
                echo 'Winlux - secours : 1 restaurer la mise à jour précédente, 2 console, 3 redémarrer'
            else
                echo 'Winlux - secours : 1 restaurer la mise à jour précédente, 3 redémarrer'
            fi
            printf '> '
            read -r choice || choice=3
            case "$choice" in
                1) "$B" chroot /newroot /bin/busybox sh /usr/bin/winlux-update --rollback && echo 'Restauration terminée. Redémarrez avec 3.' || echo 'Restauration impossible.' ;;
                2) test "$debug" = 1 && { echo 'Racine installée : /newroot. Tapez exit pour revenir au menu.'; "$B" sh; } ;;
                3) "$B" sync; "$B" reboot -f ;;
            esac
        done
    fi
else
    found=0
    for attempt in $("$B" seq 1 60); do
        for device in /dev/sr* /dev/sd* /dev/vd* /dev/nvme*n*p*; do
            test -b "$device" || continue
            # Never mount unrelated ext4 disks or replay their journals.
            if "$B" mount -t iso9660 -o ro "$device" /media 2>/dev/null ||
               "$B" mount -t vfat -o ro "$device" /media 2>/dev/null; then
                if test -f /media/boot/winlux-rootfs.squashfs; then
                    if test "$check_iso" = 1; then
                        if test -f /media/winlux.sha256; then verify_medium "$device"; else echo 'Aucune liste SHA-256 sur ce média : vérification impossible.'; "$B" sleep 4; fi
                    fi
                    found=1
                    break
                fi
                "$B" umount /media
            fi
        done
        test "$found" = 0 || break
        "$B" sleep 0.5
    done
    test "$found" = 1 || fail 'live medium not found'
    # threads=multi (#1199): the kernel's squashfs decompresses one block at a
    # time by default, so Xorg, the services and the session waited on each
    # other's reads. A kernel without the option refuses it: mount again
    # without it.
    "$B" mount -t squashfs -o ro,loop,threads=multi /media/boot/winlux-rootfs.squashfs /lower 2>/dev/null ||
        "$B" mount -t squashfs -o ro,loop /media/boot/winlux-rootfs.squashfs /lower || fail 'cannot mount live root'
    "$B" mount -t tmpfs -o mode=0755 tmpfs /cow || fail 'cannot create writable layer'
    "$B" mkdir -p /cow/upper /cow/work
    "$B" mount -t overlay overlay -o lowerdir=/lower,upperdir=/cow/upper,workdir=/cow/work /newroot || fail 'cannot create live overlay'
    "$B" mkdir -p /newroot/run
    # Quota par compte sur /run (#1351) : un compte standard ne peut plus le
    # remplir seul ; noyau sans quota tmpfs : montage sans limite.
    "$B" mount -t tmpfs -o mode=0755,usrquota,usrquota_block_hardlimit=64m,usrquota_inode_hardlimit=200000 tmpfs /newroot/run 2>/dev/null ||
        "$B" mount -t tmpfs -o mode=0755 tmpfs /newroot/run
    "$B" mkdir -p /newroot/run/winlux/live/media /newroot/run/winlux/live/lower /newroot/run/winlux/live/cow
    "$B" chmod 700 /newroot/run/winlux
    "$B" mount --move /media /newroot/run/winlux/live/media
    "$B" mount --move /lower /newroot/run/winlux/live/lower
    "$B" mount --move /cow /newroot/run/winlux/live/cow
fi
test -x /newroot/init || fail 'init missing from target root'
"$B" mkdir -p /newroot/dev /newroot/proc /newroot/sys
for directory in dev proc sys; do "$B" mount --move "/$directory" "/newroot/$directory"; done
exec "$B" switch_root /newroot /init
