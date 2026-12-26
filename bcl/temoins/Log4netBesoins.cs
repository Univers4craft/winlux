// Témoin de ce que log4net lit au démarrage de Greenshot 1.3 :
// Attribute.GetCustomAttributes(Assembly, Type, bool), ICollection.SyncRoot
// String.Intern, ReaderWriterLockSlim, Stack et IList.
// Code de sortie attendu : 42.
// Sinon : le numéro (1 à 9) de la première vérification qui échoue.
using System;
using System.Collections;
using System.Collections.Generic;
using System.Reflection;
using System.Threading;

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
        ReaderWriterLockSlim rw = new ReaderWriterLockSlim();
        rw.EnterReadLock();
        if (!rw.IsReadLockHeld || rw.CurrentReadCount != 1) return 10;
        rw.ExitReadLock();
        rw.EnterWriteLock();
        if (!rw.IsWriteLockHeld) return 11;
        try { rw.EnterWriteLock(); return 12; } catch (LockRecursionException) { }
        rw.ExitWriteLock();
        if (rw.IsWriteLockHeld) return 13;
        Stack pile = new Stack();
        pile.Push("a"); pile.Push("b");
        object[] t = pile.ToArray();
        if (t.Length != 2 || (string)t[0] != "b" || (string)pile.Pop() != "b" || pile.Count != 1) return 14;
        IList il = new List<string>();
        il.Add("x"); il.Insert(0, "w");
        if (il.IndexOf("x") != 1 || !il.Contains("w") || il.Contains(3)) return 15;
        il.Remove("w");
        if (il.Count != 1 || il.IsReadOnly) return 16;
        string[] dest = new string[3];
        ((ICollection)il).CopyTo(dest, 1);
        if (dest[1] != "x") return 17;
        return 42;
    }
}
