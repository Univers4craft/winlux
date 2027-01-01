/* Programme x86 (Forgejo #1751) : inscrit un filtre DirectShow par
 * IFilterMapper2::RegisterFilter, comme un module de caméra virtuelle, avec
 * ses GUID constants dans la section en lecture seule, vérifie la clé
 * d'instance puis la retire par UnregisterFilter. Code de sortie : 0 si tout
 * va, 22 à 27 selon l'étape qui échoue. Construit par
 * scripts/test-wow32-filtre.sh. GUID : windows-rs (Win32/Media/DirectShow). */
typedef struct {
    unsigned long a;
    unsigned short b, c;
    unsigned char d[8];
} GUID;
typedef long HRESULT;
typedef void *HKEY;

__declspec(dllimport) void __stdcall ExitProcess(unsigned int code);
__declspec(dllimport) HRESULT __stdcall CoInitialize(void *reserved);
__declspec(dllimport) HRESULT __stdcall CoCreateInstance(const GUID *clsid, void *outer,
                                                         unsigned long ctx, const GUID *iid,
                                                         void **out);
__declspec(dllimport) long __stdcall RegOpenKeyExW(HKEY key, const unsigned short *sub,
                                                   unsigned long opt, unsigned long sam,
                                                   HKEY *out);
__declspec(dllimport) long __stdcall RegCloseKey(HKEY key);

static const GUID CLSID_FilterMapper2 = {0xCDA42200, 0xBD88, 0x11D0,
                                         {0xBD, 0x4E, 0x00, 0xA0, 0xC9, 0x11, 0xCE, 0x86}};
static const GUID IID_IFilterMapper2 = {0xB79BB0B0, 0x33C1, 0x11D1,
                                        {0xAB, 0xE1, 0x00, 0xA0, 0xC9, 0x05, 0xF3, 0x75}};
static const GUID CLSID_VideoInputDeviceCategory = {
    0x860BB310, 0x5D01, 0x11D0, {0xBD, 0x3B, 0x00, 0xA0, 0xC9, 0x11, 0xCE, 0x86}};
/* CLSID d'essai du filtre. */
static const GUID CLSID_Essai = {0x776C1751, 1, 2, {3, 4, 5, 6, 7, 8, 9, 10}};

/* REGFILTER2 version 1 avec une broche (strmif.h). */
typedef struct {
    const GUID *major, *minor;
} REGPINTYPES;
typedef struct {
    const unsigned short *name;
    int rendered, output, zero, many;
    const GUID *connects_to_filter;
    const unsigned short *connects_to_pin;
    unsigned int types;
    const REGPINTYPES *type;
} REGFILTERPINS;
typedef struct {
    unsigned long version, merit, pins;
    const REGFILTERPINS *pin;
} REGFILTER2;

static const GUID MEDIATYPE_Video = {0x73646976, 0x0000, 0x0010,
                                     {0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71}};
static const REGPINTYPES types = {&MEDIATYPE_Video, &MEDIATYPE_Video};
static const REGFILTERPINS pin = {0, 0, 1, 0, 0, &CLSID_VideoInputDeviceCategory, 0, 1, &types};
static const unsigned short nom[] = {'E', 's', 's', 'a', 'i', 0};
static const unsigned short cle[] = L"CLSID\\{860BB310-5D01-11D0-BD3B-00A0C911CE86}\\Instance\\"
                                    L"{776C1751-0001-0002-0304-05060708090A}";

typedef struct FM FM;
typedef struct {
    HRESULT(__stdcall *qi)(FM *, const GUID *, void **);
    unsigned long(__stdcall *addref)(FM *);
    unsigned long(__stdcall *release)(FM *);
    HRESULT(__stdcall *create_category)(FM *, const GUID *, unsigned long, const unsigned short *);
    HRESULT(__stdcall *unregister)(FM *, const GUID *, const unsigned short *, const GUID *);
    HRESULT(__stdcall *reg)(FM *, const GUID *, const unsigned short *, void **, const GUID *,
                            const unsigned short *, const REGFILTER2 *);
} FMVtbl;
struct FM {
    const FMVtbl *v;
};

static int key_exists(void)
{
    HKEY k = 0;
    if (RegOpenKeyExW((HKEY)0x80000000UL, cle, 0, 0x20019, &k) != 0)
        return 0;
    RegCloseKey(k);
    return 1;
}

void __stdcall entry(void)
{
    FM *fm = 0;
    void *moniker = 0;
    REGFILTER2 rf2 = {1, 0x00200000, 1, &pin};
    CoInitialize(0);
    if (CoCreateInstance(&CLSID_FilterMapper2, 0, 1, &IID_IFilterMapper2, (void **)&fm) != 0 || !fm)
        ExitProcess(22);
    if (fm->v->reg(fm, &CLSID_Essai, nom, &moniker, &CLSID_VideoInputDeviceCategory, 0, &rf2) != 0)
        ExitProcess(23);
    if (!key_exists())
        ExitProcess(24);
    if (fm->v->unregister(fm, &CLSID_VideoInputDeviceCategory, 0, &CLSID_Essai) != 0)
        ExitProcess(25);
    if (key_exists())
        ExitProcess(26);
    if (fm->v->release(fm) != 0)
        ExitProcess(27);
    ExitProcess(0);
}
