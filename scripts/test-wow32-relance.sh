#!/bin/sh
# Forgejo #1750 : un programme x86 lancé par un chemin Windows
# (`winlux 'Z:\…\relance32.exe'`) et une DLL x86 inscrite par regsvr32
# (`winlux --regsvr32 /s relance32.dll`) finissent tout de suite. Le runtime
# se relançait sans fin : early_init, qui réserve la mémoire haute avant le
# premier malloc, ne retrouvait pas l'image dans ces arguments, et
# reexec_if_needed recommençait (1 336 relances en 8 s). Programmes
# construits ici avec clang (i686-pc-windows-msvc) ; sauté (code 0) sans
# runtime ni clang.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
runtime=${WINLUX_BIN:-$root/target/release/winlux}
out=${WINLUX_MINGW_DIR:-$root/target/mingw}
exe="$out/relance32.exe"
dll="$out/relance32.dll"
src="$root/testc/wow32/relance32.c"

test -x "$runtime" || { echo "runtime absent ($runtime) : test sauté"; exit 0; }
for d in clang lld-link llvm-dlltool; do
    command -v "$d" >/dev/null 2>&1 || { echo "$d absent : test sauté"; exit 0; }
done
if ! test -f "$exe" || ! test -f "$dll" || test "$src" -nt "$exe" || test "$0" -nt "$exe"; then
    tmp="$out/wow32-relance"
    mkdir -p "$tmp"
    printf 'LIBRARY kernel32.dll\nEXPORTS\nExitProcess@4\n' >"$tmp/kernel32.def"
    llvm-dlltool -m i386 -k -d "$tmp/kernel32.def" -l "$tmp/kernel32.lib"
    clang --target=i686-pc-windows-msvc -O1 -fno-builtin -fno-stack-protector -c "$src" -o "$tmp/relance32.obj"
    clang --target=i686-pc-windows-msvc -O1 -fno-builtin -fno-stack-protector -DRELANCE_DLL -c "$src" -o "$tmp/relance32dll.obj"
    lld-link /nologo /entry:entry /subsystem:console /nodefaultlib /safeseh:no "$tmp/relance32.obj" \
        "$tmp/kernel32.lib" /out:"$exe"
    lld-link /nologo /dll /entry:DllMain@12 /export:DllRegisterServer=_DllRegisterServer@0 /nodefaultlib /safeseh:no "$tmp/relance32dll.obj" \
        "$tmp/kernel32.lib" /out:"$dll"
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/home"
cp "$exe" "$dll" "$work/"
cd "$work"
run() {
    env WINLUX_GUI=headless HOME="$work/home" WINLUX_HOME="$work/home" WINLUX_DRIVE_C="$work/home" \
        WINLUX_REGISTRY_PATH="$work/registre.tsv" TMPDIR="$work" \
        timeout 30 "$runtime" "$@" >"$work/out.txt" 2>&1 && rc=0 || rc=$?
    echo "$rc"
}
fail=0
# Chemin Windows : Z: est la racine Linux.
winpath="Z:$(printf '%s' "$work/relance32.exe" | tr / '\\')"
rc=$(run "$winpath")
if [ "$rc" = 0 ]; then printf "ok   programme x86 lancé par %s\n" "$winpath"; else echo "ÉCHEC programme x86 lancé par un chemin Windows : code $rc (124 = bloqué) (#1750)"; cat "$work/out.txt"; fail=1; fi
rc=$(run --regsvr32 /s "$work/relance32.dll")
if [ "$rc" = 0 ]; then echo "ok   regsvr32 d'une DLL x86"; else echo "ÉCHEC regsvr32 d'une DLL x86 : code $rc (124 = bloqué) (#1750)"; cat "$work/out.txt"; fail=1; fi
exit "$fail"
