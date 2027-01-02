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

/* Caractères d'un bloc « A=1\0B=2\0\0 », double zéro compris, et nombre de
 * chaînes ; 0 si la fin n'est pas lisible dans les 256 Kio. */
static size_t block_chars(const wchar_t *b, unsigned *strings)
{
    size_t n = 0;
    *strings = 0;
    while (n < 131072 && readable(b + n, 2 * sizeof(wchar_t))) {
        if (b[n] == 0) {
            if (b[n + 1] == 0)
                return n + 2;
            ++*strings;
        }
        ++n;
    }
    return 0;
}

/* Compare le bloc trouvé dans ProcessParameters à celui de
 * GetEnvironmentStringsW, puis cherche une valeur de 32 bits égale à sa
 * taille en octets (ou en caractères) dans ProcessParameters. */
static void describe(const wchar_t *p, const wchar_t *env, const unsigned char *params)
{
    unsigned sp, se;
    size_t np = block_chars(p, &sp), ne = block_chars(env, &se);
    printf("PEB 32 bits : bloc de ProcessParameters : %u chaînes, %u caractères ; GetEnvironmentStringsW : %u chaînes, %u caractères\n",
           sp, (unsigned)np, se, (unsigned)ne);
    if (np && np == ne && !memcmp(p, env, np * sizeof(wchar_t)))
        printf("PEB 32 bits : blocs identiques\n");
    else {
        size_t i = 0;
        while (i < np && i < ne && p[i] == env[i])
            ++i;
        printf("PEB 32 bits : blocs différents à partir du caractère %u\n", (unsigned)i);
    }
    printf("PEB 32 bits : ProcessParameters+0x0 = 0x%lx, +0x4 = 0x%lx, +0x8 = 0x%lx\n",
           *(const unsigned long *)params, *(const unsigned long *)(params + 4),
           *(const unsigned long *)(params + 8));
    for (unsigned off = 0; off + 4 <= 0x400; off += 4) {
        unsigned long v = *(const unsigned long *)(params + off);
        if (np && (v == np * sizeof(wchar_t) || v == np))
            printf("PEB 32 bits : taille du bloc (%lu) à +0x%x\n", v, off);
    }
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
                describe(p, env, params);
            }
        }
    }
    if (!found)
        printf("PEB 32 bits : environnement absent de ProcessParameters\n");
    FreeEnvironmentStringsW(env);
    printf("PEB 32 bits : mesure faite\n");
    return 0;
}
