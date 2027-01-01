/* Programme x86 (Forgejo #1755) : un argument `*mut usize` du runtime est,
 * pour le pont x86, une seule case de la taille d'un pointeur prêtée le temps
 * de l'appel. Trois familles d'arguments n'en sont pas une, et ce programme
 * en essaie une fonction de chaque :
 *   - structure d'entrée lue et écrite plus tard : l'OVERLAPPED de
 *     WaitCommEvent ;
 *   - tableau rendu : les adresses de GetWriteWatch ;
 *   - structures rendues à plusieurs champs de la taille d'un pointeur :
 *     MODULEINFO (K32GetModuleInformation), CLIENT_ID (RtlCreateUserThread),
 *     IO_STATUS_BLOCK (NtNotifyChangeKey).
 * Code de sortie : 0 si tout va, 30 et plus selon le contrôle qui échoue.
 * Construit par scripts/test-wow32-cases.sh. */
typedef unsigned long DWORD;
typedef void *HANDLE;
typedef unsigned long ULONG_PTR;

typedef struct {
    ULONG_PTR Internal, InternalHigh;
    DWORD Offset, OffsetHigh;
    HANDLE hEvent;
} OVERLAPPED;
typedef struct {
    void *lpBaseOfDll;
    DWORD SizeOfImage;
    void *EntryPoint;
} MODULEINFO;
typedef struct {
    HANDLE UniqueProcess, UniqueThread;
} CLIENT_ID;
typedef struct {
    long Status;
    ULONG_PTR Information;
} IO_STATUS_BLOCK;

__declspec(dllimport) void __stdcall ExitProcess(unsigned int code);
__declspec(dllimport) HANDLE __stdcall CreateFileA(const char *, DWORD, DWORD, void *, DWORD, DWORD,
                                                   HANDLE);
__declspec(dllimport) int __stdcall SetCommMask(HANDLE, DWORD);
__declspec(dllimport) int __stdcall WaitCommEvent(HANDLE, DWORD *, OVERLAPPED *);
__declspec(dllimport) HANDLE __stdcall CreateEventA(void *, int, int, const char *);
__declspec(dllimport) DWORD __stdcall WaitForSingleObject(HANDLE, DWORD);
__declspec(dllimport) DWORD __stdcall GetLastError(void);
__declspec(dllimport) void *__stdcall VirtualAlloc(void *, ULONG_PTR, DWORD, DWORD);
__declspec(dllimport) unsigned int __stdcall GetWriteWatch(DWORD, void *, ULONG_PTR, void **,
                                                           ULONG_PTR *, DWORD *);
__declspec(dllimport) HANDLE __stdcall GetModuleHandleA(const char *);
__declspec(dllimport) HANDLE __stdcall GetCurrentProcess(void);
__declspec(dllimport) int __stdcall K32GetModuleInformation(HANDLE, HANDLE, MODULEINFO *, DWORD);
__declspec(dllimport) DWORD __stdcall GetThreadId(HANDLE);
__declspec(dllimport) long __stdcall RtlCreateUserThread(HANDLE, void *, unsigned char, DWORD,
                                                         ULONG_PTR, ULONG_PTR, void *, void *,
                                                         HANDLE *, CLIENT_ID *);
__declspec(dllimport) long __stdcall NtNotifyChangeKey(HANDLE, HANDLE, void *, void *,
                                                       IO_STATUS_BLOCK *, DWORD, unsigned char,
                                                       void *, DWORD, unsigned char);
__declspec(dllimport) long __stdcall RegOpenKeyExA(HANDLE, const char *, DWORD, DWORD, HANDLE *);

#define CHECK(n, cond) \
    if (!(cond))       \
    ExitProcess(n)

void __stdcall entry(void);

static long __stdcall fil(void *param)
{
    (void)param;
    return 0;
}

void __stdcall entry(void)
{
    /* Structure d'entrée : OVERLAPPED de WaitCommEvent sur COM9 (un fichier
     * ordinaire nommé par WINLUX_COM9, lisible tout de suite). */
    HANDLE port = CreateFileA("\\\\.\\COM9", 0x80000000UL, 0, 0, 3, 0x40000000UL, 0);
    CHECK(30, port != (HANDLE)-1);
    CHECK(31, SetCommMask(port, 1 /* EV_RXCHAR */));
    {
        OVERLAPPED ov = {0x7777, 0x7777, 0x11111111, 0x22222222, 0};
        DWORD mask = 0;
        ov.hEvent = CreateEventA(0, 1, 0, 0);
        CHECK(32, ov.hEvent != 0);
        if (!WaitCommEvent(port, &mask, &ov))
            CHECK(33, GetLastError() == 997 /* ERROR_IO_PENDING */);
        CHECK(34, WaitForSingleObject(ov.hEvent, 5000) == 0);
        CHECK(35, ov.Internal == 0);
        CHECK(36, ov.Offset == 0x11111111 && ov.OffsetHigh == 0x22222222);
        CHECK(37, mask == 1);
    }
    /* Tableau rendu : quatre pages écrites, quatre adresses de 4 octets. */
    {
        char *base = VirtualAlloc(0, 4 * 4096, 0x3000 | 0x200000 /* MEM_WRITE_WATCH */, 4);
        void *addr[6];
        ULONG_PTR n = 4;
        DWORD gran = 0;
        int i;
        CHECK(40, base != 0);
        for (i = 0; i < 4; i++)
            base[i * 4096] = 1;
        for (i = 0; i < 6; i++)
            addr[i] = (void *)0x5a5a5a5a;
        CHECK(41, GetWriteWatch(0, base, 4 * 4096, addr, &n, &gran) == 0);
        CHECK(42, n == 4 && gran == 4096);
        for (i = 0; i < 4; i++)
            CHECK(43 + i, addr[i] == base + i * 4096);
        CHECK(47, addr[4] == (void *)0x5a5a5a5a);
    }
    /* Structures rendues. */
    {
        MODULEINFO mi = {0, 0, 0};
        HANDLE me = GetModuleHandleA(0);
        CHECK(50, K32GetModuleInformation(GetCurrentProcess(), me, &mi, sizeof mi));
        CHECK(51, mi.lpBaseOfDll == me && mi.SizeOfImage != 0);
        CHECK(52, mi.EntryPoint == (void *)entry);
    }
    {
        HANDLE t = 0;
        CLIENT_ID cid = {(HANDLE)0x7777, (HANDLE)0x7777};
        /* Fil créé suspendu et jamais lancé : seul CLIENT_ID est contrôlé
         * ici. */
        CHECK(55, RtlCreateUserThread((HANDLE)-1, 0, 1, 0, 0, 0, (void *)fil, 0, &t, &cid) == 0);
        CHECK(56, t != 0 && cid.UniqueThread != (HANDLE)0x7777);
        CHECK(57, (DWORD)(ULONG_PTR)cid.UniqueThread == GetThreadId(t));
    }
    {
        HANDLE key = 0;
        IO_STATUS_BLOCK io = {0x7777, 0x7777};
        CHECK(60, RegOpenKeyExA((HANDLE)0x80000001UL, "Software", 0, 0x20019, &key) == 0);
        CHECK(61, NtNotifyChangeKey(key, 0, 0, 0, &io, 4, 1, 0, 0, 1) == 0x103);
        CHECK(62, io.Status == 0x103 && io.Information == 0);
    }
    ExitProcess(0);
}
