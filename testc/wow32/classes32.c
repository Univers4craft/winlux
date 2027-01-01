/* Programme x86 (Forgejo #1759) : une classe COM inscrite par un programme
 * 32 bits sous HKEY_CLASSES_ROOT\CLSID va dans la vue 32 bits
 * (HKLM\Software\Classes\Wow6432Node\CLSID), sans toucher à l'inscription
 * 64 bits de la même classe ; la désinscription 32 bits laisse le 64 bits.
 * La clé 64 bits est posée par le programme lui-même avec KEY_WOW64_64KEY.
 * Code de sortie : 0 si tout va, 80 et plus selon le contrôle qui échoue.
 * Construit par scripts/test-wow32-classes.sh. */
typedef unsigned long DWORD;
typedef void *HKEY;
typedef unsigned short WCHAR;

#define HKCR ((HKEY)0x80000000)
#define HKLM ((HKEY)0x80000002)
#define KEY_READ 0x20019
#define KEY_ALL_ACCESS 0xF003F
#define KEY_WOW64_64KEY 0x0100
#define KEY_WOW64_32KEY 0x0200
#define REG_SZ 1

__declspec(dllimport) void __stdcall ExitProcess(unsigned int code);
__declspec(dllimport) long __stdcall RegCreateKeyExW(HKEY, const WCHAR *, DWORD, WCHAR *, DWORD, DWORD,
                                                     void *, HKEY *, DWORD *);
__declspec(dllimport) long __stdcall RegOpenKeyExW(HKEY, const WCHAR *, DWORD, DWORD, HKEY *);
__declspec(dllimport) long __stdcall RegSetValueExW(HKEY, const WCHAR *, DWORD, DWORD, const void *,
                                                    DWORD);
__declspec(dllimport) long __stdcall RegQueryValueExW(HKEY, const WCHAR *, DWORD *, DWORD *, void *,
                                                      DWORD *);
__declspec(dllimport) long __stdcall RegCloseKey(HKEY);
__declspec(dllimport) long __stdcall RegDeleteTreeW(HKEY, const WCHAR *);

static const WCHAR KEY[] = L"CLSID\\{1759C0DE-1759-4175-9175-175917591759}\\InprocServer32";
static const WCHAR TREE[] = L"CLSID\\{1759C0DE-1759-4175-9175-175917591759}";
static const WCHAR WOW[] =
    L"Software\\Classes\\Wow6432Node\\CLSID\\{1759C0DE-1759-4175-9175-175917591759}\\InprocServer32";

static int put(DWORD view, const WCHAR *dll, DWORD bytes) {
    HKEY k = 0;
    if (RegCreateKeyExW(HKCR, KEY, 0, 0, 0, KEY_ALL_ACCESS | view, 0, &k, 0) != 0) return 0;
    long e = RegSetValueExW(k, 0, 0, REG_SZ, dll, bytes);
    RegCloseKey(k);
    return e == 0;
}

/* Premier caractère de la valeur par défaut de InprocServer32 dans `view`,
 * 0 si la clé est introuvable. */
static WCHAR first(HKEY root, const WCHAR *path, DWORD view) {
    HKEY k = 0;
    WCHAR buf[16];
    DWORD size = sizeof(buf), type = 0;
    if (RegOpenKeyExW(root, path, 0, KEY_READ | view, &k) != 0) return 0;
    long e = RegQueryValueExW(k, 0, 0, &type, buf, &size);
    RegCloseKey(k);
    return e == 0 ? buf[0] : 0;
}

void __stdcall entry(void) {
    static const WCHAR d64[] = L"6.dll", d32[] = L"3.dll";
    if (!put(KEY_WOW64_64KEY, d64, sizeof(d64))) ExitProcess(80);
    /* Inscription par le programme 32 bits, sans choix de vue. */
    if (!put(0, d32, sizeof(d32))) ExitProcess(81);
    if (first(HKCR, KEY, KEY_WOW64_64KEY) != '6') ExitProcess(82); /* 64 bits remplacé */
    if (first(HKLM, WOW, KEY_WOW64_64KEY) != '3') ExitProcess(83); /* pas sous Wow6432Node */
    if (first(HKCR, KEY, 0) != '3') ExitProcess(84);              /* vue propre du 32 bits */
    /* Désinscription 32 bits : le 64 bits reste. */
    if (RegDeleteTreeW(HKCR, TREE) != 0) ExitProcess(85);
    if (first(HKCR, KEY, KEY_WOW64_64KEY) != '6') ExitProcess(86); /* 64 bits effacé */
    if (first(HKLM, WOW, KEY_WOW64_64KEY) != 0) ExitProcess(87);  /* 32 bits resté */
    /* Une seconde désinscription 32 bits ne trouve rien et n'efface rien. */
    RegDeleteTreeW(HKCR, TREE);
    if (first(HKCR, KEY, KEY_WOW64_64KEY) != '6') ExitProcess(88);
    ExitProcess(0);
}
