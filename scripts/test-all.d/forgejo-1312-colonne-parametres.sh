# Forgejo #1312 : la colonne de gauche des Paramètres tient ses libellés
# en entier, dans toutes les langues de l'interface.
step "Paramètres : libellés de la colonne entiers en de, es, en, fr (#1312)" xvfb-run -a -s "-screen 0 1366x768x24" /usr/bin/python3 -B scripts/test-settings-sidebar-width.py
