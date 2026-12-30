# Connexion X perdue pendant une boîte modale : le programme se termine au
# lieu de tourner à 100 % d'un cœur (#1432).
if ! test -x target/release/winlux; then
    skip "scripts/test-x-perdu-boite.sh (#1432)" "runtime non compilé"
else
    step "Connexion X perdue pendant une boîte modale (#1432)" sh scripts/test-x-perdu-boite.sh
fi
