// Témoin de Assembly.GlobalAssemblyCache (Greenshot 1.3).
// Code de sortie attendu : 42.
// Sinon : le numéro (1 à 9) de la première vérification qui échoue.
// Greenshot lit GlobalAssemblyCache sur ses assemblages au démarrage : notre
// mscorlib ne l'avait pas, le programme s'arrêtait sur MissingMethodException.
using System;
using System.Reflection;

static class CacheGlobal
{
    static int Main()
    {
        if (typeof(CacheGlobal).Assembly.GlobalAssemblyCache) return 1;
        if (typeof(object).Assembly.GlobalAssemblyCache) return 2;
        return 42;
    }
}
