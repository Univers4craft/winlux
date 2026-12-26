/* DirectWrite depuis un programme 32 bits (#198 : moteur Chromium du
 * lanceur Minecraft, DWriteCreateFactory refusé par wow32), construit deux
 * fois par clang sans CRT : en x86 (dwrite32.exe) et en x64 (dwrite64.exe).
 * Étape 1 : fabrique, collection système, familles, polices, chaînes
 * localisées, fichiers de police et leur chargeur local, flux de fichier,
 * face (métriques, glyphes, tables, fichiers), paramètres de rendu. Les
 * métriques sont écrites dans des structures suivies d'une garde : la
 * disposition x86 ne doit pas déborder. Les FLOAT passés par valeur
 * (GetGdiCompatibleMetrics) passent par la pile x86.
 * Étape 2 : IDWriteFactory2, police de repli du système et MapCharacters
 * sur une source de texte écrite ici (objet x86 appelé par le runtime).
 * Étape 3 : IDWriteFactory::CreateGlyphRunAnalysis (DWRITE_GLYPH_RUN de 32
 * octets en x86) et masque alpha du glyphe.
 * Étape 4 : IDWriteFontFace::GetGlyphRunOutline vers un collecteur de
 * contour écrit ici (BeginFigure reçoit un D2D1_POINT_2F par valeur).
 * Étape 5 : IDWriteFactory::GetGdiInterop (#564, Qt 5 32 bits) : police
 * tirée d'un LOGFONTW, puis police et face reconverties en LOGFONTW (92
 * octets, gardes après la structure).
 * Rend 0 et écrit « DirectWrite : tout est correct » si tout va bien, sinon
 * le numéro de la vérification qui a échoué. Ordre des méthodes : dwrite.h
 * du SDK Windows public. */
typedef unsigned int DWORD, UINT, UINT32;
typedef int BOOL, HRESULT, INT32;
typedef unsigned short WORD, UINT16, WCHAR;
typedef short INT16;
typedef unsigned char BYTE;
typedef unsigned long long UINT64;
typedef void *HANDLE;
#ifdef _WIN64
typedef unsigned long long UINT_PTR;
#else
typedef unsigned int UINT_PTR;
#endif
#define WINAPI __stdcall
#define IMP __declspec(dllimport)
typedef struct { unsigned long d1; unsigned short d2, d3; unsigned char d4[8]; } GUID;

IMP HANDLE WINAPI GetStdHandle(DWORD);
IMP BOOL WINAPI WriteFile(HANDLE, const void *, DWORD, DWORD *, void *);
IMP void WINAPI ExitProcess(DWORD);
IMP HRESULT WINAPI DWriteCreateFactory(UINT, const GUID *, void **);

/* dwrite.h (extraits publics). */
typedef struct {
    UINT16 designUnitsPerEm, ascent, descent;
    INT16 lineGap;
    UINT16 capHeight, xHeight;
    INT16 underlinePosition;
    UINT16 underlineThickness;
    INT16 strikethroughPosition;
    UINT16 strikethroughThickness;
} FONT_METRICS; /* 20 octets */
typedef struct {
    INT32 leftSideBearing;
    UINT32 advanceWidth;
    INT32 rightSideBearing, topSideBearing;
    UINT32 advanceHeight;
    INT32 bottomSideBearing, verticalOriginY;
} GLYPH_METRICS; /* 28 octets */
typedef struct { float m11, m12, m21, m22, dx, dy; } MATRIX;
typedef struct {
    int height, width, escapement, orientation, weight;
    BYTE italic, underline, strikeout, charset, outprec, clipprec, quality, pitch;
    WCHAR face[32];
} LOGFONTW; /* 92 octets */

typedef struct IUnk { void **vt; } IUnk;
typedef HRESULT(WINAPI *M0)(void *);
typedef HRESULT(WINAPI *M1)(void *, void *);
typedef HRESULT(WINAPI *M2)(void *, void *, void *);
typedef HRESULT(WINAPI *M3)(void *, void *, void *, void *);
typedef HRESULT(WINAPI *M4)(void *, void *, void *, void *, void *);
typedef HRESULT(WINAPI *M5)(void *, void *, void *, void *, void *, void *);
typedef HRESULT(WINAPI *M6)(void *, void *, void *, void *, void *, void *, void *);
typedef HRESULT(WINAPI *Read)(void *, const void **, UINT64, UINT64, void **);
typedef HRESULT(WINAPI *MapChars)(void *, void *, UINT32, UINT32, void *, const WCHAR *, UINT,
                                  UINT, UINT, UINT32 *, void **, float *);
typedef struct {
    void *face;
    float em;
    UINT32 count;
    const UINT16 *indices;
    const float *advances;
    const void *offsets;
    BOOL sideways;
    UINT32 bidi;
} GLYPH_RUN;
typedef struct { int left, top, right, bottom; } RECT;
typedef HRESULT(WINAPI *RunAnalysis)(void *, const GLYPH_RUN *, float, const MATRIX *, UINT, UINT,
                                     float, float, void **);
typedef HRESULT(WINAPI *Outline)(void *, float, const UINT16 *, const float *, const void *, UINT32,
                                 BOOL, BOOL, void *);
typedef HRESULT(WINAPI *GdiMetrics)(void *, float, float, const MATRIX *, FONT_METRICS *);
#define P(a) (void *)(UINT_PTR)(a)
#define VT(o) (((IUnk *)(o))->vt)
#define CALL0(o, i) ((M0)VT(o)[i])(o)
#define CALL1(o, i, a) ((M1)VT(o)[i])(o, P(a))
#define CALL2(o, i, a, b) ((M2)VT(o)[i])(o, P(a), P(b))
#define CALL3(o, i, a, b, c) ((M3)VT(o)[i])(o, P(a), P(b), P(c))
#define CALL4(o, i, a, b, c, d) ((M4)VT(o)[i])(o, P(a), P(b), P(c), P(d))
#define CALL5(o, i, a, b, c, d, e) ((M5)VT(o)[i])(o, P(a), P(b), P(c), P(d), P(e))
#define CALL6(o, i, a, b, c, d, e, f) ((M6)VT(o)[i])(o, P(a), P(b), P(c), P(d), P(e), P(f))
#define RELEASE(o) CALL0(o, 2)

enum {
    QI = 0,
    F_SYSCOLL = 3, F_FILEREF = 7, F_FACE = 9, F_PARAMS = 10,
    C_COUNT = 3, C_FAMILY = 4, C_FIND = 5, C_FROMFACE = 6,
    L_COLL = 3, L_COUNT = 4, L_FONT = 5,
    FA_NAMES = 6, FA_FIRST = 7,
    FO_FAMILY = 3, FO_WEIGHT = 4, FO_STYLE = 6, FO_FACENAMES = 8, FO_METRICS = 11,
    FO_HASCHAR = 12, FO_FACE = 13,
    S_COUNT = 3, S_FIND = 4, S_STRLEN = 7, S_STR = 8,
    FI_KEY = 3, FI_LOADER = 4, FI_ANALYZE = 5,
    LO_STREAM = 3, LL_PATHLEN = 4, LL_PATH = 5,
    ST_READ = 3, ST_RELEASE = 4, ST_SIZE = 5,
    FC_TYPE = 3, FC_FILES = 4, FC_METRICS = 8, FC_GLYPHCOUNT = 9, FC_DESIGN = 10,
    FC_INDICES = 11, FC_TABLE = 12, FC_RELTABLE = 13, FC_GDIMETRICS = 16,
    RP_GEOMETRY = 6, RP_MODE = 7,
    F2_FALLBACK = 26, FB_MAP = 3,
    F_RUNANALYSIS = 23, RA_BOUNDS = 3, RA_TEXTURE = 4,
    FC_OUTLINE = 14,
    F_GDIINTEROP = 17, GI_FROMLOGFONT = 3, GI_FONTTOLF = 4, GI_FACETOLF = 5
};
static const GUID IID_IDWriteFactory = {
    0xb859ee5a, 0xd838, 0x4b5b, {0xa2, 0xe8, 0x1a, 0xdc, 0x7d, 0x93, 0xdb, 0x48}};
static const GUID IID_IUnknown = {0, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}};
static const GUID IID_IDWriteFactory2 = {
    0x0439fc60, 0xca44, 0x4994, {0x8d, 0xee, 0x3a, 0x9a, 0xf7, 0xb7, 0x32, 0xec}};
static const GUID IID_IDWriteLocalFontFileLoader = {
    0xb2d9f3ec, 0xc9fe, 0x4a11, {0xa2, 0xec, 0xd8, 0x62, 0x08, 0xf7, 0xc0, 0xa2}};

#define GUARD 0x5a5a5a5au

/* IDWriteTextAnalysisSource écrite par le programme : texte « Winlux ». */
static const WCHAR src_text[] = {'W', 'i', 'n', 'l', 'u', 'x', 0};
static const WCHAR src_locale[] = {'e', 'n', '-', 'u', 's', 0};
static int src_calls;
typedef struct { void **vt; } Source;
static HRESULT WINAPI src_qi(Source *s, const GUID *iid, void **out) {
    (void)iid;
    *out = s;
    return 0;
}
static UINT WINAPI src_ref(Source *s) {
    (void)s;
    return 1;
}
static HRESULT WINAPI src_at(Source *s, UINT32 pos, const WCHAR **text, UINT32 *len) {
    (void)s;
    src_calls++;
    if (pos >= 6) {
        *text = 0;
        *len = 0;
    } else {
        *text = src_text + pos;
        *len = 6 - pos;
    }
    return 0;
}
static HRESULT WINAPI src_before(Source *s, UINT32 pos, const WCHAR **text, UINT32 *len) {
    (void)s;
    *text = pos == 0 || pos > 6 ? 0 : src_text;
    *len = pos > 6 ? 0 : pos;
    return 0;
}
static UINT WINAPI src_dir(Source *s) {
    (void)s;
    return 0;
}
static HRESULT WINAPI src_locale_at(Source *s, UINT32 pos, UINT32 *len, const WCHAR **name) {
    (void)s;
    *len = 6 - pos;
    *name = src_locale;
    return 0;
}
static HRESULT WINAPI src_numsub(Source *s, UINT32 pos, UINT32 *len, void **sub) {
    (void)s;
    *len = 6 - pos;
    *sub = 0;
    return 0;
}
static void *src_vt[] = {(void *)src_qi, (void *)src_ref, (void *)src_ref, (void *)src_at,
                         (void *)src_before, (void *)src_dir, (void *)src_locale_at,
                         (void *)src_numsub};
static Source source = {src_vt};

/* IDWriteGeometrySink écrit par le programme : compte ce qu'il reçoit. */
static int sk_fill = -1, sk_begin, sk_lines, sk_beziers, sk_end, sk_bad;
static void WINAPI sk_setfill(Source *s, UINT mode) {
    (void)s;
    sk_fill = (int)mode;
}
static void WINAPI sk_flags(Source *s, UINT f) {
    (void)s;
    (void)f;
}
typedef struct { float x, y; } POINT2F; /* 8 octets : deux cases x86, un registre x64 */
static void WINAPI sk_beginfig(Source *s, POINT2F p, UINT begin) {
    (void)s;
    sk_begin++;
    if (!(p.x > -100.0f && p.x < 100.0f && p.y > -100.0f && p.y < 100.0f) || begin > 1) sk_bad++;
}
static void WINAPI sk_addlines(Source *s, const float *pts, UINT n) {
    (void)s;
    sk_lines += (int)n;
    if (n && !(pts[0] > -100.0f && pts[0] < 100.0f)) sk_bad++;
}
static void WINAPI sk_addbeziers(Source *s, const float *segs, UINT n) {
    (void)s;
    sk_beziers += (int)n;
    if (n && !(segs[4] > -100.0f && segs[4] < 100.0f)) sk_bad++;
}
static void WINAPI sk_endfig(Source *s, UINT end) {
    (void)s;
    sk_end++;
    if (end > 1) sk_bad++;
}
static HRESULT WINAPI sk_close(Source *s) {
    (void)s;
    return 0;
}
static void *sk_vt[] = {(void *)src_qi, (void *)src_ref, (void *)src_ref, (void *)sk_setfill,
                        (void *)sk_flags, (void *)sk_beginfig, (void *)sk_addlines,
                        (void *)sk_addbeziers, (void *)sk_endfig, (void *)sk_close};
static Source sink = {sk_vt};

int _fltused = 0x9875;

static void out(const char *s) {
    DWORD n = 0, len = 0;
    while (s[len]) len++;
    WriteFile(GetStdHandle((DWORD)-11), s, len, &n, 0);
}

static void fail(int n) {
    char msg[] = "echec : verification n. 000\n";
    msg[24] = (char)('0' + n / 100);
    msg[25] = (char)('0' + n / 10 % 10);
    msg[26] = (char)('0' + n % 10);
    out(msg);
    ExitProcess((DWORD)n);
}
#define CHECK(n, c) do { if (!(c)) fail(n); } while (0)

void entry(void) {
    void *unk = 0, *f = 0, *coll = 0, *fam = 0, *names = 0, *font = 0, *fam2 = 0, *face = 0;
    void *coll2 = 0, *font2 = 0, *file = 0, *loader = 0, *local = 0, *stream = 0, *params = 0;
    void *files[4] = {0, 0, 0, 0};
    UINT count = 0, index = 99, len = 0, nfiles = 0, keysize = 0, ftype = 0, facetype = 0;
    UINT nfaces = 0, tsize = 0;
    BOOL exists = 0, supported = 0;
    WCHAR name[128], path[512];
    const void *key = 0, *frag = 0, *table = 0;
    void *ctx = 0, *tctx = 0;
    UINT64 fsize = 0;
    struct { FONT_METRICS m; DWORD guard; } fm, gm;
    struct { GLYPH_METRICS m; DWORD guard; } glm;
    UINT32 cp = 'A';
    struct { UINT16 g; UINT16 guard; } gi;
    MATRIX ident = {1, 0, 0, 1, 0, 0};
    const BYTE *b;
    void *f2 = 0, *fb = 0, *mapped = 0;
    UINT32 maplen = 0;
    float scale = 0;
    void *ra = 0;
    GLYPH_RUN run;
    float adv = 0;
    RECT rc = {0, 0, 0, 0};
    static BYTE alpha[64 * 64 + 4];
    UINT inked = 0, ai;
    void *gdi = 0, *gfont = 0;
    LOGFONTW lf;
    struct { LOGFONTW lf; DWORD guard; } lf2, lf3;
    BOOL system = 0;

    /* Fabrique demandée comme IUnknown (Chromium), puis IDWriteFactory. */
    CHECK(1, DWriteCreateFactory(0, &IID_IUnknown, &unk) >= 0 && unk != 0);
    CHECK(2, CALL2(unk, QI, &IID_IDWriteFactory, &f) >= 0 && f != 0);
    RELEASE(unk);
    CHECK(3, CALL2(f, F_SYSCOLL, &coll, 0) >= 0 && coll != 0);
    count = (UINT)CALL0(coll, C_COUNT);
    CHECK(4, count > 0);

    /* Première famille, son nom, puis FindFamilyName la retrouve. */
    CHECK(5, CALL2(coll, C_FAMILY, 0, &fam) >= 0 && fam != 0);
    CHECK(6, CALL1(fam, FA_NAMES, &names) >= 0 && names != 0);
    CHECK(7, (UINT)CALL0(names, S_COUNT) > 0);
    CHECK(8, CALL2(names, S_STRLEN, 0, &len) >= 0 && len > 0 && len < 127);
    name[len + 1] = 0x5a5a;
    CHECK(9, CALL3(names, S_STR, 0, name, len + 1) >= 0 && name[len] == 0 && name[len + 1] == 0x5a5a);
    CHECK(10, CALL3(coll, C_FIND, name, &index, &exists) >= 0 && exists && index == 0);
    CHECK(11, CALL3(names, S_FIND, L"en-us", &index, &exists) >= 0);
    RELEASE(names);

    /* Police : poids, style, métriques (garde), caractère, famille. */
    CHECK(12, CALL4(fam, FA_FIRST, 400, 5, 0, &font) >= 0 && font != 0);
    CHECK(13, (UINT)CALL0(font, FO_WEIGHT) >= 100 && (UINT)CALL0(font, FO_WEIGHT) <= 950);
    CHECK(14, (UINT)CALL0(font, FO_STYLE) <= 2);
    fm.guard = GUARD;
    CALL1(font, FO_METRICS, &fm.m);
    CHECK(15, fm.m.designUnitsPerEm >= 16 && fm.guard == GUARD);
    CHECK(16, CALL2(font, FO_HASCHAR, 'A', &exists) >= 0 && exists);
    CHECK(17, CALL1(font, FO_FAMILY, &fam2) >= 0 && fam2 != 0);
    CHECK(18, (UINT)CALL0(fam2, L_COUNT) > 0);
    CHECK(19, CALL1(fam2, L_COLL, &coll2) >= 0 && coll2 != 0);
    RELEASE(coll2);
    RELEASE(fam2);

    /* Face : type, métriques, glyphes, table « head », retour à la police. */
    CHECK(20, CALL1(font, FO_FACE, &face) >= 0 && face != 0);
    CHECK(21, (UINT)CALL0(face, FC_TYPE) <= 7);
    gm.guard = GUARD;
    CALL1(face, FC_METRICS, &gm.m);
    CHECK(22, gm.m.designUnitsPerEm == fm.m.designUnitsPerEm && gm.guard == GUARD);
    CHECK(23, ((UINT)CALL0(face, FC_GLYPHCOUNT) & 0xffff) > 1);
    gi.g = 0;
    gi.guard = 0x5a5a;
    CHECK(24, CALL3(face, FC_INDICES, &cp, 1, &gi.g) >= 0 && gi.g != 0 && gi.guard == 0x5a5a);
    glm.guard = GUARD;
    CHECK(25, CALL4(face, FC_DESIGN, &gi.g, 1, &glm.m, 0) >= 0 && glm.m.advanceWidth > 0
                  && glm.guard == GUARD);
    CHECK(26, CALL5(face, FC_TABLE, 0x64616568 /* 'head' */, &table, &tsize, &tctx, &exists) >= 0
                  && exists && table != 0 && tsize >= 54);
    b = (const BYTE *)table;
    CHECK(27, b[12] == 0x5f && b[13] == 0x0f && b[14] == 0x3c && b[15] == 0xf5);
    CALL1(face, FC_RELTABLE, tctx);
    gm.guard = GUARD;
    CHECK(28, ((GdiMetrics)VT(face)[FC_GDIMETRICS])(face, 16.0f, 1.0f, &ident, &gm.m) >= 0
                  && gm.m.designUnitsPerEm > 0 && gm.guard == GUARD);
    CHECK(29, CALL2(coll, C_FROMFACE, face, &font2) >= 0 && font2 != 0);
    RELEASE(font2);

    /* Fichiers de la face : nombre, puis tableau. */
    CHECK(30, CALL2(face, FC_FILES, &nfiles, 0) >= 0 && nfiles >= 1 && nfiles <= 4);
    files[nfiles] = (void *)(UINT_PTR)GUARD;
    CHECK(31, CALL2(face, FC_FILES, &nfiles, files) >= 0 && files[0] != 0
                  && files[nfiles] == (void *)(UINT_PTR)GUARD);
    file = files[0];
    CHECK(32, CALL4(file, FI_ANALYZE, &supported, &ftype, &facetype, &nfaces) >= 0 && supported
                  && nfaces >= 1);
    CHECK(33, CALL2(file, FI_KEY, &key, &keysize) >= 0 && key != 0 && keysize > 0);

    /* Chargeur local : chemin du fichier, flux, octets du fichier. */
    CHECK(34, CALL1(file, FI_LOADER, &loader) >= 0 && loader != 0);
    CHECK(35, CALL2(loader, QI, &IID_IDWriteLocalFontFileLoader, &local) >= 0 && local != 0);
    CHECK(36, CALL3(local, LL_PATHLEN, key, keysize, &len) >= 0 && len > 0 && len < 511);
    CHECK(37, CALL4(local, LL_PATH, key, keysize, path, 512) >= 0 && path[len] == 0
                  && path[1] == ':');
    CHECK(38, CALL3(loader, LO_STREAM, key, keysize, &stream) >= 0 && stream != 0);
    CHECK(39, CALL1(stream, ST_SIZE, &fsize) >= 0 && fsize > 12);
    CHECK(40, ((Read)VT(stream)[ST_READ])(stream, &frag, 0, 4, &ctx) >= 0 && frag != 0);
    b = (const BYTE *)frag;
    CHECK(41, (b[0] == 0 && b[1] == 1 && b[2] == 0 && b[3] == 0) || (b[0] == 'O' && b[1] == 'T')
                  || (b[0] == 't' && b[1] == 't') || (b[0] == 't' && b[1] == 'r'));
    CALL1(stream, ST_RELEASE, ctx);

    /* Fichier rouvert par son chemin, face recréée par la fabrique. */
    RELEASE(face);
    face = 0;
    CHECK(42, CALL3(f, F_FILEREF, path, 0, &files[1]) >= 0 && files[1] != 0);
    CHECK(43, CALL6(f, F_FACE, facetype, 1, &files[1], 0, 0, &face) >= 0 && face != 0);
    CHECK(44, CALL3(face, FC_INDICES, &cp, 1, &gi.g) >= 0 && gi.g != 0);

    /* Étape 3 : masque alpha du glyphe « A » à 32 pixels (aliasé, 1 octet
     * par pixel), sans dépasser le tampon donné. */
    run.face = face;
    run.em = 32.0f;
    run.count = 1;
    run.indices = &gi.g;
    run.advances = &adv;
    run.offsets = 0;
    run.sideways = 0;
    run.bidi = 0;
    CHECK(52, ((RunAnalysis)VT(f)[F_RUNANALYSIS])(f, &run, 1.0f, 0, 1 /* ALIASED */, 0, 0.0f, 32.0f,
                                                  &ra) >= 0 && ra != 0);
    CHECK(53, CALL2(ra, RA_BOUNDS, 0 /* ALIASED_1x1 */, &rc) >= 0 && rc.right > rc.left
                  && rc.bottom > rc.top && rc.right - rc.left <= 64 && rc.bottom - rc.top <= 64);
    alpha[(rc.right - rc.left) * (rc.bottom - rc.top)] = 0x5a;
    CHECK(54, CALL4(ra, RA_TEXTURE, 0, &rc, alpha, (rc.right - rc.left) * (rc.bottom - rc.top)) >= 0
                  && alpha[(rc.right - rc.left) * (rc.bottom - rc.top)] == 0x5a);
    for (ai = 0; ai < (UINT)((rc.right - rc.left) * (rc.bottom - rc.top)); ai++) inked += alpha[ai] != 0;
    CHECK(55, inked > 8);
    RELEASE(ra);

    /* Étape 4 : contour du glyphe vers le collecteur x86. */
    CHECK(56, ((Outline)VT(face)[FC_OUTLINE])(face, 32.0f, &gi.g, 0, 0, 1, 0, 0, &sink) >= 0);
    CHECK(57, sk_fill == 1 && sk_begin >= 1 && sk_begin == sk_end && sk_lines + sk_beziers >= 3
                  && sk_bad == 0);

    /* Étape 5 : passerelle GDI, LOGFONTW dans les deux sens. */
    /* Le nom rendu est celui de la police réelle : une famille Windows de la
       collection (Segoe UI, #3078) revient sous le nom de sa remplaçante. */
    CHECK(58, CALL1(f, F_GDIINTEROP, &gdi) >= 0 && gdi != 0);
    for (ai = 0; ai < sizeof lf; ai++) ((BYTE *)&lf)[ai] = 0;
    lf.weight = 700;
    for (ai = 0; ai < 31 && name[ai]; ai++) lf.face[ai] = name[ai];
    CHECK(59, CALL2(gdi, GI_FROMLOGFONT, &lf, &gfont) >= 0 && gfont != 0
                  && (UINT)CALL0(gfont, FO_WEIGHT) >= 600);
    lf2.guard = GUARD;
    CHECK(60, CALL3(gdi, GI_FONTTOLF, gfont, &lf2.lf, &system) >= 0 && system == 1
                  && lf2.lf.weight >= 600 && lf2.lf.face[0] != 0 && lf2.guard == GUARD);
    lf3.guard = GUARD;
    CHECK(61, CALL2(gdi, GI_FACETOLF, face, &lf3.lf) >= 0 && lf3.lf.face[0] != 0
                  && lf3.guard == GUARD);
    RELEASE(gfont);
    RELEASE(gdi);

    /* Paramètres de rendu. */
    CHECK(45, CALL1(f, F_PARAMS, &params) >= 0 && params != 0);
    CHECK(46, (UINT)CALL0(params, RP_GEOMETRY) <= 2 && (UINT)CALL0(params, RP_MODE) <= 6);

    /* Étape 2 : police de repli, source de texte x86 lue par le runtime. */
    CHECK(47, CALL2(f, QI, &IID_IDWriteFactory2, &f2) >= 0 && f2 != 0);
    CHECK(48, CALL1(f2, F2_FALLBACK, &fb) >= 0 && fb != 0);
    CHECK(49, ((MapChars)VT(fb)[FB_MAP])(fb, &source, 0, 6, coll, name, 400, 0, 5, &maplen,
                                         &mapped, &scale) >= 0);
    CHECK(50, src_calls > 0 && maplen >= 1 && maplen <= 6 && mapped != 0 && scale == 1.0f);
    CHECK(51, (UINT)CALL0(mapped, FO_WEIGHT) >= 100);
    RELEASE(mapped);
    RELEASE(fb);
    RELEASE(f2);

    RELEASE(params);
    RELEASE(face);
    RELEASE(files[1]);
    RELEASE(stream);
    RELEASE(local);
    RELEASE(loader);
    RELEASE(files[0]);
    RELEASE(font);
    RELEASE(fam);
    RELEASE(coll);
    RELEASE(f);
    out("DirectWrite : tout est correct\n");
    ExitProcess(0);
}
