# Forgejo #1321 : l'installateur propose le nom d'utilisateur d'après le nom
# complet, tant qu'il n'a pas été tapé à la main.
step "Installateur : nom d'utilisateur proposé d'après le nom complet (#1321)" python3 -B scripts/test-installer-username.py
