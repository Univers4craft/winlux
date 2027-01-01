/* Programme et DLL x86 minimaux (Forgejo #1750) : lancés par un chemin
 * Windows, ou la DLL par regsvr32, ils doivent finir tout de suite. Le
 * runtime se relançait sans fin quand early_init ne retrouvait pas l'image
 * dans ses arguments. Construit par scripts/test-wow32-relance.sh. */
__declspec(dllimport) void __stdcall ExitProcess(unsigned int code);

#ifdef RELANCE_DLL
int __stdcall DllMain(void *inst, unsigned long reason, void *reserved)
{
    (void)inst;
    (void)reason;
    (void)reserved;
    return 1;
}

long __stdcall DllRegisterServer(void)
{
    return 0;
}
#else
void __stdcall entry(void)
{
    ExitProcess(0);
}
#endif
