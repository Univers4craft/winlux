// Témoin de ce que log4net lit au démarrage de Greenshot 1.3 :
// Attribute.GetCustomAttributes(Assembly, Type, bool), ICollection.SyncRoot
// et String.Intern.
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
        string a1 = new string(new char[] { 'I', 'N', 'F', 'O' });
        string a2 = new string(new char[] { 'I', 'N', 'F', 'O' });
        string i1 = string.Intern(a1);
        if (!object.ReferenceEquals(string.Intern(a2), i1)) return 7;
        if (i1 != "INFO") return 8;
        if (string.IsInterned(new string('z', 3) + "-jamais") != null) return 9;
        return 42;
    }
}
