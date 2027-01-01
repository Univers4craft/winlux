# #1118 : un bundle Burn déjà installé (vcredist 2013) ouvre la page
# « Modifier » (Réparer, Désinstaller, Fermer) au lieu du contrat ; le
# runtime répare ou désinstalle selon le choix.
if command -v xvfb-run >/dev/null 2>&1; then
    step "Assistant : page Modifier d'un bundle déjà installé, sous Xvfb (#1118)" env NO_AT_BRIDGE=1 xvfb-run -a python3 -B scripts/test-setup-wizard-modifier.py
else
    skip "Assistant : page Modifier d'un bundle déjà installé, sous Xvfb (#1118)" "xvfb-run absent"
fi
