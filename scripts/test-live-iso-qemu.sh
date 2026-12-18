#!/bin/sh
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
iso=${1:-"$root/build/winlux-live-test.iso"}
mode=${2:-bios}
# Borne sous TCG (#3427) : les validations réussies prennent 159 à 178 s
# en bios, 162 à 178 s en uefi (runs du 23 novembre) ; 180 s ne laissait
# que 2 s de marge et le hasard du runner décidait de la release. 300 s,
# soit environ 70 % de marge ; la durée de chaque passage est journalisée.
timeout_seconds=${WINLUX_QEMU_TIMEOUT:-300}
log=${WINLUX_QEMU_LOG:-"$root/build/qemu-$mode.log"}

command -v qemu-system-x86_64 >/dev/null 2>&1 || {
    echo "qemu-system-x86_64 est requis" >&2
    exit 1
}
command -v timeout >/dev/null 2>&1 || { echo "timeout est requis" >&2; exit 1; }
test -f "$iso" || { echo "ISO absente : $iso" >&2; exit 1; }
mkdir -p "$(dirname -- "$log")"

# bios prend KVM quand le runner l'offre, comme test-browsers-vm.sh et
# test-install-vm-guest.sh (#3317) : en TCG, il mangeait 141 à 179 s des
# 180 s de budget ; en KVM, 46 s. uefi reste en TCG (126 s) : sous KVM,
# OVMF est resté muet 180 s sur une passe sur deux (run 45112741426).
# uefi32 reste en TCG pour #3199.
accel=tcg
if test "$mode" = bios && test -r /dev/kvm && test -w /dev/kvm; then accel=kvm; fi
accel=${WINLUX_QEMU_ACCEL:-$accel}
case "$accel" in kvm|tcg) ;; *) echo "accélérateur invalide : $accel" >&2; exit 1 ;; esac

set -- qemu-system-x86_64 \
    -m "${WINLUX_QEMU_MEMORY:-2048}" \
    -smp "${WINLUX_QEMU_CPUS:-2}" -cpu "${WINLUX_QEMU_CPU:-max}" \
    -accel "$accel" \
    -display none \
    -nic none \
    -monitor none \
    -serial stdio \
    -no-reboot \
    -cdrom "$iso"

case "$mode" in
    bios) ;;
    uefi|uefi32)
        if test "$mode" = uefi32; then
            # Processeur 64 bits, micrologiciel UEFI 32 bits (tablettes Atom) : BOOTIA32.EFI.
            ovmf=${WINLUX_OVMF32:-/usr/share/OVMF/OVMF32_CODE_4M.fd}
            ovmf_vars=${WINLUX_OVMF32_VARS:-/usr/share/OVMF/OVMF32_VARS_4M.fd}
        else
            ovmf=${WINLUX_OVMF:-/usr/share/OVMF/OVMF_CODE_4M.fd}
            ovmf_vars=${WINLUX_OVMF_VARS:-/usr/share/OVMF/OVMF_VARS_4M.fd}
        fi
        test -r "$ovmf" || {
            echo "firmware UEFI absent ou illisible : $ovmf" >&2
            exit 1
        }
        test -r "$ovmf_vars" || {
            echo "variables UEFI absentes ou illisibles : $ovmf_vars" >&2
            exit 1
        }
        vars_copy="$root/build/OVMF_VARS_4M.$mode.test.fd"
        cp "$ovmf_vars" "$vars_copy"
        set -- "$@" \
            -machine q35 \
            -drive "if=pflash,format=raw,unit=0,readonly=on,file=$ovmf" \
            -drive "if=pflash,format=raw,unit=1,file=$vars_copy"
        ;;
    *)
        echo "mode inconnu : $mode (attendu : bios, uefi ou uefi32)" >&2
        exit 1
        ;;
esac

echo "Test QEMU $mode de $iso"
# Diagnostic de #3199 (panique uefi32 en CI, jamais vue en QEMU 8.2) : version
# de QEMU et processeur émulé réellement utilisés. À retirer avec le diagnostic.
echo "QEMU : $(qemu-system-x86_64 --version | head -n 1) ; -cpu ${WINLUX_QEMU_CPU:-max} ; -accel $accel"
started=$(date +%s)
set +e
# Select GRUB's diagnostic hotkey while the hidden menu is waiting. Repeating
# covers BIOS and slower UEFI firmware without changing the delivered ISO;
# every 0.1 s so a key always lands inside GRUB's short countdown.
(
    for attempt in $(seq 1 400); do printf d || exit 0; sleep 0.1; done
) | timeout "$timeout_seconds" "$@" >"$log" 2>&1
qemu_status=$?
set -e
echo "Démarrage QEMU $mode ($accel) : $(( $(date +%s) - started )) s sur $timeout_seconds s de budget"

if [ "$qemu_status" -ne 0 ]; then
    echo "QEMU a échoué (code $qemu_status), journal : $log" >&2
    tail -100 "$log" >&2
    exit 1
fi

for marker in \
    WINLUX_LIVE_SEQUENTIAL_EXIT=0 \
    WINLUX_LIVE_PARALLEL_EXIT=0 \
    WINLUX_LIVE_X11_EXIT=0 \
    WINLUX_LIVE_RESULT=0
do
    if ! grep -q "$marker" "$log"; then
        echo "marqueur absent : $marker (journal : $log)" >&2
        grep -A20 'WINLUX_LIVE_TERMINAL_FAILED' "$log" >&2 || true
        tail -100 "$log" >&2
        exit 1
    fi
done

grep -a "WINLUX_LIVE_TERMINAL_TIME=" "$log" || true
echo "ISO validée sous QEMU ($mode), journal : $log"
