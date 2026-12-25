// BCL Winlux : System.Collections.Generic.SortedDictionary<TKey, TValue>
// (KeePass, #167). Licence GPL 3. Écrit d'après la documentation publique de
// l'API (« SortedDictionary<TKey,TValue> Class ») ; aucun code de Microsoft,
// de Mono ou de Wine.
//
// Les clés restent triées selon le comparateur (Comparer<TKey>.Default par
// défaut) dans deux listes parallèles ; la recherche est dichotomique.
// Learn décrit un arbre binaire : seule la complexité diffère, pas le
// comportement observable (ordre de parcours, exceptions).

namespace System.Collections.Generic
{
    public class SortedDictionary<TKey, TValue> : IDictionary<TKey, TValue>, IReadOnlyDictionary<TKey, TValue>
    {
        private readonly List<TKey> _keys = new List<TKey>();
        private readonly List<TValue> _values = new List<TValue>();
        private readonly IComparer<TKey> _comparer;
        private int _version;

        public SortedDictionary() : this((IComparer<TKey>)null) { }

        public SortedDictionary(IComparer<TKey> comparer)
        {
            _comparer = comparer != null ? comparer : Comparer<TKey>.Default;
        }

        public SortedDictionary(IDictionary<TKey, TValue> dictionary) : this(dictionary, null) { }

        public SortedDictionary(IDictionary<TKey, TValue> dictionary, IComparer<TKey> comparer) : this(comparer)
        {
            if (dictionary == null)
                throw new ArgumentNullException("dictionary");
            foreach (KeyValuePair<TKey, TValue> p in dictionary)
                Add(p.Key, p.Value);
        }

        public IComparer<TKey> Comparer { get { return _comparer; } }
        public int Count { get { return _keys.Count; } }
        bool ICollection<KeyValuePair<TKey, TValue>>.IsReadOnly { get { return false; } }

        // Indice de la clé, ou complément binaire du point d'insertion.
        private int Find(TKey key)
        {
            if (key == null)
                throw new ArgumentNullException("key");
            int lo = 0, hi = _keys.Count - 1;
            while (lo <= hi)
            {
                int mid = lo + ((hi - lo) >> 1);
                int c = _comparer.Compare(_keys[mid], key);
                if (c == 0) return mid;
                if (c < 0) lo = mid + 1; else hi = mid - 1;
            }
            return ~lo;
        }

        public TValue this[TKey key]
        {
            get
            {
                int i = Find(key);
                if (i < 0) throw new KeyNotFoundException();
                return _values[i];
            }
            set
            {
                int i = Find(key);
                if (i >= 0)
                {
                    _values[i] = value;
                }
                else
                {
                    _keys.Insert(~i, key);
                    _values.Insert(~i, value);
                }
                _version++;
            }
        }

        public void Add(TKey key, TValue value)
        {
            int i = Find(key);
            if (i >= 0)
                throw new ArgumentException("An item with the same key has already been added.");
            _keys.Insert(~i, key);
            _values.Insert(~i, value);
            _version++;
        }

        public bool ContainsKey(TKey key) { return Find(key) >= 0; }

        public bool ContainsValue(TValue value)
        {
            EqualityComparer<TValue> eq = EqualityComparer<TValue>.Default;
            for (int i = 0; i < _values.Count; i++)
                if (eq.Equals(_values[i], value)) return true;
            return false;
        }

        public bool TryGetValue(TKey key, out TValue value)
        {
            int i = Find(key);
            if (i < 0)
            {
                value = default(TValue);
                return false;
            }
            value = _values[i];
            return true;
        }

        public bool Remove(TKey key)
        {
            int i = Find(key);
            if (i < 0) return false;
            _keys.RemoveAt(i);
            _values.RemoveAt(i);
            _version++;
            return true;
        }

        public void Clear()
        {
            _keys.Clear();
            _values.Clear();
            _version++;
        }

        public void CopyTo(KeyValuePair<TKey, TValue>[] array, int index)
        {
            if (array == null) throw new ArgumentNullException("array");
            if (index < 0 || index > array.Length) throw new ArgumentOutOfRangeException("index");
            if (array.Length - index < Count) throw new ArgumentException("Destination array is not long enough.");
            for (int i = 0; i < _keys.Count; i++)
                array[index + i] = new KeyValuePair<TKey, TValue>(_keys[i], _values[i]);
        }

        void ICollection<KeyValuePair<TKey, TValue>>.Add(KeyValuePair<TKey, TValue> item) { Add(item.Key, item.Value); }

        bool ICollection<KeyValuePair<TKey, TValue>>.Contains(KeyValuePair<TKey, TValue> item)
        {
            int i = Find(item.Key);
            return i >= 0 && EqualityComparer<TValue>.Default.Equals(_values[i], item.Value);
        }

        bool ICollection<KeyValuePair<TKey, TValue>>.Remove(KeyValuePair<TKey, TValue> item)
        {
            int i = Find(item.Key);
            if (i < 0 || !EqualityComparer<TValue>.Default.Equals(_values[i], item.Value)) return false;
            _keys.RemoveAt(i);
            _values.RemoveAt(i);
            _version++;
            return true;
        }

        public KeyCollection Keys { get { return new KeyCollection(this); } }
        public ValueCollection Values { get { return new ValueCollection(this); } }
        ICollection<TKey> IDictionary<TKey, TValue>.Keys { get { return Keys; } }
        ICollection<TValue> IDictionary<TKey, TValue>.Values { get { return Values; } }

        public Enumerator GetEnumerator() { return new Enumerator(this); }
        IEnumerator<KeyValuePair<TKey, TValue>> IEnumerable<KeyValuePair<TKey, TValue>>.GetEnumerator() { return new Enumerator(this); }
        IEnumerator IEnumerable.GetEnumerator() { return new Enumerator(this); }

        public struct Enumerator : IEnumerator<KeyValuePair<TKey, TValue>>
        {
            private readonly SortedDictionary<TKey, TValue> _d;
            private readonly int _version;
            private int _index;

            internal Enumerator(SortedDictionary<TKey, TValue> d)
            {
                _d = d;
                _version = d._version;
                _index = -1;
            }

            public bool MoveNext()
            {
                if (_version != _d._version)
                    throw new InvalidOperationException("Collection was modified; enumeration operation may not execute.");
                if (_index < _d._keys.Count) _index++;
                return _index < _d._keys.Count;
            }

            public KeyValuePair<TKey, TValue> Current
            {
                get { return new KeyValuePair<TKey, TValue>(_d._keys[_index], _d._values[_index]); }
            }

            object IEnumerator.Current { get { return Current; } }
            public void Reset() { _index = -1; }
            public void Dispose() { }
        }

        public sealed class KeyCollection : ICollection<TKey>, IReadOnlyCollection<TKey>
        {
            private readonly SortedDictionary<TKey, TValue> _d;
            public KeyCollection(SortedDictionary<TKey, TValue> dictionary)
            {
                if (dictionary == null) throw new ArgumentNullException("dictionary");
                _d = dictionary;
            }
            public int Count { get { return _d.Count; } }
            bool ICollection<TKey>.IsReadOnly { get { return true; } }
            void ICollection<TKey>.Add(TKey item) { throw new NotSupportedException(); }
            void ICollection<TKey>.Clear() { throw new NotSupportedException(); }
            bool ICollection<TKey>.Remove(TKey item) { throw new NotSupportedException(); }
            bool ICollection<TKey>.Contains(TKey item) { return _d.ContainsKey(item); }
            public void CopyTo(TKey[] array, int index) { _d._keys.CopyTo(array, index); }
            public Enumerator GetEnumerator() { return new Enumerator(_d); }
            IEnumerator<TKey> IEnumerable<TKey>.GetEnumerator() { return new Enumerator(_d); }
            IEnumerator IEnumerable.GetEnumerator() { return new Enumerator(_d); }

            public struct Enumerator : IEnumerator<TKey>
            {
                private SortedDictionary<TKey, TValue>.Enumerator _e;
                internal Enumerator(SortedDictionary<TKey, TValue> d) { _e = new SortedDictionary<TKey, TValue>.Enumerator(d); }
                public bool MoveNext() { return _e.MoveNext(); }
                public TKey Current { get { return _e.Current.Key; } }
                object IEnumerator.Current { get { return Current; } }
                public void Reset() { _e.Reset(); }
                public void Dispose() { }
            }
        }

        public sealed class ValueCollection : ICollection<TValue>, IReadOnlyCollection<TValue>
        {
            private readonly SortedDictionary<TKey, TValue> _d;
            public ValueCollection(SortedDictionary<TKey, TValue> dictionary)
            {
                if (dictionary == null) throw new ArgumentNullException("dictionary");
                _d = dictionary;
            }
            public int Count { get { return _d.Count; } }
            bool ICollection<TValue>.IsReadOnly { get { return true; } }
            void ICollection<TValue>.Add(TValue item) { throw new NotSupportedException(); }
            void ICollection<TValue>.Clear() { throw new NotSupportedException(); }
            bool ICollection<TValue>.Remove(TValue item) { throw new NotSupportedException(); }
            bool ICollection<TValue>.Contains(TValue item) { return _d.ContainsValue(item); }
            public void CopyTo(TValue[] array, int index) { _d._values.CopyTo(array, index); }
            public Enumerator GetEnumerator() { return new Enumerator(_d); }
            IEnumerator<TValue> IEnumerable<TValue>.GetEnumerator() { return new Enumerator(_d); }
            IEnumerator IEnumerable.GetEnumerator() { return new Enumerator(_d); }

            public struct Enumerator : IEnumerator<TValue>
            {
                private SortedDictionary<TKey, TValue>.Enumerator _e;
                internal Enumerator(SortedDictionary<TKey, TValue> d) { _e = new SortedDictionary<TKey, TValue>.Enumerator(d); }
                public bool MoveNext() { return _e.MoveNext(); }
                public TValue Current { get { return _e.Current.Value; } }
                object IEnumerator.Current { get { return Current; } }
                public void Reset() { _e.Reset(); }
                public void Dispose() { }
            }
        }
    }
}
