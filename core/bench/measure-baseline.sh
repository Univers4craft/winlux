#!/bin/sh
# Winlux baseline measurement (CORE-0.6, reused by CORE-2.9 and phase 12).
#
#   sh measure-baseline.sh [IDLE_SECONDS] [REPEAT]
#
# Run inside the measured system, in the desktop session of the installed
# account, after the desktop has settled (protocol: core/bench/README.md).
# Prints "key=value" lines and a few tables on stdout; changes nothing on
# the system except starting and closing the timed applications.
set -u
idle=${1:-60}
repeat=${2:-3}
export DISPLAY=${DISPLAY:-:0}
# Decimal point in awk and printf, whatever the session language.
export LC_NUMERIC=C
# BusyBox date has no %N: milliseconds from /proc/uptime (10 ms resolution).
now_ms() { awk '{ printf "%d", $1 * 1000 }' /proc/uptime; }
section() { printf '\n## %s\n' "$1"; }

section system
echo "date=$(date -u +%Y-%m-%dT%H:%M:%SZ)"
echo "winlux_version=$(cat /usr/share/winlux/version 2>/dev/null)"
echo "kernel=$(uname -r)"
echo "apt_base=$(cat /usr/share/winlux/apt-base 2>/dev/null)"
echo "cpus=$(nproc)"
echo "uptime_s=$(cut -d' ' -f1 /proc/uptime)"
echo "root_mode=$(awk '$2 == "/" { print $3; exit }' /proc/mounts)"

section boot
cat /run/winlux/boot-times 2>/dev/null
winlux --boot-time 2>/dev/null | grep -E '^boot_(total_ms|phases|slowest|previous_ms|best_ms)=' || true

# CPU at rest: whole-system busy share and the processes that used CPU,
# over the same window. Nothing else is started meanwhile.
section cpu_idle
snap_procs() {
    for stat in /proc/[0-9]*/stat; do
        { read -r line <"$stat"; } 2>/dev/null || continue
        pid=${line%% *}; rest=${line##*) }
        set -- $rest
        printf '%s %s %s\n' "$pid" "$(( ${12} + ${13} ))" "$(tr -d '\n' <"/proc/$pid/comm" 2>/dev/null)"
    done
}
read -r _ u1 n1 s1 i1 w1 q1 sq1 st1 _ </proc/stat
snap_procs >/var/tmp/wlx-cpu-a
sleep "$idle"
read -r _ u2 n2 s2 i2 w2 q2 sq2 st2 _ </proc/stat
snap_procs >/var/tmp/wlx-cpu-b
busy=$(( (u2+n2+s2+q2+sq2+st2) - (u1+n1+s1+q1+sq1+st1) ))
total=$(( busy + (i2+w2) - (i1+w1) ))
echo "window_s=$idle"
awk -v b="$busy" -v t="$total" 'BEGIN { printf "cpu_busy_percent=%.2f\n", (t ? 100*b/t : 0) }'
hz=$(getconf CLK_TCK)
echo "top_cpu_processes (ticks over the window, ${hz} ticks = 1 CPU second):"
awk 'NR == FNR { a[$1] = $2; next } ($1 in a) && $2 - a[$1] > 0 { d = $2 - a[$1]; $2 = ""; print d, $0 }' \
    /var/tmp/wlx-cpu-a /var/tmp/wlx-cpu-b | sort -rn | head -12
rm -f /var/tmp/wlx-cpu-a /var/tmp/wlx-cpu-b

section memory
awk '/^(MemTotal|MemFree|MemAvailable|Buffers|Cached|SReclaimable|Shmem|SwapTotal|SwapFree):/ { printf "%s_mib=%d\n", substr($1, 1, length($1)-1), $2/1024 }' /proc/meminfo
awk '/^MemTotal:/ { t=$2 } /^MemAvailable:/ { a=$2 } END { printf "used_mib=%d   # MemTotal - MemAvailable\n", (t-a)/1024 }' /proc/meminfo
free -m
echo "top_rss_processes (KiB):"
ps -eo rss=,user=,comm= --sort=-rss | head -15

section processes
all=$(ls -d /proc/[0-9]* | wc -l)
kthreads=$(ps -eo ppid=,pid= | awk '$1 == 2 || $2 == 2' | wc -l)
echo "processes_total=$all"
echo "kernel_threads=$kthreads"
echo "user_space_processes=$((all - kthreads))"
echo "root_processes=$(ps -eo user=,ppid= | awk '$1 == "root" && $2 != 2' | wc -l)"
echo "daemons (user space, not in the desktop account):"
ps -eo user=,ppid=,comm= | awk '$2 != 2 && $1 != ENVIRON["USER"] { print $1, $3 }' | sort | uniq -c | sort -rn
echo "services_started_by_shim=$(ls /run/winlux/services 2>/dev/null | tr '\n' ' ')"

section disk
df -B1M --output=source,fstype,size,used,avail,target / /home /boot 2>/dev/null | awk '!seen[$0]++'
echo "dpkg_installed_mib=$(dpkg-query -W -f='${Installed-Size}\n' 2>/dev/null | awk '{ s += $1 } END { printf "%d", s/1024 }')"
echo "dpkg_packages=$(dpkg-query -W -f='${db:Status-Abbrev}\n' 2>/dev/null | grep -c '^ii')"

# Time from launch to a new visible top-level window (xdotool), then close.
section launch
launch() {
    label=$1; shift
    i=1
    while test "$i" -le "$repeat"; do
        xdotool search --onlyvisible --name '.' 2>/dev/null | sort >/var/tmp/wlx-win-a
        start=$(now_ms)
        "$@" >/dev/null 2>&1 &
        pid=$!
        win=
        while test $(( $(now_ms) - start )) -lt 20000; do
            xdotool search --onlyvisible --name '.' 2>/dev/null | sort >/var/tmp/wlx-win-b
            win=$(comm -13 /var/tmp/wlx-win-a /var/tmp/wlx-win-b)
            test -n "$win" && break
            sleep 0.02
        done
        if test -n "$win"; then
            echo "launch_ms $label run=$i $(( $(now_ms) - start ))"
        else
            echo "launch_ms $label run=$i timeout"
        fi
        sleep 1.5
        for w in $win; do xdotool windowclose "$w" 2>/dev/null || xdotool windowkill "$w" 2>/dev/null; done
        sleep 1
        kill "$pid" 2>/dev/null
        sleep 1
        i=$((i + 1))
    done
}
launch linux-mousepad mousepad
launch linux-thunar thunar "$HOME"
tests=/opt/winlux/tests
test -f "$tests/gui_demo.exe" && launch windows-gui_demo winlux "$tests/gui_demo.exe"
test -f "$tests/calc.exe" && launch windows-calc winlux "$tests/calc.exe"

# Runtime: wall time of console programs (process start to exit).
section runtime
run_timed() {
    label=$1; shift
    i=1
    while test "$i" -le "$repeat"; do
        start=$(now_ms)
        "$@" >/dev/null 2>&1
        code=$?
        echo "run_ms $label run=$i $(( $(now_ms) - start )) exit=$code"
        i=$((i + 1))
    done
}
test -f "$tests/hello.exe" && run_timed windows-hello winlux "$tests/hello.exe"
# hello32 checks its environment like scripts/test-wow32.sh does.
test -f "$tests/hello32.exe" && run_timed windows-hello32 env WINLUX_WOW32_TEST=ok winlux "$tests/hello32.exe" argument-de-test
test -f "$tests/crt_suite.exe" && run_timed windows-crt_suite winlux "$tests/crt_suite.exe"
echo
echo "measure_done=1"
