# Forgejo #1126: the installer file is mapped, never read whole into memory
# (a 723 MB NSIS setup was killed on a 3 GB machine).
_m_1126 = (ROOT / "runtime/src/setup/mod.rs").read_text(encoding="utf-8")
_info_1126 = _m_1126[_m_1126.index("pub fn info(path: &Path)"):]
_info_1126 = _info_1126[:_info_1126.index("\n}\n")]
_inst_1126 = _m_1126[_m_1126.index("pub fn install(path: &Path"):]
_inst_1126 = _inst_1126[:_inst_1126.index("    if let Err(e) = done {")]
ok("open_installer(path)?" in _info_1126 and "open_installer(path)?" in _inst_1126
   and "std::fs::read(path)" not in _info_1126 + _inst_1126
   and "crate::loader::ImageFile::open(path)" in _m_1126,
   "installateur projeté en lecture seule, jamais lu entier en mémoire (Forgejo #1126)")
