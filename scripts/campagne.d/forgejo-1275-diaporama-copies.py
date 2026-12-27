# Forgejo #1275 : un diaporama sur le dossier des fonds Winlux ne montre pas
# trois fois Aurore (copies 1440p et 4K du même fond), mais garde les images
# qui ne sont la copie d'aucune autre.
import runpy as _runpy_1275
import tempfile as _tempfile_1275

_ambiance_1275 = _runpy_1275.run_path(str(SCRIPTS / "winlux-ambiance.py"), run_name="campagne_1275")
with _tempfile_1275.TemporaryDirectory() as _dossier_1275:
    for _nom in ("winlux-prisme-aurore.png", "winlux-prisme-aurore-2560x1440.png", "winlux-prisme-aurore-3840x2160.png",
                 "winlux-prisme-nuit.png", "vacances-1920x1080.jpg", "plage.jpg", "winlux-prisme-aurore.etoiles"):
        (Path(_dossier_1275) / _nom).write_bytes(b"x")
    _noms_1275 = [Path(p).name for p in _ambiance_1275["slideshow_images"](_dossier_1275)]
ok(_noms_1275 == ["plage.jpg", "vacances-1920x1080.jpg", "winlux-prisme-aurore.png", "winlux-prisme-nuit.png"],
   f"diaporama : une diapositive par fond, sans ses copies 1440p et 4K (#1275) {_noms_1275}")
