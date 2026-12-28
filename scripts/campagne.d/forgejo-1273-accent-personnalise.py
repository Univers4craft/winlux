# Forgejo #1273 : le bouton « Personnalisée… » de la couleur d'accentuation
# montre l'accentuation en place, a une bulle d'aide et un nom lisible par le
# lecteur d'écran, et sa boîte s'ouvre sur cette couleur plutôt que sur le noir.
pages = (SCRIPTS / "winlux-settings-pages.py").read_text(encoding="utf-8")
bloc = pages.split('custom = Gtk.ColorButton(title=_t("Personnalisée…"))', 1)[1].split("palette.pack_start(custom", 1)[0]
ok("custom.set_rgba(current)" in bloc and "current.parse(accent)" in bloc,
   "accentuation personnalisée : le bouton et sa boîte partent de la couleur en place (#1273)")
ok('custom.set_tooltip_text(_t("Personnalisée…"))' in bloc and 'get_accessible().set_name(_t("Personnalisée…"))' in bloc,
   "accentuation personnalisée : bulle d'aide et nom accessible (#1273)")
ok('if accent.lower() not in ACCENTS: custom.get_style_context().add_class("chosen")' in bloc,
   "accentuation personnalisée : bouton marqué quand la couleur n'est pas une des huit proposées (#1273)")
