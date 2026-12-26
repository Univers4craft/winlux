# Forgejo #162, #163, #164 : Paramètres › Imprimantes. Une imprimante USB
# classique reçoit un pilote qui lui convient (IPP Everywhere seulement pour
# IPP), la liste montre son nom lisible, et la recherche part à l'ouverture.
import ast as _ast_162, os as _os_162, re as _re_162, subprocess as _sp_162, tempfile as _tf_162
from pathlib import Path as _P_162
_src_162 = (ROOT / "scripts/winlux-settings-pages.py").read_text(encoding="utf-8")
_tree_162 = _ast_162.parse(_src_162)
_code_162 = [n for n in _tree_162.body if isinstance(n, _ast_162.FunctionDef) and n.name == "run"]
for _cls in (n for n in _tree_162.body if isinstance(n, _ast_162.ClassDef)):
    for _f in _cls.body:
        if isinstance(_f, _ast_162.FunctionDef) and _f.name in ("printer_devices", "printer_driver"):
            _f.decorator_list = []
            _code_162.append(_f)
_ns_162 = {"subprocess": _sp_162, "_t": lambda text: text, "re": _re_162}
exec(compile(_ast_162.Module(body=_code_162, type_ignores=[]), "pages", "exec"), _ns_162)
with _tf_162.TemporaryDirectory() as _d:
    _bin = _P_162(_d)
    (_bin / "lpinfo").write_text("""#!/bin/sh
case "$*" in
"-l -v") cat <<'X'
Device: uri = usb://Winlux%20Test/PostScript%20USB?serial=WLX0001
        class = direct
        info = Winlux Test PostScript USB
        make-and-model = Winlux Test PostScript USB
        device-id = MFG:Winlux Test;MDL:PostScript USB;CMD:POSTSCRIPT,PDF;CLS:PRINTER;
        location =
Device: uri = ipp://imprimante.local:631/ipp/print
        class = network
        info = Bureau IPP
        make-and-model = Unknown
        device-id =
        location =
Device: uri = usb://Ancienne/Matricielle
        class = direct
        info = Ancienne Matricielle
        make-and-model = Ancienne Matricielle
        device-id = MFG:Ancienne;MDL:Matricielle;CMD:ESC/P;
        location =
Device: uri = file:///dev/null
        class = file
        info = Fichier
X
;;
"-m") printf '%s\\n' "drv:///sample.drv/generic.ppd Generic PostScript Printer" "drv:///sample.drv/generpcl.ppd Generic PCL Laser Printer" ;;
*device-id*) echo "lpinfo: client-error-not-found" >&2; exit 1 ;;
esac
""")
    (_bin / "lpinfo").chmod(0o755)
    _old = _os_162.environ["PATH"]
    _os_162.environ["PATH"] = f"{_bin}:/usr/bin:/bin"
    try:
        _devices = _ns_162["printer_devices"]()
        _drivers = {uri: _ns_162["printer_driver"](uri, device_id) for uri, _label, device_id in _devices}
    finally:
        _os_162.environ["PATH"] = _old
_labels = [label for _uri, label, _id in _devices]
ok(_labels == ["Winlux Test PostScript USB (USB)", "Bureau IPP (réseau)", "Ancienne Matricielle (USB)"],
   f"Imprimantes : noms lisibles, pas d'URI, pas de file:// (Forgejo #163) {_labels}")
ok(_drivers.get("usb://Winlux%20Test/PostScript%20USB?serial=WLX0001") == "drv:///sample.drv/generic.ppd"
   and _drivers.get("ipp://imprimante.local:631/ipp/print") == "everywhere"
   and _drivers.get("usb://Ancienne/Matricielle") is None,
   f"Imprimantes : pilote générique PostScript pour l'USB, IPP Everywhere pour IPP, aucun sinon (Forgejo #162) {_drivers}")
ok('self.status_later("printer-devices", self.printer_devices)' in _src_162,
   "Imprimantes : recherche lancée à l'ouverture de la page (Forgejo #164)")
