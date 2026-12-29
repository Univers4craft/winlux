#!/usr/bin/env python3
"""#1311: a language the desktop is not translated into (Italian, Brazilian
Portuguese…) gives an English desktop, not a French one.

Every script's _interface_lang() is loaded alone (by AST) and called with
WINLUX_LANG set; the session script and the Rust mappers are checked by text.
"""
import ast
import os
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
fails = 0


def check(cond, msg):
    global fails
    print(("ok  " if cond else "ÉCHEC ") + msg)
    if not cond:
        fails += 1


def load(path):
    tree = ast.parse(path.read_text(encoding="utf-8"))
    for node in tree.body:
        if isinstance(node, ast.FunctionDef) and node.name == "_interface_lang":
            mod = ast.Module(body=[node], type_ignores=[])
            ns = {"os": os}
            exec(compile(mod, str(path), "exec"), ns)
            return ns["_interface_lang"]
    return None


scripts = sorted(p for p in (ROOT / "scripts").glob("*.py")
                 if "def _interface_lang" in p.read_text(encoding="utf-8", errors="replace"))
check(len(scripts) > 20, f"{len(scripts)} scripts have _interface_lang")
old = os.environ.get("WINLUX_LANG")
for path in scripts:
    fn = load(path)
    if fn is None:
        continue
    results = {}
    for code in ("it", "pt", "fr", "de", "C.UTF-8", "POSIX"):
        os.environ["WINLUX_LANG"] = code
        try:
            results[code] = fn()
        except Exception as exc:  # noqa: BLE001 — report, don't stop
            results[code] = f"error {exc}"
    check(results == {"it": "en", "pt": "en", "fr": "fr", "de": "de", "C.UTF-8": "fr", "POSIX": "fr"},
          f"{path.name}: {results}")
if old is None:
    os.environ.pop("WINLUX_LANG", None)
else:
    os.environ["WINLUX_LANG"] = old

# Session script: the language chosen in the installer (LANG=it) is exported as en.
session = (ROOT / "scripts/xsession-winlux").read_text(encoding="utf-8")
start = session.index("winlux_lang=fr")
block = session[start:session.index("fi", session.index("case \"$saved_lang\"")) + 2]
for saved, want in (("it", "en"), ("pt", "en"), ("es", "es"), ("", "fr")):
    out = subprocess.run(["sh", "-c", 'locale_conf=$1; ' + block + '\nprintf %s "$winlux_lang"', "sh", "/dev/stdin"],
                         input=f"LANG={saved}\n", capture_output=True, text=True).stdout
    check(out == want, f"xsession-winlux: LANG={saved!r} → {out!r} (expected {want!r})")

lib = (ROOT / "testexe/src/lib.rs").read_text(encoding="utf-8")
check("#1311" in lib and "=> Some(1)," in lib.split("fn lang_index", 1)[1].split("\n}\n", 1)[0],
      "testexe lang_index maps other languages to English")
loc = (ROOT / "testexe/src/shell/locale.rs").read_text(encoding="utf-8")
check("=> Lang::En," in loc.split("fn lang_from_code", 1)[1].split("\n}\n", 1)[0].split("b\"de\"", 1)[1],
      "shell lang_from_code maps other languages to English")

sys.exit(1 if fails else 0)
