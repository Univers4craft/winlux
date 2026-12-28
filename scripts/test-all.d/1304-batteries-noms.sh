# #1304 : une batterie qui ne s'appelle pas BAT* (CMB0, axp288_fuel_gauge…)
# est vue par la barre, les réglages rapides, les widgets et la détection.
step "Batteries trouvées quel que soit leur nom (#1304)" python3 -B scripts/test-batteries-noms.py
