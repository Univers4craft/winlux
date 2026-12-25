# #3486 : lecteurs de cartes à puce. pcscd et libccid sont dans l'image,
# pcscd est lancé au démarrage, et une règle polkit ouvre le lecteur aux
# comptes du bureau (plugdev) : sans logind, polkit refusait tout non-root.
_paquets_3486 = (SCRIPTS / "prepare-desktop-packages.py").read_text(encoding="utf-8")
_services_3486 = (SCRIPTS / "winlux-system-services.sh").read_text(encoding="utf-8")
ok('"pcscd", "libccid"' in _paquets_3486, "Cartes à puce : pcscd et libccid installés dans l'image (#3486)")
ok("/usr/sbin/pcscd --foreground >" in _services_3486 and "--disable-polkit" not in _services_3486
   and "test -S /run/pcscd/pcscd.comm" in _services_3486,
   "Cartes à puce : pcscd lancé au démarrage, une seule fois, polkit gardé (#3486)")
_regle_3486 = (SCRIPTS.parent / "integration/native/pcsc/50-winlux-pcsc.rules").read_text(encoding="utf-8")
ok('isInGroup("plugdev")' in _regle_3486 and "polkit.Result.NO" in _regle_3486
   and "50-winlux-pcsc.rules" in (SCRIPTS / "stage-desktop-components.sh").read_text(encoding="utf-8"),
   "Cartes à puce : lecteur ouvert aux seuls comptes du bureau (plugdev), règle installée (#3486)")
