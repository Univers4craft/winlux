# Forgejo #1038 : un Store arrêté (SIGTERM) laissait son verrou, et toute
# installation suivante répondait « déjà en cours » jusqu'au redémarrage.
step "Store : verrou d'un Store arrêté repris (#1038)" python3 -B scripts/test-store-verrou-perime.py
