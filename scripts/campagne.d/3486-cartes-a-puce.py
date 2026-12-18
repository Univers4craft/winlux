# #3486 : lecteurs de cartes à puce. pcscd et libccid sont dans l'image et
# pcscd est lancé au démarrage sans polkit (pas de logind pour dire quelle
# session est active : polkit refusait tout client non root).
_paquets_3486 = (SCRIPTS / "prepare-desktop-packages.py").read_text(encoding="utf-8")
_services_3486 = (SCRIPTS / "winlux-system-services.sh").read_text(encoding="utf-8")
ok('"pcscd", "libccid"' in _paquets_3486, "Cartes à puce : pcscd et libccid installés dans l'image (#3486)")
ok("/usr/sbin/pcscd --foreground --disable-polkit" in _services_3486
   and "test -S /run/pcscd/pcscd.comm" in _services_3486,
   "Cartes à puce : pcscd lancé au démarrage, sans polkit, une seule fois (#3486)")
