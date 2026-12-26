# #3485 : un pavé tactile est reconnu à INPUT_PROP_POINTER et BTN_TOOL_FINGER,
# pas à son nom ; un écran tactile ELAN (« ELAN2514:00 04F3:2A1C », sans
# suffixe) n'est jamais compté comme pavé tactile.
_hw_3485 = (SCRIPTS / "winlux-hardware.sh").read_text(encoding="utf-8")
def _fn_3485(nom):
    debut = _hw_3485.find(nom + "() {")
    return _hw_3485[debut:_hw_3485.index("\n}\n", debut) + 3] if debut >= 0 else nom + "() { return 2; }\n"
_code_3485 = _fn_3485("is_touchscreen") + _fn_3485("is_touchpad")
_cas_3485 = {
    # nom, properties, capabilities/abs, capabilities/key, attendu
    "écran ELAN": ("ELAN2514:00 04F3:2A1C", "2", "260800000000003", "400 0 0 0 0 0", False),
    "pavé sans nom": ("SYNA7DB5:01 06CB:CD41", "5", "260800000000003", "e520 10000 0 0 0 0", True),
    "pavé PS/2": ("SynPS/2 Synaptics TouchPad", "9", "11000003", "6420 30000 0 0 0 0", True),
    "souris": ("Logitech USB Optical Mouse", "0", "0", "1f0000 0 0 0 0", False),
    "clavier": ("AT Translated Set 2 keyboard", "0", "0", "402000000 3803078f800d001 feffffdfffefffff fffffffffffffffe", False),
}
_vus_3485 = {}
with tempfile.TemporaryDirectory() as _d_3485:
    for _k, (_nom, _props, _abs, _key, _att) in _cas_3485.items():
        _dev = Path(_d_3485) / _k.replace(" ", "-")
        (_dev / "capabilities").mkdir(parents=True)
        (_dev / "name").write_text(_nom + "\n")
        (_dev / "properties").write_text(_props + "\n")
        (_dev / "capabilities" / "abs").write_text(_abs + "\n")
        (_dev / "capabilities" / "key").write_text(_key + "\n")
        _r = subprocess.run(["sh", "-c", _code_3485 + 'is_touchpad "$1"', "sh", str(_dev)])
        _vus_3485[_k] = _r.returncode == 0
for _k, _v in _vus_3485.items():
    print(f"      {_k} : {'pavé tactile' if _v else 'non'}")
ok(all(_vus_3485[k] == v[4] for k, v in _cas_3485.items()),
   "Pavé tactile reconnu à INPUT_PROP_POINTER + BTN_TOOL_FINGER, écran ELAN exclu (#3485)")
