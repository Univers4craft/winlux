# #1328 : partage de proximité entre deux PC Winlux (découverte, TLS, acceptation,
# noms sûrs, pas d'écrasement, réseau public fermé, pare-feu).
if command -v openssl >/dev/null 2>&1; then
    if command -v xvfb-run >/dev/null 2>&1 && python3 -c 'import gi' 2>/dev/null; then
        step "Partage de proximité (#1328)" env -u DISPLAY xvfb-run -a python3 -B scripts/test-nearby.py
    else
        step "Partage de proximité, sans la section GTK (#1328)" env -u DISPLAY python3 -B scripts/test-nearby.py
    fi
else
    skip "Partage de proximité (#1328)" "openssl absent"
fi
