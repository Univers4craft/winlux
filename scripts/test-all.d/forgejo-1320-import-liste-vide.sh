# Forgejo #1320 : « Tout sélectionner » de la page d'import de l'installateur
# n'apparaît qu'au-dessus d'éléments cochables.
step "Installateur, import Windows : pas de « Tout sélectionner » sur liste vide (#1320)" xvfb-run -a -s "-screen 0 1024x768x24" /usr/bin/python3 -B scripts/test-installer-import-empty.py
