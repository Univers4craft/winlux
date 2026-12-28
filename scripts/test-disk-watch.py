#!/usr/bin/env python3
"""winlux-disk-watch: one notification per disk when free space runs low (#225)."""
import collections, importlib.util, os, subprocess, tempfile
from pathlib import Path

here = Path(__file__).resolve().parent
os.environ["WINLUX_LANG"] = "fr"
spec = importlib.util.spec_from_file_location("disk_watch", here / "winlux-disk-watch.py")
watch = importlib.util.module_from_spec(spec); spec.loader.exec_module(watch)
Usage = collections.namedtuple("Usage", "total used free")
GiB = 1024 ** 3

with tempfile.TemporaryDirectory() as temporary:
    state = Path(temporary) / "winlux-disk-low"
    free = {"value": 30 * GiB}
    sent = []
    run = lambda: watch.check(home="/", state=state, usage_of=lambda m: Usage(40 * GiB, 0, free["value"]),
                              notify=lambda title, body: sent.append((title, body)))
    assert run() == [] and not state.exists()
    free["value"] = 0
    assert run() == ["/"] and sent[-1][0] == "Disque presque plein" and "0 o" in sent[-1][1], sent
    assert state.read_text().split() == ["/"]
    assert run() == [] and len(sent) == 1                       # never twice
    free["value"] = 2 * GiB + 100 * 1024 ** 2
    assert run() == [] and state.exists()                      # still inside the margin
    free["value"] = 10 * GiB
    assert run() == [] and not state.exists()                  # re-armed
    free["value"] = int(1.5 * GiB)
    assert run() == ["/"] and len(sent) == 2 and "1,5 Go" in sent[-1][1], sent
    # 5 % rule on a big disk.
    state.unlink()
    assert watch.check(home="/", state=state, usage_of=lambda m: Usage(1000 * GiB, 0, 40 * GiB),
                       notify=lambda t, b: sent.append((t, b))) == ["/"]
    # A failed notification is retried next minute.
    state.unlink()
    def broken(title, body): raise RuntimeError("no session bus")
    assert watch.check(home="/", state=state, usage_of=lambda m: Usage(40 * GiB, 0, 0), notify=broken) == []
    assert not state.exists()

for lang in ("en", "es", "de"):
    out = subprocess.run(["python3", "-c", "import importlib.util,sys;s=importlib.util.spec_from_file_location('w',sys.argv[1]);"
                          "w=importlib.util.module_from_spec(s);s.loader.exec_module(w);"
                          "print(w._t('Disque presque plein'))", str(here / "winlux-disk-watch.py")],
                         capture_output=True, text=True, env=dict(os.environ, WINLUX_LANG=lang)).stdout.strip()
    assert out and out != "Disque presque plein", (lang, out)
for french, row in watch._TR.items():
    assert len(row) == 3 and all(row) and all(("{free}" in r) == ("{free}" in french) for r in row), french

session = (here / "winlux-user-session.sh").read_text()
assert "/usr/bin/winlux-disk-watch check" in session and "winlux-disk-low" in session
assert "'winlux-disk-watch.py:winlux-disk-watch'" in (here / "stage-desktop-components.sh").read_text()
print("OK: low-disk warning once per disk, re-armed after space is freed, four languages")

# The notification server must still answer when the disk is full: save()
# used to raise ENOSPC inside the D-Bus handler, so Notify never replied and
# the warning itself was lost. A read-only state folder stands in for it.
import runpy, stat
with tempfile.TemporaryDirectory() as temporary:
    os.environ.update(XDG_STATE_HOME=temporary, NO_AT_BRIDGE="1")
    daemon = runpy.run_path(str(here / "winlux-notifications.py"), run_name="test_disk_full")
    (Path(temporary) / "winlux").mkdir()
    os.chmod(Path(temporary) / "winlux", stat.S_IRUSR | stat.S_IXUSR)
    try:
        fake = type("Fake", (), {})()
        fake.history = [dict(id=1, app="Winlux", title="Disque presque plein", body="", actions=[], time=0, nouvelle=True)]
        if os.geteuid() != 0:
            daemon["Notifications"].save(fake)       # no exception
    finally:
        os.chmod(Path(temporary) / "winlux", 0o700)
print("OK: notifications still answer when their history cannot be written")
