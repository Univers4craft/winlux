#!/bin/sh
# Bluetooth du bureau Winlux : pilote BlueZ (bluetoothd) via son client
# D-Bus bluetoothctl. L'état est écrit (UTF-8) dans
# /run/winlux/bluetooth.txt pour la page « Bluetooth et appareils » et
# l'indicateur de la barre des tâches.
set -eu
root=${WINLUX_CONTROL_ROOT:-}
run="$root/run/winlux"
mkdir -p "$run"
ctl=${WINLUX_BLUETOOTHCTL:-bluetoothctl}

have() { command -v "$1" >/dev/null 2>&1; }
valid_mac() {
    case "$1" in
        [0-9A-Fa-f][0-9A-Fa-f]:[0-9A-Fa-f][0-9A-Fa-f]:[0-9A-Fa-f][0-9A-Fa-f]:[0-9A-Fa-f][0-9A-Fa-f]:[0-9A-Fa-f][0-9A-Fa-f]:[0-9A-Fa-f][0-9A-Fa-f]) return 0 ;;
        *) return 1 ;;
    esac
}
# Noms d'appareils : une ligne, sans séparateur. Le fichier reste en UTF-8,
# converti en Windows-1252 par le bureau à la lecture.
clean() { tr -d '|\r\n' | tr '\t' ' '; }
kind_of() {
    case "$1" in
        audio-*) echo audio ;;
        input-keyboard) echo clavier ;;
        input-mouse|input-tablet) echo souris ;;
        input-gaming) echo manette ;;
        phone) echo telephone ;;
        computer) echo ordinateur ;;
        *) echo appareil ;;
    esac
}

# Sans adaptateur ou sans bluetoothd, bluetoothctl attend le démon sans fin
# (« Waiting to connect to bluetoothd... ») : ne l'interroger qu'avec un
# adaptateur présent, et toujours sous délai.
adapter_present() {
    test -d "$root/sys/class/bluetooth" && test -n "$(ls -A "$root/sys/class/bluetooth" 2>/dev/null)"
}
query() {
    if have timeout; then timeout -k 2 "${WINLUX_BLUETOOTH_QUERY_SECONDS:-5}" "$ctl" "$@" </dev/null
    else "$ctl" "$@" </dev/null; fi
}

status() {
    out="$run/bluetooth.txt"
    # Nom imprévisible (#644) : pas de fichier créé d'avance par un compte dans /run/winlux.
    tmp=$(mktemp "$out.XXXXXX") || return 1
    {
        if ! have "$ctl" || ! adapter_present || ! show=$(query show 2>/dev/null) || ! printf '%s\n' "$show" | grep -q '^Controller '; then
            printf 'present=0\npowered=0\ndiscovering=0\nconnected=0\n'
        else
            printf 'present=1\n'
            printf 'adapter=%s\n' "$(printf '%s\n' "$show" | sed -n 's/^[[:space:]]*Alias: //p' | head -n 1 | clean)"
            powered=0; printf '%s\n' "$show" | grep -q 'Powered: yes' && powered=1
            discovering=0; printf '%s\n' "$show" | grep -q 'Discovering: yes' && discovering=1
            discoverable=0; printf '%s\n' "$show" | grep -q 'Discoverable: yes' && discoverable=1
            printf 'powered=%s\ndiscovering=%s\ndiscoverable=%s\n' "$powered" "$discovering" "$discoverable"
            connected=0
            for mac in $(query devices 2>/dev/null | awk '$1 == "Device" { print $2 }' | head -n 12); do
                valid_mac "$mac" || continue
                info=$(query info "$mac" 2>/dev/null) || continue
                name=$(printf '%s\n' "$info" | sed -n 's/^[[:space:]]*Name: //p' | head -n 1 | clean)
                test -n "$name" || name=$mac
                icon=$(printf '%s\n' "$info" | sed -n 's/^[[:space:]]*Icon: //p' | head -n 1)
                paired=0; printf '%s\n' "$info" | grep -q 'Paired: yes' && paired=1
                conn=0; printf '%s\n' "$info" | grep -q 'Connected: yes' && conn=1
                connected=$((connected + conn))
                printf 'device=%s|%s|%s|%s|%s\n' "$mac" "$name" "$(kind_of "$icon")" "$paired" "$conn"
            done
            printf 'connected=%s\n' "$connected"
        fi
    } > "$tmp"
    chmod 644 "$tmp"
    mv "$tmp" "$out"
}

connected_check() {
    if query info "$1" 2>/dev/null | grep -q 'Connected: yes'; then return 0; fi
    echo "L'appareil est appairé mais ne s'est pas connecté. Rallumez-le ou rapprochez-le, puis cliquez sur « Connecter »." >&2
    return 1
}

action=${1:-status}
mac=${2:-}
case "$action" in
    status) status; exit 0 ;;
    pair|connect|disconnect|remove)
        valid_mac "$mac" || { echo "Adresse Bluetooth invalide : $mac" >&2; exit 1; } ;;
esac
have "$ctl" || { echo 'BlueZ (bluetoothctl) non installe' >&2; exit 1; }
rc=0
case "$action" in
    on)
        # rfkill est dans /usr/sbin, absent du PATH de certains comptes.
        for tool in rfkill /usr/sbin/rfkill; do
            if have "$tool"; then "$tool" unblock bluetooth 2>/dev/null || true; break; fi
        done
        "$ctl" power on || rc=$? ;;
    off) "$ctl" power off || rc=$? ;;
    scan)
        "$ctl" power on >/dev/null 2>&1 || true
        "$ctl" --timeout "${WINLUX_BLUETOOTH_SCAN_SECONDS:-8}" scan on || rc=$? ;;
    pair)
        # Agent « NoInputNoOutput » : appairage simple (casques, manettes,
        # souris). Un clavier qui exige un code reste à appairer à la main.
        # Sortie de bluetoothctl (codes de couleur, « Attempting… ») gardée
        # hors du message montré par les Paramètres.
        "$ctl" --agent NoInputNoOutput --timeout 25 pair "$mac" >/dev/null 2>&1 || rc=$?
        # bluetoothctl sort avec 0 quand le délai expire sans réponse de
        # l'appareil : seul « Paired: yes » prouve l'appairage (Forgejo #170).
        if test "$rc" != 0 || ! query info "$mac" 2>/dev/null | grep -q 'Paired: yes'; then
            echo "L'appairage n'a pas abouti : l'appareil n'a pas répondu. Vérifiez qu'il est allumé, proche et en mode appairage, puis relancez la recherche." >&2
            rc=1
        fi
        if test "$rc" = 0; then
            "$ctl" trust "$mac" || true
            "$ctl" --timeout 15 connect "$mac" >/dev/null 2>&1 || true
            connected_check "$mac" || rc=1
        fi ;;
    connect)
        "$ctl" --timeout 15 connect "$mac" >/dev/null 2>&1 || true
        connected_check "$mac" || rc=1 ;;
    disconnect) "$ctl" disconnect "$mac" || rc=$? ;;
    remove) "$ctl" remove "$mac" || rc=$? ;;
    *) echo "Action Bluetooth inconnue : $action" >&2; exit 1 ;;
esac
status
exit "$rc"
