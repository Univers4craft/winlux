#!/usr/bin/python3
"""Check resumable local transfers and measured integrity progress."""
import hashlib
import os
from pathlib import Path
import subprocess
import tempfile

helper = Path(__file__).with_name("winlux-update-progress.py")
with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    data = b"winlux update\n" * 1000
    source, partial = root / "source", root / "partial"
    source.write_bytes(data)
    partial.write_bytes(data[:321])
    env = dict(os.environ, WINLUX_PROGRESS_FILE=str(root / "progress"))
    subprocess.run(["python3", str(helper), "download", source.as_uri(), str(len(data)), str(partial)], check=True, env=env)
    assert partial.read_bytes() == data
    assert "percent=100\n" in (root / "progress").read_text()
    digest = subprocess.check_output(["python3", str(helper), "hash", str(partial), "0"], env=env, text=True).strip()
    assert digest == hashlib.sha256(data).hexdigest()
    assert "phase=verifying\n" in (root / "progress").read_text()
# #1349 : un téléchargement GitHub coupé reprend tout seul, et aucune durée
# maximale ne coupe une grosse mise à jour sur une connexion lente.
with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    data = b"gros paquet\n" * 4000
    (root / "data").write_bytes(data)
    fake = root / "bin/curl"; fake.parent.mkdir()
    fake.write_text("""#!/usr/bin/python3
import sys
from pathlib import Path
args = sys.argv[1:]
root = Path(%r)
(root / "calls").open("a").write(" ".join(args) + "\\n")
out = Path(args[args.index("--output") + 1])
data = (root / "data").read_bytes()
done = out.stat().st_size if out.exists() else 0
if done and "--continue-at" not in args: done = 0; out.unlink()
chunk = data[done:done + len(data) // 3]
with out.open("ab") as handle: handle.write(chunk)
sys.exit(0 if done + len(chunk) >= len(data) else 28)
""" % str(root))
    fake.chmod(0o755)
    env = dict(os.environ, WINLUX_PROGRESS_FILE=str(root / "progress"), PATH=f"{fake.parent}:{os.environ['PATH']}")
    target = root / "paquet.part"
    module_time = "import time; time.sleep = lambda _s: None"
    subprocess.run(["python3", "-c", f"{module_time}; import runpy, sys; sys.argv = ['x', 'download', "
                    f"'https://github.com/Univers4craft/winlux/releases/download/v9/p.deb', '{len(data)}', '{target}']; "
                    f"runpy.run_path('{helper}', run_name='__main__')"], check=True, env=env)
    assert target.read_bytes() == data, "téléchargement coupé non repris"
    calls = (root / "calls").read_text().splitlines()
    assert len(calls) == 3 and all("--continue-at" in c for c in calls[1:]), calls
    assert all("--max-time" not in c and "--speed-time 60" in c for c in calls), calls
print("OK: resumable transfer and measured SHA-256")
