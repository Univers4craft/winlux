# Forgejo #1322 : « Changer d'utilisateur » ouvre l'écran de connexion avec
# l'autre compte sélectionné, pas celui de la session.
step "Changer d'utilisateur : l'autre compte sélectionné d'office (#1322)" xvfb-run -a -s "-screen 0 1366x768x24" /usr/bin/python3 -B scripts/test-lock-switch-user.py
