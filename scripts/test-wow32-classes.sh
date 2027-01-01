#!/bin/sh
# Forgejo #1759 : un programme x86 qui inscrit une classe COM sous
# HKEY_CLASSES_ROOT\CLSID écrit la vue 32 bits
# (HKLM\Software\Classes\Wow6432Node\CLSID) sans remplacer l'inscription
# 64 bits de la même classe, et sa désinscription laisse le 64 bits.
# Programme x86 construit ici avec clang (i686-pc-windows-msvc) ; sauté
# (code 0) sans runtime ni clang.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
runtime=${WINLUX_BIN:-$root/target/release/winlux}
out=${WINLUX_MINGW_DIR:-$root/target/mingw}
exe="$out/classes32.exe"
src="$root/testc/wow32/classes32.c"

test -x "$runtime" || { echo "runtime absent ($runtime) : test sauté"; exit 0; }
for d in clang lld-link llvm-dlltool; do
    command -v "$d" >/dev/null 2>&1 || { echo "$d absent : test sauté"; exit 0; }
done
if ! test -f "$exe" || test "$src" -nt "$exe" || test "$0" -nt "$exe"; then
    tmp="$out/wow32-classes"
    mkdir -p "$tmp"
    printf 'LIBRARY kernel32.dll\nEXPORTS\nExitProcess@4\n' >"$tmp/kernel32.def"
    printf 'LIBRARY advapi32.dll\nEXPORTS\n%s\n' RegCreateKeyExW@36 RegOpenKeyExW@20 RegSetValueExW@24 \
        RegQueryValueExW@24 RegCloseKey@4 RegDeleteTreeW@8 >"$tmp/advapi32.def"
    for l in kernel32 advapi32; do
        llvm-dlltool -m i386 -k -d "$tmp/$l.def" -l "$tmp/$l.lib"
    done
    clang --target=i686-pc-windows-msvc -O1 -fno-builtin -fno-stack-protector -c "$src" -o "$tmp/classes32.obj"
    lld-link /nologo /entry:entry /subsystem:console /nodefaultlib /safeseh:no "$tmp/classes32.obj" \
        "$tmp/kernel32.lib" "$tmp/advapi32.lib" /out:"$exe"
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/home"
cp "$exe" "$work/"
cd "$work"
env WINLUX_GUI=headless HOME="$work/home" WINLUX_HOME="$work/home" WINLUX_DRIVE_C="$work/home" \
    WINLUX_REGISTRY_PATH="$work/registre.tsv" TMPDIR="$work" \
    timeout 30 "$runtime" "$work/classes32.exe" >"$work/out.txt" 2>&1 && rc=0 || rc=$?
case "$rc" in
    0) echo "ok   classe COM d'un programme x86 inscrite et retirée dans la vue 32 bits"; exit 0 ;;
    8[01]) why="écriture refusée (contrôle $rc)" ;;
    82) why="l'inscription 32 bits a remplacé celle du 64 bits" ;;
    83) why="rien sous Classes\\Wow6432Node\\CLSID" ;;
    84) why="le programme x86 ne relit pas sa propre inscription" ;;
    85) why="RegDeleteTree a échoué" ;;
    86|88) why="la désinscription 32 bits a effacé l'inscription 64 bits (contrôle $rc)" ;;
    87) why="l'inscription 32 bits est restée après RegDeleteTree" ;;
    *) why="code $rc (plantage ou blocage)" ;;
esac
echo "ÉCHEC $why (#1759)"
cat "$work/out.txt"
exit 1
