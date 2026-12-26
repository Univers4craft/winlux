#!/usr/bin/python3
"""Premier démarrage après une mise à jour A/B (#1268) : les déclencheurs de
caches (MIME, applications) passent en fond, le reste est fini avant le bureau."""
from pathlib import Path
import runpy
import types

project = Path(__file__).resolve().parent.parent
module = runpy.run_path(str(project / "scripts/winlux-update-apt.py"), run_name="triggers_test")
space = module["only_triggers_pending"].__globals__


def only(listing):
    real = space["subprocess"]
    space["subprocess"] = types.SimpleNamespace(run=lambda *a, **k: types.SimpleNamespace(stdout=listing, returncode=0),
                                                PIPE=real.PIPE, DEVNULL=real.DEVNULL)
    try:
        return module["only_triggers_pending"]()
    finally:
        space["subprocess"] = real


base = "installed bash\ninstalled winlux-desktop\nconfig-files ancien\n"
assert only(base + "triggers-pending shared-mime-info\ntriggers-pending desktop-file-utils:amd64\n")
assert only(base + "triggers-pending shared-mime-info\ntriggers-awaited winlux-desktop\n")
assert not only(base), "rien en attente : pas de travail en fond"
assert not only(base + "triggers-pending libc-bin\n"), "ldconfig doit passer avant le bureau"
assert not only(base + "triggers-pending shared-mime-info\nhalf-configured winlux-desktop\n")
assert not only(base + "unpacked winlux-desktop\n")
source = (project / "scripts/winlux-update-apt.py").read_text()
assert 'if audit and only_triggers_pending() and triggers_later():' in source and '"--triggers-only", "--pending"' in source
print("test-update-boot-triggers : OK (caches en fond, le reste avant le bureau)")
