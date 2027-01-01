# Forgejo #1756 : RtlCreateUserThread appelé par un programme x86 sautait dans la routine x86 depuis un fil 64 bits.
step "RtlCreateUserThread exécute la routine x86 d'un programme 32 bits (Forgejo #1756)" sh scripts/test-wow32-fil-rtl.sh
