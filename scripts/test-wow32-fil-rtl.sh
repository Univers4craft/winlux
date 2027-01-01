#!/bin/sh
# Forgejo #1756 : un programme x86 crée un fil par RtlCreateUserThread. Sa
# routine de départ est du code x86 ; le runtime y sautait depuis un fil
# 64 bits, sans passerelle, et plantait (EXCEPTION_ACCESS_VIOLATION).
# Programme construit ici avec clang (i686-pc-windows-msvc) ; sauté (code 0)
# sans runtime ni clang.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
runtime=${WINLUX_BIN:-$root/target/release/winlux}
out=${WINLUX_MINGW_DIR:-$root/target/mingw}
exe="$out/filrtl32.exe"
src="$root/testc/wow32/filrtl32.c"

test -x "$runtime" || { echo "runtime absent ($runtime) : test sauté"; exit 0; }
for d in clang lld-link llvm-dlltool; do
    command -v "$d" >/dev/null 2>&1 || { echo "$d absent : test sauté"; exit 0; }
done
if ! test -f "$exe" || test "$src" -nt "$exe" || test "$0" -nt "$exe"; then
    tmp="$out/wow32-fil-rtl"
    mkdir -p "$tmp"
    printf 'LIBRARY kernel32.dll\nEXPORTS\n%s\n' ExitProcess@4 WaitForSingleObject@8 \
        GetExitCodeThread@8 >"$tmp/kernel32.def"
    printf 'LIBRARY ntdll.dll\nEXPORTS\nRtlCreateUserThread@40\n' >"$tmp/ntdll.def"
    for l in kernel32 ntdll; do
        llvm-dlltool -m i386 -k -d "$tmp/$l.def" -l "$tmp/$l.lib"
    done
    clang --target=i686-pc-windows-msvc -O1 -fno-builtin -fno-stack-protector -c "$src" -o "$tmp/filrtl32.obj"
    lld-link /nologo /entry:entry /subsystem:console /nodefaultlib /safeseh:no "$tmp/filrtl32.obj" \
        "$tmp/kernel32.lib" "$tmp/ntdll.lib" /out:"$exe"
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/home"
cp "$exe" "$work/"
cd "$work"
env WINLUX_GUI=headless HOME="$work/home" WINLUX_HOME="$work/home" WINLUX_DRIVE_C="$work/home" \
    WINLUX_REGISTRY_PATH="$work/registre.tsv" TMPDIR="$work" \
    timeout 30 "$runtime" "$work/filrtl32.exe" >"$work/out.txt" 2>&1 && rc=0 || rc=$?
case "$rc" in
    0) echo "ok   RtlCreateUserThread exécute la routine x86 du programme"; exit 0 ;;
    70) why="RtlCreateUserThread a échoué" ;;
    71) why="le fil ne s'est pas terminé en 5 s" ;;
    72) why="la routine n'a pas reçu son paramètre" ;;
    73) why="code de sortie du fil faux" ;;
    *) why="code $rc (plantage ou blocage)" ;;
esac
echo "ÉCHEC $why (#1756)"
cat "$work/out.txt"
exit 1
