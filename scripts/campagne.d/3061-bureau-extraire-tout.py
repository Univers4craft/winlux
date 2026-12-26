# #3061 : clic droit sur une archive du Bureau de Winlux (#799 : plus de
# xfdesktop ni d'actions Thunar) → « Extraire tout… », qui ouvre l'Explorateur
# sur le dossier de l'archive et l'extrait dans un nouveau dossier à son nom.
_shell_3061 = (SCRIPTS / "winlux-desktop-shell.py").read_text(encoding="utf-8")
_scope_3061 = {}
exec(next(line for line in _shell_3061.splitlines() if line.startswith("ARCHIVES = ")), _scope_3061)
for _nom in ("photos.zip", "photos.7z", "SAUVEGARDE.ZIP", "sources.tar.gz", "pilote.rar"):
    ok(_nom.lower().endswith(_scope_3061["ARCHIVES"]), f"Bureau : « Extraire tout… » proposé sur {_nom} (#3061)")
for _nom in ("notes.txt", "photo.jpg", "setup.exe"):
    ok(not _nom.lower().endswith(_scope_3061["ARCHIVES"]), f"Bureau : pas d'« Extraire tout… » sur {_nom} (#3061)")
ok('"Extraire tout…": ("Extract all…", "Extraer todo…", "Alle extrahieren…")' in _shell_3061
   and 'if len(entries) == 1 and first.kind == "file" and first.path.name.lower().endswith(ARCHIVES)' in _shell_3061
   and '["explorer", "--extraire", str(first.path)]' in _shell_3061,
   "Bureau : « Extraire tout… » traduit en fr/en/de/es, pour un seul fichier (#3061)")

# winlux-shell-app explorer --extraire passe l'archive à l'Explorateur, en
# chemin Windows, même donnée en URI file:// avec accents et espaces.
with tempfile.TemporaryDirectory() as _d:
    _d = Path(_d)
    _rt = fake_tool(_d, "runtime", 'env | grep "^WINLUX_SHELL_" | sort > "$0.env"; echo "$@" >> "$0.env"')
    for _arg, _attendu in (
        # Hors du dossier personnel : sous $HOME, le chemin devient C:\…
        # (le test échouait sur le poste du compte « damien », Forgejo #98).
        ("/srv/partage/Téléchargements/photos d'été.zip", "Z:\\srv\\partage\\Téléchargements\\photos d'été.zip"),
        ("file:///srv/partage/T%C3%A9l%C3%A9chargements/photos%20d'%C3%A9t%C3%A9.zip",
         "Z:\\srv\\partage\\Téléchargements\\photos d'été.zip"),
    ):
        _p = subprocess.run(["sh", str(SCRIPTS / "winlux-shell-app.sh"), "explorer", "--extraire", _arg],
                            env={**os.environ, "WINLUX_RUNTIME": str(_rt)}, capture_output=True, text=True)
        _env = (_d / "runtime.env").read_text(encoding="utf-8") if (_d / "runtime.env").exists() else ""
        print(_p.stdout + _p.stderr + _env)
        ok(_p.returncode == 0 and f"WINLUX_SHELL_EXTRACT={_attendu}\n" in _env
           and "WINLUX_SHELL_APP=explorer\n" in _env and "WINLUX_SHELL_PATH=" not in _env,
           f"winlux-shell-app explorer --extraire donne l'archive à l'Explorateur ({_arg[:7]}) (#3061)")
        (_d / "runtime.env").unlink(missing_ok=True)
    _p = subprocess.run(["sh", str(SCRIPTS / "winlux-shell-app.sh"), "explorer", "--extraire"],
                        env={**os.environ, "WINLUX_RUNTIME": str(_rt)}, capture_output=True, text=True)
    ok(_p.returncode == 2 and not (_d / "runtime.env").exists(),
       "winlux-shell-app explorer --extraire sans fichier refuse sans rien lancer (#3061)")

# L'Explorateur lit l'archive demandée au démarrage et lance l'extraction.
_wm = (ROOT / "testexe/src/shell/wm.rs").read_text(encoding="utf-8")
_ex = (ROOT / "testexe/src/shell/explorer.rs").read_text(encoding="utf-8")
ok('c"WINLUX_SHELL_EXTRACT"' in _wm and "pub unsafe fn extract_at(" in _ex,
   "l'Explorateur sait démarrer sur l'extraction d'une archive (extract_at, #3061)")
