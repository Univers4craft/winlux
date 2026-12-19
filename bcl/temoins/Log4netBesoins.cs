// Témoin de ce que log4net lit au démarrage de Greenshot 1.3 :
// Attribute.GetCustomAttributes(Assembly, Type, bool) et ICollection.SyncRoot.
// Code de sortie attendu : 42.
// Sinon : le numéro (1 à 9) de la première vérification qui échoue.
using System;
using System.Collections;
using System.Collections.Generic;
using System.Reflection;

[assembly: AssemblyProduct("Témoin")]

static class Log4netBesoins
{
    static int Main()
    {
        Assembly a = typeof(Log4netBesoins).Assembly;
        Attribute[] trouves = Attribute.GetCustomAttributes(a, typeof(AssemblyProductAttribute), false);
        if (trouves.Length != 1) return 1;
        if (((AssemblyProductAttribute)trouves[0]).Product != "Témoin") return 2;
        if (Attribute.GetCustomAttributes(a, typeof(ObsoleteAttribute), false).Length != 0) return 3;
        List<int> liste = new List<int>();
        object verrou = ((ICollection)liste).SyncRoot;
        if (verrou == null) return 4;
        lock (verrou) { liste.Add(1); }
        if (((ICollection)liste).IsSynchronized) return 5;
        if (((ICollection)new Queue<int>()).SyncRoot == null) return 6;
        return 42;
    }
}
