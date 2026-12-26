# WinForms, mur 1 : Application et Form de base dans notre mscorlib, témoin
# FenetreBase (code 200) et vraie fenêtre fermée par l'utilisateur sous Xvfb (#2764).
import re
_f = (ROOT / "bcl/mscorlib/Fenetres.cs").read_text(encoding="utf-8")
_t = (ROOT / "bcl/temoins/FenetreBase.cs").read_text(encoding="utf-8")
ok(re.search(r"public sealed (partial )?class Application\b", _f)
   and re.search(r"public (partial )?class Form : ContainerControl", _f)
   and "Code de sortie attendu : 200." in _t
   and (ROOT / "scripts/test-all.d/2764-fenetre-winforms.sh").exists(),
   "WinForms : Application et Form de base, témoin et test Xvfb (#2764)")
