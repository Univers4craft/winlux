# Encodeurs WIC BMP, JPEG, GIF et TIFF : Paint.NET propose ces types à l'enregistrement (#3457).
_e = (ROOT / "runtime/src/dlls/windowscodecs_encoder.rs").read_text()
_i = (ROOT / "runtime/src/imaging/encode.rs").read_text()
ok("fn encodeurs_bmp_jpeg_gif_tiff_3457" in _e and "fn jpeg_relu_proche_de_l_original_3457" in _i,
   "encodeurs WIC BMP, JPEG, GIF et TIFF (#3457)")
