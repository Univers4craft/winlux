# Forgejo #1276 : l'aperçu en tête de « Fond d'écran et couleurs » place les
# icônes de sa barre des tâches à gauche quand la vraie barre est alignée à
# gauche, au centre sinon.
pages = (SCRIPTS / "winlux-settings-pages.py").read_text(encoding="utf-8")
apercu = pages.split("def desktop_preview(", 1)[1].split("\ndef ", 1)[0]
ok('align="center"' in apercu.split(":", 1)[0] and 'first = 6 if align == "left" else width // 2 - 30' in apercu
   and "base.new_subpixbuf(first + n * 16" in apercu,
   "aperçu du bureau : icônes de la barre à gauche ou au centre selon l'alignement (#1276)")
ok('align=self.status.get("align") or "center")' in pages.split("def page_desktop(", 1)[1].split("def tray_icon_settings(", 1)[0],
   "aperçu du bureau : la page passe l'alignement réel de la barre (#1276)")
