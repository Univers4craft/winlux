#!/bin/sh
# Faute matérielle non gérée d'un programme lancé directement (#735) : la
# boîte « a cessé de fonctionner » s'ouvre, comme pour une exception
# logicielle depuis #3183, et l'entrée [CRASH] reste écrite. Sans affichage,
# ou avec la marque de winlux-open, aucune boîte.
#
# python3 est remplacé par un script qui note ses arguments : la boîte n'est
# jamais dessinée, aucun écran n'est touché (DISPLAY factice).
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
runtime=${WINLUX_BIN:-$root/target/release/winlux}
testdir=${WINLUX_TESTDIR:-$root/target/x86_64-pc-windows-msvc/release}
exe="$testdir/exitcode.exe"
test -x "$runtime" || { echo "runtime absent : $runtime" >&2; exit 1; }
test -f "$exe" || { echo "exécutable absent : $exe" >&2; exit 1; }

work=$(mktemp -d "${TMPDIR:-/tmp}/winlux-boite-faute.XXXXXX")
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/bin"
cat >"$work/bin/python3" <<'FAKE'
#!/bin/sh
printf '%s\n' "$@" >"$WINLUX_TEST_BOITE.tmp"
mv "$WINLUX_TEST_BOITE.tmp" "$WINLUX_TEST_BOITE"
FAKE
chmod 755 "$work/bin/python3"

fail=0
check() {
    if eval "$2"; then echo "OK   $1"; else echo "ÉCHEC $1"; fail=1; fi
}

# $1 : cas, $2 : DISPLAY ("" = aucun), $3 : marque winlux-open (0/1)
run() {
    dir="$work/$1"
    mkdir -p "$dir/journal"
    chmod 700 "$dir/journal"
    set +e
    if [ "$3" = 1 ]; then
        env -u WAYLAND_DISPLAY PATH="$work/bin:$PATH" DISPLAY="$2" WINLUX_LANG=fr \
            WINLUX_JOURNAL_DIR="$dir/journal" WINLUX_TEST_BOITE="$dir/boite" \
            WINLUX_CRASH_MARK_FILE="$dir/marque" WINLUX_GUI=headless \
            "$runtime" "$exe" faute >"$dir/sortie" 2>&1
    else
        env -u WAYLAND_DISPLAY -u WINLUX_CRASH_MARK_FILE PATH="$work/bin:$PATH" DISPLAY="$2" \
            WINLUX_LANG=fr WINLUX_JOURNAL_DIR="$dir/journal" WINLUX_TEST_BOITE="$dir/boite" \
            WINLUX_GUI=headless "$runtime" "$exe" faute >"$dir/sortie" 2>&1
    fi
    status=$?
    set -e
    # La boîte est lancée sans être attendue.
    i=0
    while [ ! -f "$dir/boite" ] && [ $i -lt 30 ]; do sleep 0.1; i=$((i + 1)); done
    echo "$status" >"$dir/statut"
}

run affiche ":735" 0
check "faute : le processus s'arrête en échec" '[ "$(cat "$work/affiche/statut")" != 0 ]'
check "faute : entrée [CRASH] au journal" 'grep -q "^\[CRASH\].*exe=exitcode.exe" "$work/affiche/journal/crash.log"'
check "faute : boîte « a cessé de fonctionner » ouverte" 'grep -q "a cessé de fonctionner" "$work/affiche/boite" 2>/dev/null'
check "faute : la boîte cite le programme et le code" 'grep -q "exitcode.exe" "$work/affiche/boite" && grep -qi "C0000005" "$work/affiche/boite"'

run sans-affichage "" 0
check "sans affichage : entrée [CRASH] au journal" 'grep -q "^\[CRASH\]" "$work/sans-affichage/journal/crash.log"'
check "sans affichage : aucune boîte" '[ ! -f "$work/sans-affichage/boite" ]'

run marque ":735" 1
check "lancé par winlux-open : aucune boîte (le lanceur affiche le rapport)" '[ ! -f "$work/marque/boite" ]'
check "lancé par winlux-open : marque de plantage écrite" '[ -f "$work/marque/marque" ]'

if [ "$fail" != 0 ]; then
    for c in affiche sans-affichage marque; do echo "--- $c"; tail -5 "$work/$c/sortie"; done
    exit 1
fi
echo "Boîte de plantage d'une faute matérielle : tout est bon."
