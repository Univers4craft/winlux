/* #1432 : une boîte de message modale ouverte quand le serveur X s'arrête.
 * Le test (scripts/test-x-perdu-boite.sh) arrête Xvfb pendant que la boîte
 * attend : le processus doit se terminer, pas tourner à 100 % d'un cœur. */
#include <windows.h>

int main(void)
{
    MessageBoxW(NULL, L"Attente d'une réponse", L"x-perdu", MB_OK | MB_ICONERROR);
    return 0;
}
