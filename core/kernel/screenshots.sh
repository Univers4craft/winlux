#!/bin/sh
# Screenshots of a live ISO booting normally (no diagnostic key), in BIOS,
# UEFI and 32-bit UEFI, to show the image running on the Winlux kernel.
#
#   sh core/kernel/screenshots.sh ISO OUT_DIR [SECONDS...]
#
# For each firmware, QEMU boots the ISO's default entry and the screen is
# saved at each given time after start (default: 15 40 90 150 s) as
# OUT_DIR/<mode>-<seconds>s.png, with the serial log next to them. Only
# looks: pass/fail stays with scripts/test-live-iso-qemu.sh.
set -eu
iso=$1
out=$2
shift 2
times=${*:-15 40 90 150}
test -f "$iso" || { echo "ISO not found: $iso" >&2; exit 1; }
mkdir -p "$out"
accel=tcg
if test -r /dev/kvm && test -w /dev/kvm; then accel=kvm; fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

hmp() {
    # One human-monitor command over the unix socket.
    python3 -I - "$1" "$2" <<'PY'
import socket, sys, time
s = socket.socket(socket.AF_UNIX)
s.connect(sys.argv[1])
s.settimeout(5)
time.sleep(0.2)
try:
    s.recv(65536)
except OSError:
    pass
s.sendall((sys.argv[2] + "\n").encode())
time.sleep(1.0)
s.close()
PY
}

for mode in bios uefi uefi32; do
    set -- qemu-system-x86_64 -m 4096 -smp 2 -cpu max -accel "$accel" \
        -display none -vga std -nic none -no-reboot \
        -monitor "unix:$work/mon.sock,server,nowait" \
        -serial "file:$out/$mode-serial.log" -cdrom "$iso"
    case $mode in
        uefi) code=${WINLUX_OVMF:-/usr/share/OVMF/OVMF_CODE_4M.fd}; vars=${WINLUX_OVMF_VARS:-/usr/share/OVMF/OVMF_VARS_4M.fd} ;;
        uefi32) code=${WINLUX_OVMF32:-/usr/share/OVMF/OVMF32_CODE_4M.fd}; vars=${WINLUX_OVMF32_VARS:-/usr/share/OVMF/OVMF32_VARS_4M.fd} ;;
    esac
    if test "$mode" != bios; then
        cp "$vars" "$work/vars.fd"
        set -- "$@" -machine q35 -drive "if=pflash,format=raw,unit=0,readonly=on,file=$code" \
            -drive "if=pflash,format=raw,unit=1,file=$work/vars.fd"
    fi
    rm -f "$work/mon.sock"
    "$@" &
    qemu=$!
    start=$(date +%s)
    for t in $times; do
        while test $(( $(date +%s) - start )) -lt "$t"; do
            kill -0 "$qemu" 2>/dev/null || break 2
            sleep 1
        done
        hmp "$work/mon.sock" "screendump $work/shot.ppm" || true
        if test -s "$work/shot.ppm"; then
            ffmpeg -hide_banner -loglevel error -y -i "$work/shot.ppm" "$out/$mode-${t}s.png" || true
            rm -f "$work/shot.ppm"
        fi
    done
    kill "$qemu" 2>/dev/null || true
    wait "$qemu" 2>/dev/null || true
    echo "$mode: $(ls "$out" | grep -c "^$mode-.*png$") screenshots, kernel $(grep -ao 'Linux version [^ ]*' "$out/$mode-serial.log" | head -1)"
done
