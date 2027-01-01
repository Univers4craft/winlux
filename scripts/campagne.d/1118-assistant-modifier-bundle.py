# Bundle Burn déjà installé : la page « Modifier » (Réparer, Désinstaller,
# Fermer) remplace le contrat, vérifiée sous Xvfb et par le runtime (#1118).
_w = (ROOT / "scripts/winlux-setup-wizard.py").read_text(encoding="utf-8")
_t = (ROOT / "scripts/test-all.d/1118-assistant-modifier-bundle.sh").read_text(encoding="utf-8")
_b = (ROOT / "runtime/src/setup/burn.rs").read_text(encoding="utf-8")
ok("--modification-seulement" in _w and "def show_modify(" in _w
   and "test-setup-wizard-modifier.py" in _t and "pub fn maintain(" in _b,
   "assistant : page Modifier d'un bundle Burn déjà installé (#1118)")
