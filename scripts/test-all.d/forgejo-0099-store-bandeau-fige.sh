# Forgejo #99 : pendant une installation, le bandeau de l'Accueil du Store
# reste sur l'application choisie et la barre du bas la nomme.
if command -v xvfb-run >/dev/null 2>&1; then
    step "Store : bandeau figé et application nommée pendant une installation, sous Xvfb (Forgejo #99)" env NO_AT_BRIDGE=1 xvfb-run -a -s '-screen 0 1920x1080x24' python3 -B scripts/test-store-bandeau-fige-xvfb.py
else
    skip "Store : bandeau figé et application nommée pendant une installation, sous Xvfb (Forgejo #99)" "xvfb-run absent"
fi
