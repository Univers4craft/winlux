/* Programme x86 (Forgejo #1756) : un fil créé par RtlCreateUserThread doit
 * exécuter sa routine x86 et se terminer. Le runtime y sautait depuis un fil
 * 64 bits sans passerelle et plantait. Code de sortie : 0 si tout va, 70 et
 * plus selon le contrôle qui échoue. Construit par
 * scripts/test-wow32-fil-rtl.sh. */
typedef unsigned long DWORD;
typedef void *HANDLE;
typedef unsigned long ULONG_PTR;
typedef struct {
    HANDLE UniqueProcess, UniqueThread;
} CLIENT_ID;

__declspec(dllimport) void __stdcall ExitProcess(unsigned int code);
__declspec(dllimport) DWORD __stdcall WaitForSingleObject(HANDLE, DWORD);
__declspec(dllimport) int __stdcall GetExitCodeThread(HANDLE, DWORD *);
__declspec(dllimport) long __stdcall RtlCreateUserThread(HANDLE, void *, unsigned char, DWORD,
                                                         ULONG_PTR, ULONG_PTR, void *, void *,
                                                         HANDLE *, CLIENT_ID *);

static volatile DWORD vu;

static long __stdcall fil(void *param)
{
    vu = (DWORD)(ULONG_PTR)param;
    return 0x55;
}

void __stdcall entry(void)
{
    HANDLE t = 0;
    CLIENT_ID cid = {0, 0};
    DWORD code = 0;
    if (RtlCreateUserThread((HANDLE)-1, 0, 0, 0, 0, 0, (void *)fil, (void *)0x1756, &t, &cid) != 0 ||
        !t)
        ExitProcess(70);
    if (WaitForSingleObject(t, 5000) != 0)
        ExitProcess(71);
    if (vu != 0x1756)
        ExitProcess(72);
    if (!GetExitCodeThread(t, &code) || code != 0x55)
        ExitProcess(73);
    ExitProcess(0);
}
