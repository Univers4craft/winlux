# Forgejo #100 : la Bibliothèque du Store compte les mises à jour du système
# (en-tête « Mises à jour (N) », pas de « Tout est à jour. » s'il en reste,
# singulier et pluriel accordés).
if command -v xvfb-run >/dev/null 2>&1; then
    step "Store : mises à jour du système comptées dans la Bibliothèque, sous Xvfb (Forgejo #100)" env NO_AT_BRIDGE=1 xvfb-run -a -s '-screen 0 1920x1080x24' python3 -B scripts/test-store-maj-systeme-xvfb.py
else
    skip "Store : mises à jour du système comptées dans la Bibliothèque, sous Xvfb (Forgejo #100)" "xvfb-run absent"
fi
