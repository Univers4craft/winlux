# #1385 : l'interface clavier des nœuds hidraw de marques de jeu restait lisible.
step "Interface clavier hidraw réservée à root (#1385)" python3 -B scripts/test-hid-clavier.py
