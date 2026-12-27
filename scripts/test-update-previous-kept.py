#!/usr/bin/python3
"""« Version précédente » (#1262) : jamais la version en cours ni une plus récente.

Après un retour A/B, previous.deb est la version en cours : la page
Mises à jour proposait d'y « revenir », réinstallait la même version et
débloquait la version rejetée. --state, --list et --rollback suivent
maintenant la même règle (kept_previous). Sans root, sur un système simulé.
"""
from pathlib import Path
import runpy

project = Path(__file__).resolve().parent.parent
module = runpy.run_path(str(project / "scripts/winlux-update-apt.py"), run_name="previous_test")
space = module["kept_previous"].__globals__


def kept(installed, cached, ab):
    space["installed_version"] = lambda: installed
    space["package_version"] = lambda _path: cached
    space["ab_state"] = lambda: ab
    return module["kept_previous"]()


reserve = {"state": "confirmed", "reserve": "yes", "previous_version": "v0.2.23+maj1"}
assert kept("v0.2.24+maj2", "0.2.23+maj1", reserve) == "0.2.23+maj1"
rolled = {"state": "rolled-back", "reserve": "no"}
# Retour A/B : previous.deb est la version en cours, puis la version rejetée.
assert kept("v0.2.23+maj1", "0.2.23+maj1", rolled) == "", "version en cours proposée"
assert kept("v0.2.23+maj1", "0.2.24+maj2", rolled) == "", "version plus récente proposée"
# Système sans A/B : previous.deb plus ancien que l'installé.
assert kept("v0.2.23", "0.2.22", {}) == "0.2.22"
assert kept("v0.2.23", "", {}) == ""
source = (project / "scripts/winlux-update-apt.py").read_text()
state = source[source.index("def state():"):source.index("def phase(")]
assert "kept_previous()" in state and 'package_version(CACHE / "previous.deb")' not in state, "--state hors règle"
assert 'if not kept_previous(): raise RuntimeError("Aucune sauvegarde' in source, "--rollback hors règle"
print("test-update-previous-kept : OK (jamais la version en cours ni une plus récente)")
