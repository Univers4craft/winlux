# Faute matérielle d'un programme lancé directement : boîte « a cessé de
# fonctionner », comme pour une exception logicielle (#735).
if test "$quick" = 1; then
    skip "scripts/test-crash-box-fault.sh (#735)" "mode rapide"
elif ! test -f target/x86_64-pc-windows-msvc/release/exitcode.exe || ! test -x target/release/winlux; then
    skip "scripts/test-crash-box-fault.sh (#735)" "runtime ou programmes PE non compilés"
else
    step "scripts/test-crash-box-fault.sh (#735)" sh scripts/test-crash-box-fault.sh
fi
