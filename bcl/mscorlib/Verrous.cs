// System.Threading.ReaderWriterLockSlim et System.Collections.Stack de la
// mscorlib Winlux. Licence GPL 3.
//
// Écrit d'après la documentation publique de .NET Framework 4.x (MS Learn :
// « ReaderWriterLockSlim Class », « LockRecursionPolicy Enum »,
// « Stack Class »). Premier besoin : log4net (Greenshot 1.3, #389).
using System;
using System.Collections;

namespace System.Threading
{
    public enum LockRecursionPolicy { NoRecursion = 0, SupportsRecursion = 1 }

    public class SynchronizationLockException : SystemException
    {
        public SynchronizationLockException() : base("Object synchronization method was called from an unsynchronized block of code.") { }
        public SynchronizationLockException(string message) : base(message) { }
    }

    public class LockRecursionException : Exception
    {
        public LockRecursionException() : base("Recursive lock acquisition is not allowed in this mode.") { }
        public LockRecursionException(string message) : base(message) { }
    }

    // Plusieurs lecteurs ou un seul écrivain, sur un moniteur. Un écrivain
    // en attente bloque les nouveaux lecteurs, pour ne pas être affamé.
    public class ReaderWriterLockSlim : IDisposable
    {
        private readonly object verrou = new object();
        private readonly LockRecursionPolicy politique;
        private int lecteurs;
        private int ecrivainsEnAttente;
        // Fils repérés par leur numéro géré (0 : aucun), lectures par fil.
        private int ecrivain;
        private int profondeurEcriture;
        private int evolutif;
        private readonly System.Collections.Generic.Dictionary<int, int> lectures =
            new System.Collections.Generic.Dictionary<int, int>();

        private static int Moi { get { return Environment.CurrentManagedThreadId; } }

        private int lecturesDuFil
        {
            get { int n; lock (verrou) return lectures.TryGetValue(Moi, out n) ? n : 0; }
            set { lock (verrou) { if (value == 0) lectures.Remove(Moi); else lectures[Moi] = value; } }
        }

        public ReaderWriterLockSlim() : this(LockRecursionPolicy.NoRecursion) { }
        public ReaderWriterLockSlim(LockRecursionPolicy recursionPolicy) { politique = recursionPolicy; }

        public LockRecursionPolicy RecursionPolicy { get { return politique; } }
        public bool IsReadLockHeld { get { return lecturesDuFil > 0; } }
        public bool IsWriteLockHeld { get { return ecrivain == Moi; } }
        public bool IsUpgradeableReadLockHeld { get { return evolutif == Moi; } }
        public int CurrentReadCount { get { return lecteurs; } }
        public int RecursiveReadCount { get { return lecturesDuFil; } }
        public int RecursiveWriteCount { get { return IsWriteLockHeld ? profondeurEcriture : 0; } }
        public int WaitingWriteCount { get { return ecrivainsEnAttente; } }

        public void EnterReadLock() { TryEnterReadLock(-1); }
        public bool TryEnterReadLock(TimeSpan timeout) { return TryEnterReadLock((int)timeout.TotalMilliseconds); }

        public bool TryEnterReadLock(int millisecondsTimeout)
        {
            int moi = Moi;
            lock (verrou)
            {
                if (lecturesDuFil > 0 && politique == LockRecursionPolicy.NoRecursion)
                    throw new LockRecursionException();
                // L'écrivain ou le lecteur évolutif peut lire sans attendre.
                if (ecrivain != moi && evolutif != moi)
                {
                    while (ecrivain != 0 || ecrivainsEnAttente > 0)
                        if (!Monitor.Wait(verrou, millisecondsTimeout)) return false;
                }
                lecteurs++;
                lecturesDuFil++;
                return true;
            }
        }

        public void ExitReadLock()
        {
            lock (verrou)
            {
                if (lecturesDuFil <= 0) throw new SynchronizationLockException("The read lock is being released without being held.");
                lecteurs--;
                lecturesDuFil--;
                Monitor.PulseAll(verrou);
            }
        }

        public void EnterWriteLock() { TryEnterWriteLock(-1); }
        public bool TryEnterWriteLock(TimeSpan timeout) { return TryEnterWriteLock((int)timeout.TotalMilliseconds); }

        public bool TryEnterWriteLock(int millisecondsTimeout)
        {
            int moi = Moi;
            lock (verrou)
            {
                if (ecrivain == moi)
                {
                    if (politique == LockRecursionPolicy.NoRecursion) throw new LockRecursionException();
                    profondeurEcriture++;
                    return true;
                }
                if (lecturesDuFil > 0 && evolutif != moi) throw new LockRecursionException("Write lock may not be acquired with read lock held.");
                ecrivainsEnAttente++;
                try
                {
                    // Le lecteur évolutif attend que ses propres lectures soient seules.
                    int miennes = evolutif == moi ? lecturesDuFil : 0;
                    while (ecrivain != 0 || lecteurs > miennes)
                        if (!Monitor.Wait(verrou, millisecondsTimeout)) return false;
                }
                finally { ecrivainsEnAttente--; }
                ecrivain = moi;
                profondeurEcriture = 1;
                return true;
            }
        }

        public void ExitWriteLock()
        {
            lock (verrou)
            {
                if (ecrivain != Moi) throw new SynchronizationLockException("The write lock is being released without being held.");
                if (--profondeurEcriture == 0) ecrivain = 0;
                Monitor.PulseAll(verrou);
            }
        }

        public void EnterUpgradeableReadLock() { TryEnterUpgradeableReadLock(-1); }
        public bool TryEnterUpgradeableReadLock(TimeSpan timeout) { return TryEnterUpgradeableReadLock((int)timeout.TotalMilliseconds); }

        public bool TryEnterUpgradeableReadLock(int millisecondsTimeout)
        {
            int moi = Moi;
            lock (verrou)
            {
                if (evolutif == moi && politique == LockRecursionPolicy.NoRecursion) throw new LockRecursionException();
                while ((evolutif != 0 && evolutif != moi) || (ecrivain != 0 && ecrivain != moi))
                    if (!Monitor.Wait(verrou, millisecondsTimeout)) return false;
                evolutif = moi;
                lecteurs++;
                lecturesDuFil++;
                return true;
            }
        }

        public void ExitUpgradeableReadLock()
        {
            lock (verrou)
            {
                if (evolutif != Moi) throw new SynchronizationLockException("The upgradeable lock is being released without being held.");
                evolutif = 0;
                lecteurs--;
                lecturesDuFil--;
                Monitor.PulseAll(verrou);
            }
        }

        public void Dispose() { }
    }
}

namespace System.Collections
{
    // Pile non générique (Learn, « Stack Class ») : le dernier entré sort
    // le premier ; l'énumération et ToArray vont du sommet vers le fond.
    public class Stack : ICollection, ICloneable
    {
        private object[] elements;
        private int nombre;

        public Stack() : this(10) { }
        public Stack(int initialCapacity)
        {
            if (initialCapacity < 0) throw new ArgumentOutOfRangeException("initialCapacity");
            elements = new object[initialCapacity < 1 ? 1 : initialCapacity];
        }
        public Stack(ICollection col) : this(col == null ? 0 : col.Count)
        {
            if (col == null) throw new ArgumentNullException("col");
            foreach (object o in col) Push(o);
        }

        public virtual int Count { get { return nombre; } }
        public virtual object SyncRoot { get { return this; } }
        public virtual bool IsSynchronized { get { return false; } }

        public virtual void Push(object obj)
        {
            if (nombre == elements.Length)
            {
                object[] plus = new object[elements.Length * 2];
                Array.Copy(elements, plus, nombre);
                elements = plus;
            }
            elements[nombre++] = obj;
        }

        public virtual object Pop()
        {
            if (nombre == 0) throw new InvalidOperationException("Stack empty.");
            object o = elements[--nombre];
            elements[nombre] = null;
            return o;
        }

        public virtual object Peek()
        {
            if (nombre == 0) throw new InvalidOperationException("Stack empty.");
            return elements[nombre - 1];
        }

        public virtual void Clear()
        {
            Array.Clear(elements, 0, nombre);
            nombre = 0;
        }

        public virtual bool Contains(object obj)
        {
            for (int i = 0; i < nombre; i++)
                if (obj == null ? elements[i] == null : obj.Equals(elements[i])) return true;
            return false;
        }

        public virtual object[] ToArray()
        {
            object[] r = new object[nombre];
            for (int i = 0; i < nombre; i++) r[i] = elements[nombre - 1 - i];
            return r;
        }

        public virtual void CopyTo(Array array, int index)
        {
            if (array == null) throw new ArgumentNullException("array");
            object[] r = ToArray();
            for (int i = 0; i < r.Length; i++) array.SetValue(r[i], index + i);
        }

        public virtual object Clone()
        {
            Stack s = new Stack(elements.Length);
            Array.Copy(elements, s.elements, nombre);
            s.nombre = nombre;
            return s;
        }

        public virtual IEnumerator GetEnumerator() { return ((IEnumerable)ToArray()).GetEnumerator(); }

        public static Stack Synchronized(Stack stack)
        {
            if (stack == null) throw new ArgumentNullException("stack");
            return stack;
        }
    }
}
