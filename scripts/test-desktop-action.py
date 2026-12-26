#!/usr/bin/env python3
"""Menu du bureau : Actualiser relit le bureau (Forgejo #788) ; Nouveau écrit
dans le vrai dossier du bureau du compte, avec des noms dans sa langue (#789)."""
import os, subprocess, sys, tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "scripts/winlux-desktop-action.sh"
failures = 0


def ok(cond, label):
    global failures
    print(("OK    " if cond else "ÉCHEC ") + label)
    failures += 0 if cond else 1


text = SCRIPT.read_text(encoding="utf-8")
refresh = next(l for l in text.splitlines() if l.strip().startswith("refresh)"))
ok("xfdesktop --reload" in refresh, "Actualiser demande à xfdesktop de relire le bureau (#788)")


def run(home, action, lang, dirs=None):
    if dirs is not None:
        (home / ".config").mkdir(parents=True, exist_ok=True)
        (home / ".config/user-dirs.dirs").write_text(dirs)
    env = {"PATH": os.environ["PATH"], "HOME": str(home), "LANG": lang}
    subprocess.run(["sh", str(SCRIPT), action], env=env, capture_output=True, timeout=20)


with tempfile.TemporaryDirectory() as d:
    home = Path(d)
    run(home, "folder", "en_US.UTF-8", 'XDG_DESKTOP_DIR="$HOME/Desktop"\n')
    run(home, "text", "en_US.UTF-8")
    ok((home / "Desktop/New folder").is_dir() and (home / "Desktop/New Text Document.txt").is_file()
       and not (home / "Bureau").exists(), "compte anglais : ~/Desktop, noms anglais (#789)")
    run(home, "folder", "en_US.UTF-8")
    ok((home / "Desktop/New folder (1)").is_dir(), "deuxième dossier numéroté")

with tempfile.TemporaryDirectory() as d:
    home = Path(d)
    run(home, "folder", "fr_FR.UTF-8")
    run(home, "text", "de_DE.UTF-8")
    ok((home / "Bureau/Nouveau dossier").is_dir() and (home / "Bureau/Neues Textdokument.txt").is_file(),
       "sans user-dirs.dirs : ~/Bureau, noms dans la langue")

sys.exit(1 if failures else 0)
