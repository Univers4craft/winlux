# Forgejo #1274 : « Parcourir… » du diaporama s'ouvre sur le dossier Images du
# compte (ou le dossier déjà choisi), pas sur « Récents », liste vide où
# « Ouvrir » reste grisé.
pages = (SCRIPTS / "winlux-settings-pages.py").read_text(encoding="utf-8")
bloc = pages.split("def wallpaper_modes(", 1)[1].split("def theme_files(", 1)[0]
ok("start = folder or GLib.get_user_special_dir(GLib.UserDirectory.DIRECTORY_PICTURES)" in bloc
   and "dialog.set_current_folder(start)" in bloc and "if folder: dialog.set_current_folder(folder)" not in bloc,
   "diaporama : la boîte du dossier s'ouvre sur Images, pas sur Récents (#1274)")
