#!/bin/sh
# winlux-efi-entry repair [FILE] : remet l'entrée de démarrage UEFI « Winlux » si
# le micrologiciel l'a effacée (#1360).
#
# Certains micrologiciels retirent les entrées dont ils ne voient pas le disque
# au démarrage : OVMF le fait dès qu'on démarre une fois sur une clé, d'autres
# après une mise à jour du BIOS ou une remise à zéro. Le démarrage suivant
# tombait alors sur le shell UEFI. L'installateur note dans FILE
# (/etc/winlux/efi-entry) la partition EFI (PARTUUID) et le chargeur ; à chaque
# démarrage du système installé, l'entrée est recréée si elle manque.
set -u
file=${2:-/etc/winlux/efi-entry}
efivars=${WINLUX_EFIVARS:-/sys/firmware/efi/efivars}
sysblock=${WINLUX_SYS_BLOCK:-/sys/class/block}
log() { echo "winlux-efi-entry: $*"; }

case "${1:-}" in
repair) ;;
*) echo "usage: winlux-efi-entry repair [FILE]" >&2; exit 2 ;;
esac
test -r "$file" || exit 0
test -d "$efivars" && test -n "$(ls -A "$efivars" 2>/dev/null)" || { log "pas de variables UEFI"; exit 0; }
command -v efibootmgr >/dev/null 2>&1 || { log "efibootmgr absent"; exit 0; }

value() { sed -n "s/^$1=//p" "$file" | head -n 1; }
partuuid=$(value PARTUUID)
loader=$(value LOADER)
label=$(value LABEL)
label=${label:-Winlux}
test -n "$partuuid" && test -n "$loader" || { log "fichier incomplet : $file"; exit 0; }

listing=$(efibootmgr 2>/dev/null) || { log "efibootmgr ne lit pas les entrées"; exit 0; }
# « Boot0003* Winlux<TAB>HD(…) » : l'entrée existe, rien à faire.
if printf '%s\n' "$listing" | grep -Eq "^Boot[0-9A-Fa-f]{4}\*? +$label(	| |$)"; then
    exit 0
fi

part=$(findfs "PARTUUID=$partuuid" 2>/dev/null || blkid -t "PARTUUID=$partuuid" -o device 2>/dev/null | head -n 1)
test -b "${part:-}" || { log "partition EFI $partuuid introuvable"; exit 0; }
name=$(basename "$(readlink -f "$part")")
number=$(cat "$sysblock/$name/partition" 2>/dev/null)
disk=/dev/$(basename "$(dirname "$(readlink -f "$sysblock/$name")")")
test -n "$number" && test -b "$disk" || { log "disque de $part introuvable"; exit 0; }
# --create place la nouvelle entrée en tête de BootOrder.
if efibootmgr --quiet --create --disk "$disk" --part "$number" --label "$label" --loader "$loader"; then
    log "entrée « $label » recréée vers $loader ($disk, partition $number)"
else
    log "entrée « $label » non recréée"
fi
exit 0
