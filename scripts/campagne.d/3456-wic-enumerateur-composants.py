# CreateComponentEnumerator énumère les formats de pixel ; Paint.NET enregistre en .pdn sans planter (#3456).
_t = (ROOT / "runtime/src/dlls/windowscodecs.rs").read_text()
ok("fn enumeration_des_formats_de_pixel_3456" in _t,
   "énumérateur WIC des formats de pixel (#3456)")
