#!/bin/sh
set -eu
project=$(CDPATH= cd -- "$(dirname "$0")/.." && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/winlux-control-test.XXXXXX")
trap 'rm -rf "$work"' EXIT HUP INT TERM
mkdir -p "$work/bin" "$work/root/etc/winlux" "$work/root/usr/share/winlux" "$work/root/proc/bus/input" "$work/root/sys/class/power_supply/BAT0"
export WINLUX_CONTROL_ROOT="$work/root"
export WINLUX_CONTROL_TEST_LOG="$work/commands"
export PATH="$work/bin:$PATH"
printf 'XKB_LAYOUT=fr\nTAP_TO_CLICK=0\n' > "$work/root/etc/winlux/input.conf"
printf 'v-test\n' > "$work/root/usr/share/winlux/version"
printf '84\n' > "$work/root/sys/class/power_supply/BAT0/capacity"
printf 'Charging\n' > "$work/root/sys/class/power_supply/BAT0/status"
# Le noyau donne toujours le type d'une source d'alimentation (#1304).
printf 'Battery\n' > "$work/root/sys/class/power_supply/BAT0/type"
printf 'N: Name="Tablet"\nN: Name="Keyboard"\n' > "$work/root/proc/bus/input/devices"
printf '/dev/vda / ext4 rw 0 0\n' > "$work/root/proc/mounts"
cat > "$work/bin/ip" <<'MOCK'
#!/bin/sh
case "$*" in
  '-4 route show default') echo 'default via 10.0.2.2 dev eth0' ;;
  '-4 -o addr show dev eth0') echo '2: eth0 inet 10.0.2.15/24 brd 10.0.2.255 scope global eth0' ;;
esac
MOCK
cat > "$work/bin/wpctl" <<'MOCK'
#!/bin/sh
case "$1" in get-volume) echo 'Volume: 0.45' ;; inspect) printf '%b' "${WINLUX_TEST_SOURCE:-}" ;; *) printf 'wpctl %s\n' "$*" >> "$WINLUX_CONTROL_TEST_LOG" ;; esac
MOCK
cat > "$work/bin/setxkbmap" <<'MOCK'
#!/bin/sh
test "${WINLUX_TEST_KEYBOARD_FAIL:-0}" != 1 || exit 1
printf 'setxkbmap %s\n' "$*" >> "$WINLUX_CONTROL_TEST_LOG"
MOCK
cat > "$work/bin/xinput" <<'MOCK'
#!/bin/sh
case "$1" in --list) echo 12 ;; list-props) printf 'libinput Tapping Enabled (100): 0\nlibinput Accel Speed (101): 0\n' ;; set-prop) printf 'xinput %s\n' "$*" >> "$WINLUX_CONTROL_TEST_LOG" ;; esac
MOCK
cat > "$work/bin/winlux-update" <<'MOCK'
#!/bin/sh
case "$*" in --busy) test "${WINLUX_TEST_BUSY:-0}" = 1 ;; '--auto status') echo enabled ;; --list) echo 'desktop v1 -> v2' ;; *) printf 'update %s\n' "$*" >> "$WINLUX_CONTROL_TEST_LOG"; echo 'Update complete' ;; esac
MOCK
cat > "$work/bin/winlux-network" <<'MOCK'
#!/bin/sh
printf 'network %s\n' "$*" >> "$WINLUX_CONTROL_TEST_LOG"
MOCK
cat > "$work/bin/apt-get" <<'MOCK'
#!/bin/sh
case "$*" in
  '-s -q upgrade') echo 'Inst libfoo1 [1.0-1] (1.0-2 Ubuntu:26.04/resolute-updates [amd64])' ;;
  *) printf 'apt-get %s\n' "$*" >> "$WINLUX_CONTROL_TEST_LOG" ;;
esac
MOCK
cat > "$work/bin/id" <<'MOCK'
#!/bin/sh
echo 0
MOCK
printf '#!/bin/sh\nexec sh "%s/scripts/winlux-sysupdate.sh" "$@"\n' "$project" > "$work/bin/winlux-sysupdate"
cat > "$work/bin/bluetoothctl" <<'MOCK'
#!/bin/sh
state="$WINLUX_CONTROL_ROOT/bt-powered"
case "$*" in
  show) printf 'Controller 00:11:22:33:44:55 (public)\n\tAlias: winlux-vm\n\tPowered: %s\n\tDiscovering: no\n' "$(cat "$state" 2>/dev/null || echo no)" ;;
  devices) printf 'Device AA:BB:CC:DD:EE:01 Casque|Test\nDevice AA:BB:CC:DD:EE:02 Souris\n' ;;
  'info AA:BB:CC:DD:EE:01') printf '\tName: Casque|Test\n\tIcon: audio-headset\n\tPaired: yes\n\tConnected: yes\n' ;;
  'info AA:BB:CC:DD:EE:02') printf '\tName: Souris\n\tIcon: input-mouse\n\tPaired: %s\n\tConnected: %s\n' \
      "$(test -e "$WINLUX_CONTROL_ROOT/bt-paired-02" && echo yes || echo no)" \
      "$(test -e "$WINLUX_CONTROL_ROOT/bt-connected-02" && echo yes || echo no)" ;;
  'info AA:BB:CC:DD:EE:03') printf '\tName: Clavier\n\tIcon: input-keyboard\n\tPaired: no\n\tConnected: no\n' ;;
  *'pair AA:BB:CC:DD:EE:02') : > "$WINLUX_CONTROL_ROOT/bt-paired-02"; printf 'bluetoothctl %s\n' "$*" >> "$WINLUX_CONTROL_TEST_LOG" ;;
  *'connect AA:BB:CC:DD:EE:02') : > "$WINLUX_CONTROL_ROOT/bt-connected-02"; printf 'bluetoothctl %s\n' "$*" >> "$WINLUX_CONTROL_TEST_LOG" ;;
  'power on') echo yes > "$state" ;;
  'power off') echo no > "$state" ;;
  *) printf 'bluetoothctl %s\n' "$*" >> "$WINLUX_CONTROL_TEST_LOG" ;;
esac
MOCK
printf '#!/bin/sh\nexec sh "%s/scripts/winlux-bluetooth.sh" "$@"\n' "$project" > "$work/bin/winlux-bluetooth"
printf 'H: Handlers=event5 js0\n' >> "$work/root/proc/bus/input/devices"
chmod 755 "$work/bin/"*
control() { sh "$project/scripts/winlux-control.sh" "$@"; }
control status
mkdir -p "$work/root/var/lib/winlux"
printf 'test-boot\n' > "$work/root/var/lib/winlux/pending-reboot"
control status
grep -qx 'update_action=reboot' "$work/root/run/winlux/control.txt"
rm "$work/root/var/lib/winlux/pending-reboot"
control status
grep -q '^network_connected=1$' "$work/root/run/winlux/control.txt"
grep -q '^network=eth0 10.0.2.15/24$' "$work/root/run/winlux/control.txt"
grep -q '^battery=84% Charging$' "$work/root/run/winlux/control.txt"
grep -q '^input_devices=2$' "$work/root/run/winlux/control.txt"
grep -q '^persistent=1$' "$work/root/run/winlux/control.txt"
grep -q '^version=v-test$' "$work/root/run/winlux/control.txt"
printf 'rootfs / rootfs rw 0 0\n' > "$work/root/proc/mounts"
control status
grep -q '^persistent=0$' "$work/root/run/winlux/control.txt"
grep -q '^audio=Volume: 0.45$' "$work/root/run/winlux/control.txt"
# Micro par défaut (#783) : le moniteur de la sortie factice n'est pas un micro.
WINLUX_TEST_SOURCE='id 34, type PipeWire:Interface:Node\n  * media.class = "Audio/Sink"\n  * node.description = "Dummy Output"\n' control status
grep -qx 'microphone=Aucun micro détecté' "$work/root/run/winlux/control.txt"
WINLUX_TEST_SOURCE='id 51, type PipeWire:Interface:Node\n  * media.class = "Audio/Source"\n  * node.description = "Micro USB"\n' control status
grep -qx 'microphone=Micro USB' "$work/root/run/winlux/control.txt"
control keyboard-us
control mouse-fast
grep -qx 'MOUSE_SPEED=75' "$work/root/etc/winlux/input.conf"
grep -qx 'xinput set-prop 12 libinput Accel Speed 0.5' "$work/commands"
grep -qx 'mouse_speed=75' "$work/root/run/winlux/control.txt"
control mouse-slow
grep -qx 'MOUSE_SPEED=25' "$work/root/etc/winlux/input.conf"
grep -q '^XKB_LAYOUT=us$' "$work/root/etc/winlux/input.conf"
grep -q '^setxkbmap -layout us$' "$work/commands"
if WINLUX_TEST_KEYBOARD_FAIL=1 control keyboard-fr; then echo 'ERROR: failed-layout accepted' >&2; exit 1; fi
grep -q '^XKB_LAYOUT=us$' "$work/root/etc/winlux/input.conf"
# Claviers proposés par l'installeur (#480) : acceptés aussi ensuite.
for layout in ch ca br; do
    control "keyboard-$layout"
    grep -q "^XKB_LAYOUT=$layout$" "$work/root/etc/winlux/input.conf"
    grep -q "^setxkbmap -layout $layout$" "$work/commands"
done
control keyboard-us
control tap-on
grep -q '^TAP_TO_CLICK=1$' "$work/root/etc/winlux/input.conf"
cat > "$work/bin/xfconf-query" <<'MOCK'
#!/bin/sh
printf 'xfconf %s\n' "$*" >> "$WINLUX_CONTROL_TEST_LOG"
case " $* " in *' -s '*) exit 0 ;; *) exit 1 ;; esac
MOCK
chmod 755 "$work/bin/xfconf-query"
# Alignement propre au compte (#32) : taskbar.conf du compte, jamais celui de
# la machine qui lance le test.
export XDG_CONFIG_HOME="$work/config"
control align-center
grep -qx 'ALIGN=center' "$work/config/winlux/taskbar.conf"
grep -qx 'TASKBAR_ALIGN=center' "$work/root/etc/winlux/preferences.conf"
control align-left
# La barre de Winlux (#799) relit taskbar.conf : plus rien n'est écrit dans xfconf.
if grep -q 'xfconf -c xfce4-panel' "$work/commands"; then echo 'ERROR: xfce4-panel still configured' >&2; exit 1; fi
grep -qx 'ALIGN=left' "$work/config/winlux/taskbar.conf"
control theme-light
grep -q '^TASKBAR_ALIGN=left$' "$work/root/etc/winlux/preferences.conf"
# Ouverture de session (WINLUX_ALIGN_RESTORE) : le choix du compte revient
# sans réécrire le réglage système, qui reste celui d'un autre compte.
printf 'STYLE=classic\nALIGN=center\nSEARCH=box\n' > "$work/config/winlux/taskbar.conf"
WINLUX_ALIGN_RESTORE=1 control align-center
grep -q '^TASKBAR_ALIGN=left$' "$work/root/etc/winlux/preferences.conf"
grep -qx 'ALIGN=center' "$work/config/winlux/taskbar.conf"
grep -qx 'STYLE=classic' "$work/config/winlux/taskbar.conf"
control status
grep -qx 'align=center' "$work/root/run/winlux/control.txt"
grep -q '^THEME=light$' "$work/root/etc/winlux/preferences.conf"
control network-renew
grep -q '^network restart$' "$work/commands"
control volume-down
grep -q '^wpctl set-volume @DEFAULT_AUDIO_SINK@ 5%-$' "$work/commands"
control update-check
grep -q '^desktop v1 -> v2$' "$work/root/run/winlux/updates.txt"
control update-apply
grep -q '^Update complete$' "$work/root/run/winlux/update.log"
grep -qx 'welcome_done=0' "$work/root/run/winlux/control.txt"
control welcome-done
grep -qx 'welcome_done=1' "$work/root/run/winlux/control.txt"
grep -qx 'welcome_step=0' "$work/root/run/winlux/control.txt"
control welcome-step-8
grep -qx 'welcome_step=8' "$work/root/run/winlux/control.txt"
control welcome-reset
grep -qx 'welcome_step=0' "$work/root/run/winlux/control.txt"
grep -qx 'welcome_done=0' "$work/root/run/winlux/control.txt"
grep -qx 'privacy_telemetry=off' "$work/root/run/winlux/control.txt"
grep -qx 'privacy_location=deny' "$work/root/run/winlux/control.txt"
grep -qx 'privacy_location_history=off' "$work/root/run/winlux/control.txt"
control privacy-microphone-deny
grep -qx 'MICROPHONE=deny' "$work/root/etc/winlux/privacy.conf"
grep -qx 'privacy_microphone=deny' "$work/root/run/winlux/control.txt"
# Contrôle de compte annulé (#786) : code 199 transmis, aucun message d'échec.
cat > "$work/bin/winlux-accounts" <<'MOCK'
#!/bin/sh
echo "Opération annulée : confirmation d'un administrateur refusée." >&2
exit 199
MOCK
chmod +x "$work/bin/winlux-accounts"
set +e; control account-role alice admin < /dev/null; code=$?; set -e
test "$code" = 199
test -z "$(cat "$work/root/run/winlux/action.txt")"
# Verrouillage de l'ecran : etat reel de winlux-lock, delai, reveil, Windows+L.
printf 'root:root:winlux\n' > "$work/root/etc/winlux/users.conf"
cat > "$work/bin/winlux-lock" <<MOCK
#!/bin/sh
case "\$1" in now) printf 'lock now\n' >> "\$WINLUX_CONTROL_TEST_LOG" ;; *) WINLUX_SESSION_USER=root exec python3 -B "$project/scripts/winlux-lock.py" "\$@" ;; esac
MOCK
chmod 755 "$work/bin/winlux-lock"
control status
# #3454 : pas de verrouillage automatique par defaut.
grep -qx 'lock_after=0' "$work/root/run/winlux/control.txt"
grep -qx 'lock_on_resume=1' "$work/root/run/winlux/control.txt"
grep -qx 'lock_password=1' "$work/root/run/winlux/control.txt"
control lock-after-900
grep -qx 'LOCK_AFTER=900' "$work/root/etc/winlux/lock.conf"
grep -qx 'lock_after=900' "$work/root/run/winlux/control.txt"
control lock-resume-off
grep -qx 'lock_on_resume=0' "$work/root/run/winlux/control.txt"
if control lock-after-42 2>/dev/null; then echo 'delai de verrouillage invalide accepte' >&2; exit 1; fi
control lock-now
sleep 1
grep -qx 'lock now' "$work/commands"
grep -qx 'sysupdate_mode=manual' "$work/root/run/winlux/control.txt"
control sysupdate-mode-scheduled
grep -qx 'sysupdate_mode=scheduled' "$work/root/run/winlux/control.txt"
grep -qx 'update --auto disable' "$work/commands"
control sysupdate-hour-up
grep -qx 'sysupdate_hour=4' "$work/root/run/winlux/control.txt"
control sysupdate-day-next
grep -qx 'sysupdate_day=mon' "$work/root/run/winlux/control.txt"
control sysupdate-mode-auto
grep -qx 'update --auto enable' "$work/commands"
control sysupdate-check
grep -qx 'sysupdate_count=1' "$work/root/run/winlux/control.txt"
grep -qx 'libfoo1 1.0-1 -> 1.0-2' "$work/root/run/winlux/sysupdates.txt"
control sysupdate-apply
grep -q '^apt-get -q -y .* upgrade$' "$work/commands"
grep -qx 'sysupdate_count=0' "$work/root/run/winlux/control.txt"
touch "$work/root/etc/winlux/live-session"
if WINLUX_TEST_BUSY=1 control poweroff; then echo 'ERROR: shutdown allowed during update' >&2; exit 1; fi
if WINLUX_TEST_BUSY=1 control reboot; then echo 'ERROR: reboot allowed during update' >&2; exit 1; fi
if WINLUX_TEST_BUSY=1 control restart-session; then echo 'ERROR: session restart allowed during update' >&2; exit 1; fi
# Arrêt réel : winlux-power (écran d'arrêt puis signal à l'init), jamais le
# poweroff de systemd que l'image fournit et qui échoue sans systemd.
cat > "$work/bin/winlux-power-mock" <<'MOCK'
#!/bin/sh
printf 'winlux-power %s\n' "$*" >> "$WINLUX_CONTROL_TEST_LOG"
MOCK
chmod +x "$work/bin/winlux-power-mock"
WINLUX_POWER="$work/bin/winlux-power-mock" control poweroff
WINLUX_POWER="$work/bin/winlux-power-mock" control reboot
grep -qx 'winlux-power now poweroff' "$work/commands"
grep -qx 'winlux-power now reboot' "$work/commands"
rm "$work/root/etc/winlux/live-session"
if control reboot; then echo 'ERROR: refused-host-reboot failed' >&2; exit 1; fi
grep -q 'Arret reserve a Winlux' "$work/root/run/winlux/action.log"
# Système installé : l'arrêt passe aussi par winlux-power (bureau sous le compte).
touch "$work/root/etc/winlux/install-config.json"
WINLUX_POWER="$work/bin/winlux-power-mock" control reboot
rm "$work/root/etc/winlux/install-config.json"
if control 'keyboard-fr;reboot'; then echo 'ERROR: invalid-action failed' >&2; exit 1; fi
cat > "$work/bin/winlux" <<'MOCK'
#!/bin/sh
case "$1" in
  --cpu-report) printf 'cpu_count=4\ncap_governor=1\nprofiles=performance,powersave\ncap_hybrid=0\n' ;;
  --cpu-profile) test "$2" != balanced || { echo 'profil balanced indisponible' >&2; exit 1; }; printf 'cpu-profile %s %s\n' "$2" "$3" >> "$WINLUX_CONTROL_TEST_LOG" ;;
  --fan-daemon) printf 'fan-daemon %s\n' "$2" >> "$WINLUX_CONTROL_TEST_LOG" ;;
  --boot-time) printf 'boot_known=1\nboot_total_ms=8420\n' ;;
  --gamemode) printf 'game_mode=auto\ngame_active=0\n' ;;
esac
MOCK
chmod 755 "$work/bin/winlux"
control status
grep -qx 'cap_governor=1' "$work/root/run/winlux/cpu.txt"
grep -qx 'hybrid_policy=auto' "$work/root/run/winlux/cpu.txt"
grep -qx 'fan_curve=auto' "$work/root/run/winlux/cpu.txt"
grep -qx 'boot_total_ms=8420' "$work/root/run/winlux/cpu.txt"
grep -qx 'game_active=0' "$work/root/run/winlux/cpu.txt"
control game-mode-off
grep -qx 'GAME_MODE=off' "$work/root/etc/winlux/cpu.conf"
control game-mode-auto
grep -qx 'GAME_MODE=auto' "$work/root/etc/winlux/cpu.conf"
control cpu-profile-performance
grep -qx "cpu-profile performance $work/root" "$work/commands"
grep -qx 'CPU_PROFILE=performance' "$work/root/etc/winlux/cpu.conf"
if control cpu-profile-balanced; then echo 'ERROR: unavailable CPU profile accepted' >&2; exit 1; fi
grep -qx 'CPU_PROFILE=performance' "$work/root/etc/winlux/cpu.conf"
control cpu-hybrid-heavy
grep -qx 'hybrid_policy=heavy' "$work/root/run/winlux/cpu.txt"
if control 'cpu-hybrid-turbo'; then echo 'ERROR: invalid hybrid policy accepted' >&2; exit 1; fi
control cpu-fan-quiet
grep -qx 'FAN_CURVE=quiet' "$work/root/etc/winlux/cpu.conf"
for attempt in 1 2 3 4 5 6 7 8 9 10; do grep -q '^fan-daemon ' "$work/commands" && break; sleep 0.1; done
grep -qx "fan-daemon $work/root" "$work/commands"
control cpu-fan-auto
grep -qx 'fan_curve=auto' "$work/root/run/winlux/cpu.txt"
# Sans adaptateur, l'état ne doit jamais interroger bluetoothctl, qui
# attendrait bluetoothd sans fin (blocage du démarrage de session).
: > "$work/commands"
sh "$project/scripts/winlux-bluetooth.sh" status
grep -qx 'present=0' "$work/root/run/winlux/bluetooth.txt"
if grep -q '^bluetoothctl' "$work/commands"; then echo 'ERROR: bluetoothctl queried without adapter' >&2; exit 1; fi
mkdir -p "$work/root/sys/class/bluetooth/hci0"
# Un bluetoothctl qui ne répond pas est abandonné après le délai.
mkdir -p "$work/hang"
printf '#!/bin/sh
exec sleep 60
' > "$work/hang/bluetoothctl"
chmod 755 "$work/hang/bluetoothctl"
started=$(date +%s)
PATH="$work/hang:$PATH" WINLUX_BLUETOOTH_QUERY_SECONDS=1 sh "$project/scripts/winlux-bluetooth.sh" status
test $(( $(date +%s) - started )) -lt 10
grep -qx 'present=0' "$work/root/run/winlux/bluetooth.txt"
control bluetooth-on
grep -qx 'bluetooth_present=1' "$work/root/run/winlux/control.txt"
grep -qx 'bluetooth_powered=1' "$work/root/run/winlux/control.txt"
grep -qx 'bluetooth_connected=1' "$work/root/run/winlux/control.txt"
grep -qx 'gamepads=1' "$work/root/run/winlux/control.txt"
grep -qx 'device=AA:BB:CC:DD:EE:01|CasqueTest|audio|1|1' "$work/root/run/winlux/bluetooth.txt"
grep -qx 'device=AA:BB:CC:DD:EE:02|Souris|souris|0|0' "$work/root/run/winlux/bluetooth.txt"
control bluetooth-pair AA:BB:CC:DD:EE:02
grep -q 'pair AA:BB:CC:DD:EE:02' "$work/commands"
grep -qx 'bluetoothctl trust AA:BB:CC:DD:EE:02' "$work/commands"
# Un appairage qui n'aboutit pas (délai dépassé, appareil hors de portée) :
# bluetoothctl sort avec 0, l'échec doit pourtant remonter (Forgejo #170).
if control bluetooth-pair AA:BB:CC:DD:EE:03; then echo 'ERROR: failed pairing reported as success' >&2; exit 1; fi
grep -q "appairage n'a pas abouti" "$work/root/run/winlux/action.log"
grep -qx 'Échec de l’opération. Le journal indique la cause.' "$work/root/run/winlux/action.txt"
control bluetooth-disconnect AA:BB:CC:DD:EE:01
grep -qx 'bluetoothctl disconnect AA:BB:CC:DD:EE:01' "$work/commands"
if control bluetooth-remove 'AA;reboot'; then echo 'ERROR: invalid Bluetooth address accepted' >&2; exit 1; fi
control bluetooth-off
grep -qx 'bluetooth_powered=0' "$work/root/run/winlux/control.txt"
# Alimentation : les boutons des Parametres pilotent le runtime reel.
runtime="$project/target/release/winlux"
test -x "$runtime" || runtime="$project/target/debug/winlux"
if test -x "$runtime"; then
    ln -sf "$runtime" "$work/bin/winlux"
    printf 'Battery\n' > "$work/root/sys/class/power_supply/BAT0/type"
    mkdir -p "$work/root/sys/class/backlight/acpi_video0"
    printf '255\n' > "$work/root/sys/class/backlight/acpi_video0/max_brightness"
    printf '255\n' > "$work/root/sys/class/backlight/acpi_video0/brightness"
    control power-profile-saver
    grep -qx 'PROFILE=saver' "$work/root/etc/winlux/power.conf"
    grep -qx 'power_profile=saver' "$work/root/run/winlux/control.txt"
    grep -qx 'power_percent=84' "$work/root/run/winlux/control.txt"
    grep -qx 'power_state=charging' "$work/root/run/winlux/power.txt"
    # #3454 : capot par defaut = ecran eteint ; l'action suivante est « Ne rien faire ».
    control power-lid
    grep -qx 'LID=nothing' "$work/root/etc/winlux/power.conf"
    # #3454 : ecran sur batterie « Jamais » par defaut ; le delai suivant est 1 min.
    control power-screen-dc
    grep -qx 'SCREEN_DC=60' "$work/root/etc/winlux/power.conf"
    control power-brightness-down
    grep -qx 'BRIGHTNESS=70' "$work/root/etc/winlux/power.conf"
    # 70 % reduits a 49 % par le mode economie : 125/255.
    grep -qx '125' "$work/root/sys/class/backlight/acpi_video0/brightness"
    if control power-hibernate; then echo 'veille prolongee acceptee sans zone de reprise' >&2; exit 1; fi
    grep -q 'Veille prolong' "$work/root/run/winlux/action.log"
    rm "$work/bin/winlux"
else
    echo 'runtime absent : commandes d alimentation non verifiees' >&2
fi
# GPU : seuls des jetons simples atteignent le runtime, qui revalide.
cat > "$work/bin/winlux" <<'MOCK'
#!/bin/sh
printf 'winlux %s\n' "$*" >> "$WINLUX_CONTROL_TEST_LOG"
MOCK
chmod 755 "$work/bin/winlux"
control gpu-set card1 power-limit 200
grep -qx 'winlux --gpu-set card1 power-limit 200' "$work/commands"
control gpu-set card0 perf auto
grep -qx 'winlux --gpu-set card0 perf auto' "$work/commands"
if control gpu-set ../card0 perf auto; then echo 'ERROR: gpu card path accepted' >&2; exit 1; fi
if control gpu-set card0 fan 100; then echo 'ERROR: unknown gpu setting accepted' >&2; exit 1; fi
if control gpu-set card0 perf 'high;reboot'; then echo 'ERROR: gpu value injection accepted' >&2; exit 1; fi
test "$(grep -c '^winlux --gpu-set' "$work/commands")" = 2
# Overlay : désactivé par défaut, réglages persistés et relus par le statut.
grep -qx 'overlay_enabled=0' "$work/root/run/winlux/control.txt"
grep -qx 'overlay_fps=1' "$work/root/run/winlux/control.txt"
control overlay-on
control overlay-key-alt-f12
control overlay-pos-bottom-right
control overlay-cpu-off
control overlay-auto-on
grep -qx 'OVERLAY_ENABLED=1' "$work/root/etc/winlux/overlay.conf"
grep -qx 'OVERLAY_HOTKEY=alt-f12' "$work/root/etc/winlux/overlay.conf"
grep -qx 'OVERLAY_POSITION=bottom-right' "$work/root/etc/winlux/overlay.conf"
grep -qx 'OVERLAY_CPU=0' "$work/root/etc/winlux/overlay.conf"
grep -qx 'OVERLAY_AUTOSHOW=1' "$work/root/etc/winlux/overlay.conf"
test "$(stat -c %a "$work/root/etc/winlux/overlay.conf")" = 644
grep -qx 'overlay_enabled=1' "$work/root/run/winlux/control.txt"
grep -qx 'overlay_cpu=0' "$work/root/run/winlux/control.txt"
grep -qx 'overlay_hotkey=alt-f12' "$work/root/run/winlux/control.txt"
control overlay-off
grep -qx 'OVERLAY_ENABLED=0' "$work/root/etc/winlux/overlay.conf"
if control overlay-key-f13; then echo 'ERROR: unknown overlay hotkey accepted' >&2; exit 1; fi
# Relevés en lecture seule ouverts par les pages des Paramètres (#780) :
# ni « Opération terminée. » ni journal d'action écrasé, même en échec.
cat > "$work/bin/winlux-share" <<'MOCK'
#!/bin/sh
echo "share $*"
test "${WINLUX_TEST_SHARE_FAIL:-0}" != 1
MOCK
chmod +x "$work/bin/winlux-share"
control overlay-off
test "$(cat "$work/root/run/winlux/action.txt")" = 'Opération terminée.'
printf 'dernier journal\n' > "$work/root/run/winlux/action.log"
printf 'avant\n' > "$work/root/run/winlux/action.txt"
control share-status
test "$(cat "$work/root/run/winlux/action.txt")" = avant
grep -qx 'dernier journal' "$work/root/run/winlux/action.log"
grep -qx 'share status' "$work/root/run/winlux/probe.log"
if WINLUX_TEST_SHARE_FAIL=1 control share-status; then echo 'ERROR: failed probe reported success' >&2; exit 1; fi
test "$(cat "$work/root/run/winlux/action.txt")" = avant
# Page Sauvegarde : le relevé des disques (backup-drives) est muet lui aussi.
cat > "$work/bin/winlux-backup" <<'MOCK'
#!/bin/sh
echo "backup $*"
MOCK
chmod +x "$work/bin/winlux-backup"
control backup-drives
test "$(cat "$work/root/run/winlux/action.txt")" = avant
grep -qx 'backup drives' "$work/root/run/winlux/probe.log"
# winlux-prime-run : exporte uniquement des variables sûres, puis exécute.
cat > "$work/bin/winlux" <<'MOCK'
#!/bin/sh
case "$*" in
  '--gpu-env dedicated') printf 'DRI_PRIME=pci-0000_03_00_0\nBAD LINE=1\nPATH=$(id)\n' ;;
  '--gpu-env integrated') printf 'DRI_PRIME=pci-0000_00_02_0\n' ;;
esac
MOCK
test "$(sh "$project/scripts/winlux-prime-run.sh" sh -c 'printf %s "$DRI_PRIME"')" = pci-0000_03_00_0
test "$(sh "$project/scripts/winlux-prime-run.sh" --integrated sh -c 'printf %s "$DRI_PRIME"')" = pci-0000_00_02_0
test "$(sh "$project/scripts/winlux-prime-run.sh" sh -c 'printf %s "$PATH"')" = "$PATH"
echo 'OK: control telemetry, Bluetooth, keyboard, touchpad, preferences, actions, update journal, system updates, privacy, lock screen, welcome, host protection, CPU, power, GPU, overlay, prime-run'
