// Témoin de Assembly.GlobalAssemblyCache et Assembly.IsDynamic (Greenshot 1.3, log4net).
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
        if (typeof(CacheGlobal).Assembly.IsDynamic) return 3;
        if (typeof(object).Assembly.IsDynamic) return 4;
        return 42;
    }
}
