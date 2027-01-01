#!/bin/sh
# Forgejo #1755 : pour le pont x86, un argument `*mut usize` du runtime est
# une seule case de la taille d'un pointeur, prêtée le temps de l'appel.
# Une structure d'entrée (OVERLAPPED de WaitCommEvent), un tableau rendu
# (GetWriteWatch) et des structures rendues à plusieurs champs (MODULEINFO,
# CLIENT_ID, IO_STATUS_BLOCK) n'en sont pas une. Un programme x86, construit
# ici avec clang (i686-pc-windows-msvc), essaie une fonction de chaque
# famille ; sauté (code 0) sans runtime ni clang.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
runtime=${WINLUX_BIN:-$root/target/release/winlux}
out=${WINLUX_MINGW_DIR:-$root/target/mingw}
exe="$out/cases32.exe"
src="$root/testc/wow32/cases32.c"

test -x "$runtime" || { echo "runtime absent ($runtime) : test sauté"; exit 0; }
for d in clang lld-link llvm-dlltool; do
    command -v "$d" >/dev/null 2>&1 || { echo "$d absent : test sauté"; exit 0; }
done
if ! test -f "$exe" || test "$src" -nt "$exe" || test "$0" -nt "$exe"; then
    tmp="$out/wow32-cases"
    mkdir -p "$tmp"
    printf 'LIBRARY kernel32.dll\nEXPORTS\n%s\n' ExitProcess@4 CreateFileA@28 SetCommMask@8 \
        WaitCommEvent@12 CreateEventA@16 WaitForSingleObject@8 GetLastError@0 VirtualAlloc@16 \
        GetWriteWatch@24 GetModuleHandleA@4 GetCurrentProcess@0 K32GetModuleInformation@16 \
        GetThreadId@4 >"$tmp/kernel32.def"
    printf 'LIBRARY ntdll.dll\nEXPORTS\n%s\n' RtlCreateUserThread@40 NtNotifyChangeKey@40 >"$tmp/ntdll.def"
    printf 'LIBRARY advapi32.dll\nEXPORTS\nRegOpenKeyExA@20\n' >"$tmp/advapi32.def"
    for l in kernel32 ntdll advapi32; do
        llvm-dlltool -m i386 -k -d "$tmp/$l.def" -l "$tmp/$l.lib"
    done
    clang --target=i686-pc-windows-msvc -O1 -fno-builtin -fno-stack-protector -c "$src" -o "$tmp/cases32.obj"
    lld-link /nologo /entry:entry /subsystem:console /nodefaultlib /safeseh:no "$tmp/cases32.obj" \
        "$tmp/kernel32.lib" "$tmp/ntdll.lib" "$tmp/advapi32.lib" /out:"$exe"
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/home"
cp "$exe" "$work/"
printf 'x' >"$work/port"
cd "$work"
env WINLUX_GUI=headless HOME="$work/home" WINLUX_HOME="$work/home" WINLUX_DRIVE_C="$work/home" \
    WINLUX_REGISTRY_PATH="$work/registre.tsv" TMPDIR="$work" WINLUX_COM9="$work/port" \
    timeout 30 "$runtime" "$work/cases32.exe" >"$work/out.txt" 2>&1 && rc=0 || rc=$?
case "$rc" in
    0) echo "ok   structure d'entrée, tableau et structures rendus par un programme x86"; exit 0 ;;
    3[0-7]) why="structure d'entrée : OVERLAPPED de WaitCommEvent (contrôle $rc)" ;;
    4[0-7]) why="tableau rendu : adresses de GetWriteWatch (contrôle $rc)" ;;
    5[0-2]) why="structure rendue : MODULEINFO de K32GetModuleInformation (contrôle $rc)" ;;
    5[5-7]) why="structure rendue : CLIENT_ID de RtlCreateUserThread (contrôle $rc)" ;;
    6[0-2]) why="structure rendue : IO_STATUS_BLOCK de NtNotifyChangeKey (contrôle $rc)" ;;
    *) why="code $rc (plantage ou blocage)" ;;
esac
echo "ÉCHEC $why (#1755)"
cat "$work/out.txt"
exit 1
