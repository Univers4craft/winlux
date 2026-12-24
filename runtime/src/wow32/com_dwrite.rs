//! DirectWrite pour les programmes x86 : interfaces décrites pour les
//! mandataires de `com.rs` (lanceur Minecraft, moteur Chromium 32 bits).
//!
//! L'ordre des méthodes suit dwrite.h du SDK Windows public ; c'est aussi
//! celui des tables 64 bits de `dlls/dwrite.rs`. Une méthode laissée à
//! `None` arrête le programme avec un message clair si elle est appelée :
//! elle n'est servie qu'une fois ses arguments traduits.
//!
//! Disposition x86 : DWRITE_FONT_METRICS, DWRITE_GLYPH_METRICS et
//! DWRITE_MATRIX ne contiennent que des entiers et des FLOAT, sans
//! pointeur : même disposition qu'en x64, passées telles quelles (`I`).
//! Les FLOAT passés par valeur occupent une case de 4 octets ; la
//! passerelle 64 bits les recopie aussi dans xmm0 à xmm3. Les méthodes qui
//! rendent un FLOAT (dans st(0) en x86) ne sont pas encore servies.
//!
//! Les clés de fichier, fragments de flux et tables de police rendus par
//! le runtime sont dans son tas, sous 4 Go dans un processus x86.

use super::com::{Iface, A, A::*, IUNKNOWN};
use crate::dlls::comobj::{guid, Guid};

const fn dw(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> Guid {
    guid(d1, d2, d3, d4)
}

const fn m(k: &'static [A]) -> Option<&'static [A]> {
    Some(k)
}

pub(super) static IDWRITEFACTORY: Iface = Iface {
    name: "IDWriteFactory",
    iid: dw(
        0xb859ee5a,
        0xd838,
        0x4b5b,
        [0xa2, 0xe8, 0x1a, 0xdc, 0x7d, 0x93, 0xdb, 0x48],
    ),
    parent: Some(&IUNKNOWN),
    methods: &[
        m(&[Out(&IDWRITEFONTCOLLECTION), I]), // GetSystemFontCollection
        m(&[
            In(&IDWRITEFONTCOLLECTIONLOADER),
            I,
            I,
            Out(&IDWRITEFONTCOLLECTION),
        ]), // CreateCustomFontCollection
        m(&[In(&IDWRITEFONTCOLLECTIONLOADER)]), // RegisterFontCollectionLoader
        m(&[In(&IDWRITEFONTCOLLECTIONLOADER)]), // UnregisterFontCollectionLoader
        m(&[I, I, Out(&IDWRITEFONTFILE)]),    // CreateFontFileReference
        m(&[I, I, In(&IDWRITEFONTFILELOADER), Out(&IDWRITEFONTFILE)]), // CreateCustomFontFileReference
        m(&[I, I, InArr(&IDWRITEFONTFILE), I, I, Out(&IDWRITEFONTFACE)]), // CreateFontFace
        m(&[Out(&IDWRITERENDERINGPARAMS)]),                            // CreateRenderingParams
        m(&[I, Out(&IDWRITERENDERINGPARAMS)]), // CreateMonitorRenderingParams
        m(&[I, I, I, I, I, Out(&IDWRITERENDERINGPARAMS)]), // CreateCustomRenderingParams
        m(&[In(&IDWRITEFONTFILELOADER)]),      // RegisterFontFileLoader
        m(&[In(&IDWRITEFONTFILELOADER)]),      // UnregisterFontFileLoader
        None,                                  // CreateTextFormat
        None,                                  // CreateTypography
        None,                                  // GetGdiInterop
        None,                                  // CreateTextLayout
        None,                                  // CreateGdiCompatibleTextLayout
        None,                                  // CreateEllipsisTrimmingSign
        None,                                  // CreateTextAnalyzer
        None,                                  // CreateNumberSubstitution
        // CreateGlyphRunAnalysis(run, pixelsPerDip, transform, mode,
        // measuringMode, baselineOriginX, baselineOriginY, analysis)
        m(&[GlyphRunIn, I, I, I, I, I, I, Out(&IDWRITEGLYPHRUNANALYSIS)]),
    ],
};

pub(super) static IDWRITEFONTCOLLECTION: Iface = Iface {
    name: "IDWriteFontCollection",
    iid: dw(
        0xa84cee02,
        0x3eea,
        0x4eee,
        [0xa8, 0x27, 0x87, 0xc1, 0xa0, 0x2a, 0x0f, 0xcc],
    ),
    parent: Some(&IUNKNOWN),
    methods: &[
        m(&[]),                                        // GetFontFamilyCount
        m(&[I, Out(&IDWRITEFONTFAMILY)]),              // GetFontFamily
        m(&[I, I, I]),                                 // FindFamilyName
        m(&[In(&IDWRITEFONTFACE), Out(&IDWRITEFONT)]), // GetFontFromFontFace
    ],
};

pub(super) static IDWRITEFONTLIST: Iface = Iface {
    name: "IDWriteFontList",
    iid: dw(
        0x1a0d8438,
        0x1d97,
        0x4ec1,
        [0xae, 0xf9, 0xa2, 0xfb, 0x86, 0xed, 0x6a, 0xcb],
    ),
    parent: Some(&IUNKNOWN),
    methods: &[
        m(&[Out(&IDWRITEFONTCOLLECTION)]), // GetFontCollection
        m(&[]),                            // GetFontCount
        m(&[I, Out(&IDWRITEFONT)]),        // GetFont
    ],
};

pub(super) static IDWRITEFONTFAMILY: Iface = Iface {
    name: "IDWriteFontFamily",
    iid: dw(
        0xda20d8ef,
        0x812a,
        0x4c43,
        [0x98, 0x02, 0x62, 0xec, 0x4a, 0xbd, 0x7a, 0xdd],
    ),
    parent: Some(&IDWRITEFONTLIST),
    methods: &[
        m(&[Out(&IDWRITELOCALIZEDSTRINGS)]),  // GetFamilyNames
        m(&[I, I, I, Out(&IDWRITEFONT)]),     // GetFirstMatchingFont
        m(&[I, I, I, Out(&IDWRITEFONTLIST)]), // GetMatchingFonts
    ],
};

pub(super) static IDWRITEFONT: Iface = Iface {
    name: "IDWriteFont",
    iid: dw(
        0xacd16696,
        0x8c14,
        0x4f5d,
        [0x87, 0x7e, 0xfe, 0x3f, 0xc1, 0xd3, 0x27, 0x37],
    ),
    parent: Some(&IUNKNOWN),
    methods: &[
        m(&[Out(&IDWRITEFONTFAMILY)]),             // GetFontFamily
        m(&[]),                                    // GetWeight
        m(&[]),                                    // GetStretch
        m(&[]),                                    // GetStyle
        m(&[]),                                    // IsSymbolFont
        m(&[Out(&IDWRITELOCALIZEDSTRINGS)]),       // GetFaceNames
        m(&[I, Out(&IDWRITELOCALIZEDSTRINGS), I]), // GetInformationalStrings
        m(&[]),                                    // GetSimulations
        m(&[I]),                                   // GetMetrics (DWRITE_FONT_METRICS)
        m(&[I, I]),                                // HasCharacter
        m(&[Out(&IDWRITEFONTFACE)]),               // CreateFontFace
    ],
};

pub(super) static IDWRITELOCALIZEDSTRINGS: Iface = Iface {
    name: "IDWriteLocalizedStrings",
    iid: dw(
        0x08256209,
        0x099a,
        0x4b34,
        [0xb8, 0x6d, 0xc2, 0x2b, 0x11, 0x0e, 0x77, 0x71],
    ),
    parent: Some(&IUNKNOWN),
    methods: &[
        m(&[]),        // GetCount
        m(&[I, I, I]), // FindLocaleName
        m(&[I, I]),    // GetLocaleNameLength
        m(&[I, I, I]), // GetLocaleName
        m(&[I, I]),    // GetStringLength
        m(&[I, I, I]), // GetString
    ],
};

pub(super) static IDWRITEFONTFILE: Iface = Iface {
    name: "IDWriteFontFile",
    iid: dw(
        0x739d886a,
        0xcef5,
        0x47dc,
        [0x87, 0x69, 0x1a, 0x8b, 0x41, 0xbe, 0xbb, 0xb0],
    ),
    parent: Some(&IUNKNOWN),
    methods: &[
        m(&[OutPtr, I]),                   // GetReferenceKey
        m(&[Out(&IDWRITEFONTFILELOADER)]), // GetLoader
        m(&[I, I, I, I]),                  // Analyze
    ],
};

pub(super) static IDWRITEFONTFILELOADER: Iface = Iface {
    name: "IDWriteFontFileLoader",
    iid: dw(
        0x727cad4e,
        0xd6af,
        0x4c9e,
        [0x8a, 0x08, 0xd6, 0x95, 0xb1, 0x1c, 0xaa, 0x49],
    ),
    parent: Some(&IUNKNOWN),
    methods: &[
        m(&[I, I, Out(&IDWRITEFONTFILESTREAM)]), // CreateStreamFromKey
    ],
};

pub(super) static IDWRITELOCALFONTFILELOADER: Iface = Iface {
    name: "IDWriteLocalFontFileLoader",
    iid: dw(
        0xb2d9f3ec,
        0xc9fe,
        0x4a11,
        [0xa2, 0xec, 0xd8, 0x62, 0x08, 0xf7, 0xc0, 0xa2],
    ),
    parent: Some(&IDWRITEFONTFILELOADER),
    methods: &[
        m(&[I, I, I]),    // GetFilePathLengthFromKey
        m(&[I, I, I, I]), // GetFilePathFromKey
        m(&[I, I, I]),    // GetLastWriteTimeFromKey
    ],
};

pub(super) static IDWRITEFONTFILESTREAM: Iface = Iface {
    name: "IDWriteFontFileStream",
    iid: dw(
        0x6d4865fe,
        0x0ab8,
        0x4d91,
        [0x8f, 0x62, 0x5d, 0xd6, 0xbe, 0x34, 0xa3, 0xe0],
    ),
    parent: Some(&IUNKNOWN),
    methods: &[
        m(&[OutPtr, Q, Q, OutPtr]), // ReadFileFragment
        m(&[I]),                    // ReleaseFileFragment
        m(&[I]),                    // GetFileSize
        m(&[I]),                    // GetLastWriteTime
    ],
};

pub(super) static IDWRITEFONTCOLLECTIONLOADER: Iface = Iface {
    name: "IDWriteFontCollectionLoader",
    iid: dw(
        0xcca920e4,
        0x52f0,
        0x492b,
        [0xbf, 0xa8, 0x29, 0xc7, 0x2e, 0xe0, 0xa4, 0x68],
    ),
    parent: Some(&IUNKNOWN),
    methods: &[
        // CreateEnumeratorFromKey
        m(&[In(&IDWRITEFACTORY), I, I, Out(&IDWRITEFONTFILEENUMERATOR)]),
    ],
};

pub(super) static IDWRITEFONTFILEENUMERATOR: Iface = Iface {
    name: "IDWriteFontFileEnumerator",
    iid: dw(
        0x72755049,
        0x5ff7,
        0x435d,
        [0x83, 0x48, 0x4b, 0xe9, 0x7c, 0xfa, 0x6c, 0x7c],
    ),
    parent: Some(&IUNKNOWN),
    methods: &[
        m(&[I]),                     // MoveNext
        m(&[Out(&IDWRITEFONTFILE)]), // GetCurrentFontFile
    ],
};

pub(super) static IDWRITEFONTFACE: Iface = Iface {
    name: "IDWriteFontFace",
    iid: dw(
        0x5f49804d,
        0x7024,
        0x4d43,
        [0xbf, 0xa9, 0xd2, 0x59, 0x84, 0xf5, 0x38, 0x49],
    ),
    parent: Some(&IUNKNOWN),
    methods: &[
        m(&[]),                             // GetType
        m(&[I, OutArrN(&IDWRITEFONTFILE)]), // GetFiles
        m(&[]),                             // GetIndex
        m(&[]),                             // GetSimulations
        m(&[]),                             // IsSymbolFont
        m(&[I]),                            // GetMetrics
        m(&[]),                             // GetGlyphCount
        m(&[I, I, I, I]),                   // GetDesignGlyphMetrics
        m(&[I, I, I]),                      // GetGlyphIndices
        m(&[I, OutPtr, I, OutPtr, I]),      // TryGetFontTable
        m(&[I]),                            // ReleaseFontTable
        // GetGlyphRunOutline(emSize, indices, advances, offsets, count,
        // isSideways, isRightToLeft, sink) : le contour part vers le
        // collecteur écrit par le programme.
        m(&[I, I, I, I, I, I, I, In(&ID2D1SIMPLIFIEDGEOMETRYSINK)]),
        m(&[I, I, I, In(&IDWRITERENDERINGPARAMS), I]), // GetRecommendedRenderingMode
        m(&[I, I, I, I]),                              // GetGdiCompatibleMetrics
        m(&[I, I, I, I, I, I, I, I]),                  // GetGdiCompatibleGlyphMetrics
    ],
};

pub(super) static IDWRITERENDERINGPARAMS: Iface = Iface {
    name: "IDWriteRenderingParams",
    iid: dw(
        0x2f0da53a,
        0x2add,
        0x47cd,
        [0x82, 0xee, 0xd9, 0xec, 0x34, 0x68, 0x8e, 0x75],
    ),
    parent: Some(&IUNKNOWN),
    methods: &[
        None,   // GetGamma (FLOAT rendu)
        None,   // GetEnhancedContrast (FLOAT rendu)
        None,   // GetClearTypeLevel (FLOAT rendu)
        m(&[]), // GetPixelGeometry
        m(&[]), // GetRenderingMode
    ],
};

// --- Étape 2 : IDWriteFactory1 et 2, police de repli du système -------------
// Chromium demande IDWriteFactory2 et appelle GetSystemFontFallback puis
// IDWriteFontFallback::MapCharacters avec sa propre source de texte (objet
// x86, lu par le runtime au travers de son mandataire 64 bits).

pub(super) static IDWRITEFACTORY1: Iface = Iface {
    name: "IDWriteFactory1",
    iid: dw(
        0x30572f99,
        0xdac6,
        0x41db,
        [0xa1, 0x6e, 0x04, 0x86, 0x30, 0x7e, 0x60, 0x6a],
    ),
    parent: Some(&IDWRITEFACTORY),
    methods: &[
        m(&[Out(&IDWRITEFONTCOLLECTION), I]), // GetEudcFontCollection
        // CreateCustomRenderingParams (quatre FLOAT, géométrie, mode)
        m(&[I, I, I, I, I, I, Out(&IDWRITERENDERINGPARAMS1)]),
    ],
};

pub(super) static IDWRITEFACTORY2: Iface = Iface {
    name: "IDWriteFactory2",
    iid: dw(
        0x0439fc60,
        0xca44,
        0x4994,
        [0x8d, 0xee, 0x3a, 0x9a, 0xf7, 0xb7, 0x32, 0xec],
    ),
    parent: Some(&IDWRITEFACTORY1),
    methods: &[
        m(&[Out(&IDWRITEFONTFALLBACK)]), // GetSystemFontFallback
        None,                            // CreateFontFallbackBuilder
        None,                            // TranslateColorGlyphRun (DWRITE_GLYPH_RUN)
        // CreateCustomRenderingParams (quatre FLOAT, géométrie, mode, grille)
        m(&[I, I, I, I, I, I, I, Out(&IDWRITERENDERINGPARAMS2)]),
        // CreateGlyphRunAnalysis(run, transform, mode, measuringMode,
        // gridFitMode, antialiasMode, baselineOriginX, baselineOriginY,
        // analysis)
        m(&[
            GlyphRunIn,
            I,
            I,
            I,
            I,
            I,
            I,
            I,
            Out(&IDWRITEGLYPHRUNANALYSIS),
        ]),
    ],
};

pub(super) static IDWRITERENDERINGPARAMS1: Iface = Iface {
    name: "IDWriteRenderingParams1",
    iid: dw(
        0x94413cf4,
        0xa6fc,
        0x4248,
        [0x8b, 0x50, 0x66, 0x74, 0x34, 0x8f, 0xca, 0xd3],
    ),
    parent: Some(&IDWRITERENDERINGPARAMS),
    methods: &[
        None, // GetGrayscaleEnhancedContrast (FLOAT rendu)
    ],
};

pub(super) static IDWRITERENDERINGPARAMS2: Iface = Iface {
    name: "IDWriteRenderingParams2",
    iid: dw(
        0xf9d711c3,
        0x9777,
        0x40ae,
        [0x87, 0xe8, 0x3e, 0x5a, 0xf9, 0xbf, 0x09, 0x48],
    ),
    parent: Some(&IDWRITERENDERINGPARAMS1),
    methods: &[
        m(&[]), // GetGridFitMode
    ],
};

pub(super) static IDWRITEFONTFALLBACK: Iface = Iface {
    name: "IDWriteFontFallback",
    iid: dw(
        0xefa008f9,
        0xf7a1,
        0x48bf,
        [0xb0, 0x5c, 0xf2, 0x24, 0x71, 0x3c, 0xc0, 0xff],
    ),
    parent: Some(&IUNKNOWN),
    methods: &[
        // MapCharacters(source, position, longueur, collection de base,
        // famille, poids, style, étirement, UINT32*, IDWriteFont**, FLOAT*)
        m(&[
            In(&IDWRITETEXTANALYSISSOURCE),
            I,
            I,
            In(&IDWRITEFONTCOLLECTION),
            I,
            I,
            I,
            I,
            I,
            Out(&IDWRITEFONT),
            I,
        ]),
    ],
};

/// Source de texte écrite par le programme : le runtime l'appelle. Les
/// `WCHAR const**` rendus sont des pointeurs x86 élargis à 64 bits.
pub(super) static IDWRITETEXTANALYSISSOURCE: Iface = Iface {
    name: "IDWriteTextAnalysisSource",
    iid: dw(
        0x688e1a58,
        0x5094,
        0x47c8,
        [0xad, 0xc8, 0xfb, 0xce, 0xa6, 0x0a, 0xe9, 0x2b],
    ),
    parent: Some(&IUNKNOWN),
    methods: &[
        m(&[I, OutPtr, I]),                          // GetTextAtPosition
        m(&[I, OutPtr, I]),                          // GetTextBeforePosition
        m(&[]),                                      // GetParagraphReadingDirection
        m(&[I, I, OutPtr]),                          // GetLocaleName
        m(&[I, I, Out(&IDWRITENUMBERSUBSTITUTION)]), // GetNumberSubstitution
    ],
};

/// Masque alpha d'une suite de glyphes (rendu du texte par Skia).
pub(super) static IDWRITEGLYPHRUNANALYSIS: Iface = Iface {
    name: "IDWriteGlyphRunAnalysis",
    iid: dw(
        0x7d97dbf7,
        0xe085,
        0x42d4,
        [0x81, 0xe3, 0x6a, 0x88, 0x3b, 0xde, 0xd1, 0x18],
    ),
    parent: Some(&IUNKNOWN),
    methods: &[
        m(&[I, I]),                                 // GetAlphaTextureBounds
        m(&[I, I, I, I]),                           // CreateAlphaTexture
        m(&[In(&IDWRITERENDERINGPARAMS), I, I, I]), // GetAlphaBlendParams
    ],
};

/// IDWriteGeometrySink (= ID2D1SimplifiedGeometrySink, d2d1.h) écrit par
/// le programme : le runtime y décrit le contour des glyphes. Les points
/// passés par adresse sont dans la pile du runtime, sous 4 Go dans un
/// processus x86 ; D2D1_POINT_2F passé par valeur occupe deux cases x86.
pub(super) static ID2D1SIMPLIFIEDGEOMETRYSINK: Iface = Iface {
    name: "ID2D1SimplifiedGeometrySink",
    iid: dw(
        0x2cd9069e,
        0x12e2,
        0x11dc,
        [0x9f, 0xed, 0x00, 0x11, 0x43, 0xa0, 0x55, 0xf9],
    ),
    parent: Some(&IUNKNOWN),
    methods: &[
        m(&[I]),    // SetFillMode
        m(&[I]),    // SetSegmentFlags
        m(&[Q, I]), // BeginFigure(D2D1_POINT_2F, D2D1_FIGURE_BEGIN)
        m(&[I, I]), // AddLines
        m(&[I, I]), // AddBeziers
        m(&[I]),    // EndFigure
        m(&[]),     // Close
    ],
};

/// Sans méthode propre : seulement passée d'un appel à l'autre.
pub(super) static IDWRITENUMBERSUBSTITUTION: Iface = Iface {
    name: "IDWriteNumberSubstitution",
    iid: dw(
        0x14885cc9,
        0xbab0,
        0x4f90,
        [0xb6, 0xed, 0x5c, 0x36, 0x6a, 0x2c, 0xd0, 0x3d],
    ),
    parent: Some(&IUNKNOWN),
    methods: &[],
};

pub(super) static ALL: &[&Iface] = &[
    &IDWRITEFACTORY,
    &IDWRITEFONTCOLLECTION,
    &IDWRITEFONTLIST,
    &IDWRITEFONTFAMILY,
    &IDWRITEFONT,
    &IDWRITELOCALIZEDSTRINGS,
    &IDWRITEFONTFILE,
    &IDWRITEFONTFILELOADER,
    &IDWRITELOCALFONTFILELOADER,
    &IDWRITEFONTFILESTREAM,
    &IDWRITEFONTCOLLECTIONLOADER,
    &IDWRITEFONTFILEENUMERATOR,
    &IDWRITEFONTFACE,
    &IDWRITERENDERINGPARAMS,
    &IDWRITEFACTORY1,
    &IDWRITEFACTORY2,
    &IDWRITERENDERINGPARAMS1,
    &IDWRITERENDERINGPARAMS2,
    &IDWRITEFONTFALLBACK,
    &IDWRITETEXTANALYSISSOURCE,
    &IDWRITENUMBERSUBSTITUTION,
    &IDWRITEGLYPHRUNANALYSIS,
    &ID2D1SIMPLIFIEDGEOMETRYSINK,
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Nombre de méthodes (IUnknown compris) d'après dwrite.h : la table x86
    /// doit placer chaque méthode à la même case que la table du runtime.
    #[test]
    fn tables_a_la_taille_de_dwrite_h() {
        for (f, n) in [
            (&IDWRITEFACTORY, 24),
            (&IDWRITEFONTCOLLECTION, 7),
            (&IDWRITEFONTLIST, 6),
            (&IDWRITEFONTFAMILY, 9),
            (&IDWRITEFONT, 14),
            (&IDWRITELOCALIZEDSTRINGS, 9),
            (&IDWRITEFONTFILE, 6),
            (&IDWRITEFONTFILELOADER, 4),
            (&IDWRITELOCALFONTFILELOADER, 7),
            (&IDWRITEFONTFILESTREAM, 7),
            (&IDWRITEFONTCOLLECTIONLOADER, 4),
            (&IDWRITEFONTFILEENUMERATOR, 5),
            (&IDWRITEFONTFACE, 18),
            (&IDWRITERENDERINGPARAMS, 8),
            (&IDWRITEFACTORY1, 26),
            (&IDWRITEFACTORY2, 31),
            (&IDWRITERENDERINGPARAMS1, 9),
            (&IDWRITERENDERINGPARAMS2, 10),
            (&IDWRITEFONTFALLBACK, 4),
            (&IDWRITETEXTANALYSISSOURCE, 8),
            (&IDWRITENUMBERSUBSTITUTION, 3),
            (&IDWRITEGLYPHRUNANALYSIS, 6),
            (&ID2D1SIMPLIFIEDGEOMETRYSINK, 10),
        ] {
            assert_eq!(f.count(), n, "{}", f.name);
        }
    }

    static SEEN: std::sync::Mutex<[u64; 6]> = std::sync::Mutex::new([0; 6]);

    extern "win64" fn cible(_this: u64, run: *const u64, ppd: u64, out: u64) -> u64 {
        let mut s = SEEN.lock().unwrap();
        for (i, v) in s.iter_mut().enumerate() {
            *v = unsafe { run.add(i).read_unaligned() };
        }
        let _ = (ppd, out);
        0
    }

    /// DWRITE_GLYPH_RUN de 32 octets lu en x86, rendu au runtime sur 48.
    #[test]
    fn suite_de_glyphes_x86_elargie() {
        let mem = super::super::alloc_low(4096, false) as u32;
        let w = |off: u32, v: u32| unsafe { ((mem + off) as usize as *mut u32).write(v) };
        // Pile x86 à +0 : run, pixelsPerDip ; DWRITE_GLYPH_RUN à +64.
        w(0, mem + 64);
        w(4, 1.5f32.to_bits());
        let face = mem + 512; // objet x86 opaque : seul son mandataire compte
        for (i, v) in [face, 12.0f32.to_bits(), 3, mem + 256, mem + 300, 0, 1, 2]
            .into_iter()
            .enumerate()
        {
            w(64 + 4 * i as u32, v);
        }
        let r = unsafe {
            super::super::com::from32(cible as *const () as usize, Some(7), mem, &[GlyphRunIn, I])
        };
        assert_eq!(r, 0);
        let s = *SEEN.lock().unwrap();
        assert_eq!(s[0], super::super::com::to64(face, Some(&IDWRITEFONTFACE)));
        assert_eq!(s[1], 12.0f32.to_bits() as u64 | 3 << 32);
        assert_eq!(&s[2..5], &[(mem + 256) as u64, (mem + 300) as u64, 0]);
        assert_eq!(s[5], 1 | 2 << 32);
    }

    #[test]
    fn retrouvees_par_iid() {
        for f in ALL {
            let found = super::super::com::by_iid(&f.iid).expect(f.name);
            assert!(std::ptr::eq(found, *f), "{}", f.name);
        }
        // CreateTextFormat et les FLOAT rendus restent arrêtés net.
        assert!(IDWRITEFACTORY.method(15).is_none());
        assert!(IDWRITEFACTORY.method(23).is_some());
        assert!(IDWRITERENDERINGPARAMS.method(3).is_none());
        assert!(IDWRITEFONTFACE.method(4).is_some());
    }
}
