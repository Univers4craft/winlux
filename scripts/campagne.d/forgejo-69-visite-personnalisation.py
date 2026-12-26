# Forgejo #69 : en session native, la visite de premier démarrage renvoie à
# « Paramètres > Personnalisation » (la rubrique qui existe), pas à
# « Paramètres > Apparence ».
visite = (SCRIPTS.parent / "testexe/src/shell/welcome.rs").read_text(encoding="utf-8")
ok("STYLE_TEXT_NATIVE" in visite and "START_TIP_NATIVE" in visite
   and "crate::wm::native_session()" in visite.split("fn step_text", 1)[1].split("}", 1)[0]
   and "tr4(step_text(STEP))" in visite and "tr4(step_tip(STEP, i))" in visite,
   "visite de premier démarrage : textes propres à la session native utilisés (#69)")
native = visite.split("const START_TIP_NATIVE", 1)[1].split("/// Texte", 1)[0]
ok("Apparence" not in native and native.count("> Person") == 8,
   "visite de premier démarrage : la session native renvoie à Personnalisation dans les quatre langues (#69)")
