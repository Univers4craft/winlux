# Forgejo #1759 : classe COM inscrite par un programme x86 sous HKCR\CLSID, dans la vue 32 bits sans toucher au 64 bits.
step "Classe COM d'un programme x86 dans la vue 32 bits du registre (Forgejo #1759)" sh scripts/test-wow32-classes.sh
