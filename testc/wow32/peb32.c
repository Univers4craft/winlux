/* Mesure x86 (Forgejo #1111) : ProcessParameters du PEB 32 bits contient-il
 * un pointeur vers le bloc d'environnement ? Le programme lit son propre
 * PEB (fs:[0x30], champ ProcessParameters documenté dans winternl.h), puis
 * cherche, dans les 0x400 premiers octets de la structure, une valeur de
 * 32 bits qui pointe vers une mémoire lisible dont le contenu commence comme
 * le bloc de GetEnvironmentStringsW. Aucune disposition n'est supposée : le
 * décalage trouvé, ou son absence, est le résultat.
 *
 * Sortie : une ligne « PEB 32 bits : environnement à +0x… » ou « PEB 32 bits :
 * environnement absent de ProcessParameters », puis « mesure faite ». Code 0
 * dans les deux cas (c'est une mesure, pas un contrôle), 1 si le bloc de
 * GetEnvironmentStringsW lui-même manque. Lancé sous Windows 11 le
 * 02/01/2027, il a trouvé l'environnement à +0x48 ; scripts/test-wow32.sh
 * exige le même résultat sous Winlux. */
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

static int readable(const void *p, size_t n)
{
    MEMORY_BASIC_INFORMATION mbi;
    if (!p || VirtualQuery(p, &mbi, sizeof mbi) != sizeof mbi)
        return 0;
    if (mbi.State != MEM_COMMIT || (mbi.Protect & (PAGE_NOACCESS | PAGE_GUARD)))
        return 0;
    return (const char *)p + n <= (const char *)mbi.BaseAddress + mbi.RegionSize;
}

int main(void)
{
    wchar_t *env = GetEnvironmentStringsW();
    if (!env || !wcschr(env, L'=')) {
        printf("PEB 32 bits : GetEnvironmentStringsW sans bloc\n");
        return 1;
    }
    /* Premier élément du bloc, « NOM=valeur ». */
    size_t first = wcslen(env);
    unsigned char *peb;
    __asm__ volatile("movl %%fs:0x30, %0" : "=r"(peb));
    unsigned char *params = *(unsigned char **)(peb + 0x10);
    printf("PEB 32 bits : ProcessParameters %s\n", params ? "présent" : "nul");
    int found = 0;
    if (params && readable(params, 0x400)) {
        for (unsigned off = 0; off + 4 <= 0x400; off += 4) {
            const wchar_t *p = *(const wchar_t **)(params + off);
            if ((ULONG_PTR)p < 0x10000 || !readable(p, (first + 1) * sizeof(wchar_t)))
                continue;
            if (!memcmp(p, env, (first + 1) * sizeof(wchar_t))) {
                printf("PEB 32 bits : environnement à +0x%x\n", off);
                found = 1;
            }
        }
    }
    if (!found)
        printf("PEB 32 bits : environnement absent de ProcessParameters\n");
    FreeEnvironmentStringsW(env);
    printf("PEB 32 bits : mesure faite\n");
    return 0;
}
