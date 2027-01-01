# Forgejo #1750 : un programme x86 lancé par un chemin Windows, ou une DLL x86 inscrite par regsvr32, relançait le runtime sans fin.
step "Pas de relance sans fin d'un programme ou d'une DLL x86 (Forgejo #1750)" sh scripts/test-wow32-relance.sh
