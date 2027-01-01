#!/bin/sh
# Forgejo #1751 : un programme x86 inscrit un filtre DirectShow par
# IFilterMapper2::RegisterFilter (le module 32 bits de la caméra virtuelle
# d'OBS le fait dans DllRegisterServer). Le runtime plantait
# (EXCEPTION_ACCESS_VIOLATION en écrivant dans le CLSID constant du
# programme) : les signatures x86 de l'interface marquaient ses arguments
# d'entrée comme des cases à remplir. Programme construit ici avec clang
# (i686-pc-windows-msvc) ; sauté (code 0) sans runtime ni clang.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
runtime=${WINLUX_BIN:-$root/target/release/winlux}
out=${WINLUX_MINGW_DIR:-$root/target/mingw}
exe="$out/filtre32.exe"
src="$root/testc/wow32/filtre32.c"

test -x "$runtime" || { echo "runtime absent ($runtime) : test sauté"; exit 0; }
for d in clang lld-link llvm-dlltool; do
    command -v "$d" >/dev/null 2>&1 || { echo "$d absent : test sauté"; exit 0; }
done
if ! test -f "$exe" || test "$src" -nt "$exe" || test "$0" -nt "$exe"; then
    tmp="$out/wow32-filtre"
    mkdir -p "$tmp"
    printf 'LIBRARY kernel32.dll\nEXPORTS\nExitProcess@4\n' >"$tmp/kernel32.def"
    printf 'LIBRARY ole32.dll\nEXPORTS\nCoInitialize@4\nCoCreateInstance@20\n' >"$tmp/ole32.def"
    printf 'LIBRARY advapi32.dll\nEXPORTS\nRegOpenKeyExW@20\nRegCloseKey@4\n' >"$tmp/advapi32.def"
    for l in kernel32 ole32 advapi32; do
        llvm-dlltool -m i386 -k -d "$tmp/$l.def" -l "$tmp/$l.lib"
    done
    clang --target=i686-pc-windows-msvc -O1 -fno-builtin -fno-stack-protector -c "$src" -o "$tmp/filtre32.obj"
    lld-link /nologo /entry:entry /subsystem:console /nodefaultlib /safeseh:no "$tmp/filtre32.obj" \
        "$tmp/kernel32.lib" "$tmp/ole32.lib" "$tmp/advapi32.lib" /out:"$exe"
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/home"
cp "$exe" "$work/"
cd "$work"
env WINLUX_GUI=headless HOME="$work/home" WINLUX_HOME="$work/home" WINLUX_DRIVE_C="$work/home" \
    WINLUX_REGISTRY_PATH="$work/registre.tsv" TMPDIR="$work" \
    timeout 30 "$runtime" "$work/filtre32.exe" >"$work/out.txt" 2>&1 && rc=0 || rc=$?
case "$rc" in
    0) echo "ok   IFilterMapper2 inscrit et retire un filtre pour un programme x86"; exit 0 ;;
    22) why="CoCreateInstance(CLSID_FilterMapper2) refusé" ;;
    23) why="RegisterFilter a échoué" ;;
    24) why="clé d'instance absente après RegisterFilter" ;;
    25) why="UnregisterFilter a échoué" ;;
    26) why="clé d'instance encore là après UnregisterFilter" ;;
    27) why="Release ne rend pas 0" ;;
    *) why="code $rc (plantage ou blocage)" ;;
esac
echo "ÉCHEC $why (#1751)"
cat "$work/out.txt"
exit 1
