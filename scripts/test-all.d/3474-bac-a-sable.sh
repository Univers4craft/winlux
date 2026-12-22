# #3474 : clic droit › « Ouvrir dans un bac à sable » lance un .exe inconnu
# dans un profil jetable (bubblewrap), effacé à sa fermeture.
step "Bac à sable : profil jetable, dossier personnel invisible, aucun repli sans isolation (#3474)" python3 -B scripts/test-sandbox.py
