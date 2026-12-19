#!/bin/sh
# Corrupted-PE robustness corpus (runtime/src/robustesse/pe_abime.rs).
#
#   sh scripts/pe-abime.sh corpus <dir> [seed] [cases]
#       On the build machine: writes one .exe per case plus index.tsv,
#       generated from a fixed seed (default: the one in pe_abime.rs).
#
#   sh scripts/pe-abime.sh repro <dir>
#       On the build machine: writes the reproduction files of the defects
#       found so far (#352, #354, #361); once fixed, each .exe exits with 0.
#
#   sh scripts/pe-abime.sh rejouer <dir> [winlux binary]
#       In the test VM: launches every .exe of <dir> with the real
#       winlux, one at a time, each in its own HOME, journal and exit-code
#       file, and writes <dir>/resultats.tsv. Expected for every case: the
#       program runs (exit 0) or is refused with a message; never a crash
#       (signal, Windows exception code, crash.log), a hang or a process
#       left behind. Exit status 1 if any case fails.
#
# Run "rejouer" in a VM only: corrupted images are untrusted input.
set -eu

usage() {
    sed -n '2,19p' "$0" >&2
    exit 2
}

mode=${1:-}
dir=${2:-}
test -n "$mode" && test -n "$dir" || usage

case $mode in
corpus)
    root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
    mkdir -p "$dir"
    dir=$(CDPATH= cd -- "$dir" && pwd)
    if test -n "${3:-}"; then export WINLUX_PE_GRAINE="$3"; fi
    if test -n "${4:-}"; then export WINLUX_PE_CAS="$4"; fi
    cd "$root"
    WINLUX_PE_CORPUS="$dir" cargo test -q -p winlux --bins -- \
        --ignored --exact robustesse::pe_abime::ecrit_le_corpus_pe_abime
    n=$(find "$dir" -maxdepth 1 -name '*.exe' | wc -l)
    echo "$n images written to $dir (index: $dir/index.tsv)"
    ;;
repro)
    root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
    mkdir -p "$dir"
    dir=$(CDPATH= cd -- "$dir" && pwd)
    cd "$root"
    WINLUX_PE_REPRO="$dir" cargo test -q -p winlux --bins -- \
        --ignored --exact robustesse::pe_abime::ecrit_les_reproductions
    ls -l "$dir"
    ;;
rejouer)
    winlux=${3:-$(command -v winlux || true)}
    test -x "$winlux" || { echo "winlux binary not found" >&2; exit 2; }
    dir=$(CDPATH= cd -- "$dir" && pwd)
    out="$dir/resultats.tsv"
    work=$(mktemp -d "${TMPDIR:-/tmp}/pe-abime.XXXXXX")
    printf 'file\tverdict\texit\twindows_code\tseconds\tdetail\n' >"$out"
    failures=0
    total=0
    for exe in "$dir"/*.exe; do
        test -f "$exe" || continue
        total=$((total + 1))
        name=$(basename "$exe")
        case_dir="$work/${name%.exe}"
        mkdir -p "$case_dir/home" "$case_dir/journal"
        cp "$exe" "$case_dir/$name"
        # DLLs the reproductions import (boucle.dll for #354).
        for dll in "$dir"/*.dll; do
            if test -f "$dll"; then cp "$dll" "$case_dir/"; fi
        done
        start=$(date +%s)
        set +e
        (
            cd "$case_dir" &&
                env -u DISPLAY -u WAYLAND_DISPLAY -u DBUS_SESSION_BUS_ADDRESS \
                    HOME="$case_dir/home" \
                    WINLUX_HOME="$case_dir/home" \
                    XDG_DATA_HOME="$case_dir/home/.local/share" \
                    XDG_CONFIG_HOME="$case_dir/home/.config" \
                    XDG_CACHE_HOME="$case_dir/home/.cache" \
                    WINLUX_JOURNAL_DIR="$case_dir/journal" \
                    WINLUX_EXIT_CODE_FILE="$case_dir/exit-code" \
                    WINLUX_AUDIO=null \
                    timeout -k 3 20 "$winlux" "./$name" \
                    </dev/null >"$case_dir/stdout" 2>"$case_dir/stderr"
        )
        status=$?
        set -e
        seconds=$(($(date +%s) - start))
        code=$(tr -d '\n' 2>/dev/null <"$case_dir/exit-code" || true)
        # Processes still running this image after winlux returned.
        left=$(ps -eo pid=,args= | grep -F -- "$case_dir/" | grep -v -e ' grep ' || true)
        if test -n "$left"; then
            echo "$left" | awk '{print $1}' | xargs -r kill -9 2>/dev/null || true
        fi
        zombie=$(ps -eo stat=,args= | awk '$1 ~ /^Z/' | grep -F -- "$name" || true)
        message=$(grep -v '^[[:space:]]*$' "$case_dir/stderr" | tail -n 1 | tr '\t' ' ' | cut -c1-160)
        verdict=ok
        case $status in
        0) verdict=ran ;;
        124 | 137) verdict=HANG ;;
        13[0-9] | 14[0-9] | 15[0-9]) verdict=CRASH-SIGNAL ;;
        *) if test -n "$message"; then verdict=refused; else verdict=REFUSED-SILENTLY; fi ;;
        esac
        case $code in
        0xC*) verdict=CRASH-EXCEPTION ;; # 0xCxxxxxxx: Windows exception (access violation…)
        esac
        if test -s "$case_dir/journal/crash.log"; then
            verdict=CRASH-DUMP
            message=$(grep -m1 -i -e exception -e signal -e faute "$case_dir/journal/crash.log" | tr '\t' ' ' | cut -c1-160)
        fi
        if test -n "$left"; then verdict=LEFT-RUNNING; fi
        if test -n "$zombie"; then verdict=ZOMBIE; fi
        printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$name" "$verdict" "$status" "$code" "$seconds" "$message" >>"$out"
        case $verdict in
        ran | refused) rm -rf "$case_dir" ;;
        *)
            failures=$((failures + 1))
            echo "$name: $verdict (exit $status${code:+, code $code}) $message"
            ;;
        esac
    done
    if test "$failures" -eq 0; then rm -rf "$work"; fi
    echo "$total images, $failures failure(s); details in $out${failures:+ and $work}"
    test "$failures" -eq 0
    ;;
*) usage ;;
esac
