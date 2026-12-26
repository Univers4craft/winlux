// SortedDictionary<TKey, TValue> de la mscorlib Winlux (#167, KeePass).
// Licence GPL 3.
//
// Écrit d'après la documentation publique de .NET Framework 4.x (MS Learn :
// « SortedDictionary<TKey,TValue> Class », « .KeyCollection »,
// « .ValueCollection », « .Enumerator ») ; aucun code de Microsoft, de Mono
// ou de Wine. Le programme ne voit que le contrat de Learn (clés uniques
// triées par le comparateur, énumération dans l'ordre, null refusé comme
// clé) ; dessous, deux tableaux triés et une recherche dichotomique, simples
// et assez rapides pour les petites tables qu'emploient les programmes de
// bureau.
using System;
using System.Collections;
using System.Collections.Generic;

namespace System.Collections.Generic
{
    public class SortedDictionary<TKey, TValue> : IDictionary<TKey, TValue>, IReadOnlyDictionary<TKey, TValue>, IDictionary
    {
        // Membres non génériques de l'interface (contrat de la BCL Winlux, #733).
        void System.Collections.ICollection.CopyTo(System.Array array, int index) { foreach (object o in (System.Collections.IEnumerable)this) array.SetValue(o, index++); }
        bool System.Collections.ICollection.IsSynchronized { get { return false; } }
        object System.Collections.ICollection.SyncRoot { get { return this; } }

        private TKey[] _cles = new TKey[4];
        private TValue[] _valeurs = new TValue[4];
        private int _nombre;
        private int _version;
        private readonly IComparer<TKey> _comparateur;
        private KeyCollection _clesVue;
        private ValueCollection _valeursVue;

        public SortedDictionary() : this((IComparer<TKey>)null) { }

        public SortedDictionary(IComparer<TKey> comparer)
        {
            _comparateur = comparer ?? Comparer<TKey>.Default;
        }

        public SortedDictionary(IDictionary<TKey, TValue> dictionary) : this(dictionary, null) { }

        public SortedDictionary(IDictionary<TKey, TValue> dictionary, IComparer<TKey> comparer) : this(comparer)
        {
            if (dictionary == null) throw new ArgumentNullException("dictionary");
            foreach (KeyValuePair<TKey, TValue> p in dictionary) Add(p.Key, p.Value);
        }

        public IComparer<TKey> Comparer { get { return _comparateur; } }
        public int Count { get { return _nombre; } }

        // Position de la clé si elle est là, sinon ~(position d'insertion).
        private int Chercher(TKey key)
        {
            if (key == null) throw new ArgumentNullException("key");
            int bas = 0, haut = _nombre - 1;
            while (bas <= haut)
            {
                int milieu = bas + ((haut - bas) >> 1);
                int c = _comparateur.Compare(_cles[milieu], key);
                if (c == 0) return milieu;
                if (c < 0) bas = milieu + 1; else haut = milieu - 1;
            }
            return ~bas;
        }

        private void Inserer(int i, TKey key, TValue value)
        {
            if (_nombre == _cles.Length)
            {
                TKey[] k = new TKey[_nombre * 2];
                TValue[] v = new TValue[_nombre * 2];
                Array.Copy(_cles, k, _nombre);
                Array.Copy(_valeurs, v, _nombre);
                _cles = k; _valeurs = v;
            }
            if (i < _nombre)
            {
                Array.Copy(_cles, i, _cles, i + 1, _nombre - i);
                Array.Copy(_valeurs, i, _valeurs, i + 1, _nombre - i);
            }
            _cles[i] = key; _valeurs[i] = value;
            _nombre++;
            _version++;
        }

        private void Retirer(int i)
        {
            _nombre--;
            if (i < _nombre)
            {
                Array.Copy(_cles, i + 1, _cles, i, _nombre - i);
                Array.Copy(_valeurs, i + 1, _valeurs, i, _nombre - i);
            }
            _cles[_nombre] = default(TKey);
            _valeurs[_nombre] = default(TValue);
            _version++;
        }

        public TValue this[TKey key]
        {
            get
            {
                int i = Chercher(key);
                if (i < 0) throw new KeyNotFoundException();
                return _valeurs[i];
            }
            set
            {
                int i = Chercher(key);
                if (i >= 0) { _valeurs[i] = value; _version++; }
                else Inserer(~i, key, value);
            }
        }

        public void Add(TKey key, TValue value)
        {
            int i = Chercher(key);
            if (i >= 0) throw new ArgumentException("An item with the same key has already been added.");
            Inserer(~i, key, value);
        }

        public bool ContainsKey(TKey key) { return Chercher(key) >= 0; }

        public bool ContainsValue(TValue value)
        {
            EqualityComparer<TValue> eg = EqualityComparer<TValue>.Default;
            for (int i = 0; i < _nombre; i++) if (eg.Equals(_valeurs[i], value)) return true;
            return false;
        }

        public bool TryGetValue(TKey key, out TValue value)
        {
            int i = Chercher(key);
            if (i >= 0) { value = _valeurs[i]; return true; }
            value = default(TValue);
            return false;
        }

        public bool Remove(TKey key)
        {
            int i = Chercher(key);
            if (i < 0) return false;
            Retirer(i);
            return true;
        }

        public void Clear()
        {
            Array.Clear(_cles, 0, _nombre);
            Array.Clear(_valeurs, 0, _nombre);
            _nombre = 0;
            _version++;
        }

        public void CopyTo(KeyValuePair<TKey, TValue>[] array, int index)
        {
            if (array == null) throw new ArgumentNullException("array");
            if (index < 0 || index > array.Length) throw new ArgumentOutOfRangeException("index");
            if (array.Length - index < _nombre) throw new ArgumentException("Destination array is not long enough.");
            for (int i = 0; i < _nombre; i++) array[index + i] = new KeyValuePair<TKey, TValue>(_cles[i], _valeurs[i]);
        }

        public KeyCollection Keys { get { if (_clesVue == null) _clesVue = new KeyCollection(this); return _clesVue; } }
        public ValueCollection Values { get { if (_valeursVue == null) _valeursVue = new ValueCollection(this); return _valeursVue; } }

        public Enumerator GetEnumerator() { return new Enumerator(this); }

        // ── Interfaces ──

        ICollection<TKey> IDictionary<TKey, TValue>.Keys { get { return Keys; } }
        ICollection<TValue> IDictionary<TKey, TValue>.Values { get { return Values; } }
        bool ICollection<KeyValuePair<TKey, TValue>>.IsReadOnly { get { return false; } }
        void ICollection<KeyValuePair<TKey, TValue>>.Add(KeyValuePair<TKey, TValue> item) { Add(item.Key, item.Value); }

        bool ICollection<KeyValuePair<TKey, TValue>>.Contains(KeyValuePair<TKey, TValue> item)
        {
            int i = Chercher(item.Key);
            return i >= 0 && EqualityComparer<TValue>.Default.Equals(_valeurs[i], item.Value);
        }

        bool ICollection<KeyValuePair<TKey, TValue>>.Remove(KeyValuePair<TKey, TValue> item)
        {
            int i = Chercher(item.Key);
            if (i < 0 || !EqualityComparer<TValue>.Default.Equals(_valeurs[i], item.Value)) return false;
            Retirer(i);
            return true;
        }

        IEnumerator<KeyValuePair<TKey, TValue>> IEnumerable<KeyValuePair<TKey, TValue>>.GetEnumerator() { return new Enumerator(this); }
        IEnumerator IEnumerable.GetEnumerator() { return new Enumerator(this); }

        bool IDictionary.IsFixedSize { get { return false; } }
        bool IDictionary.IsReadOnly { get { return false; } }
        ICollection IDictionary.Keys { get { return new List<TKey>(Keys); } }
        ICollection IDictionary.Values { get { return new List<TValue>(Values); } }
        object IDictionary.this[object key]
        {
            get { TValue v; return key is TKey && TryGetValue((TKey)key, out v) ? (object)v : null; }
            set { this[(TKey)key] = (TValue)value; }
        }
        void IDictionary.Add(object key, object value) { Add((TKey)key, (TValue)value); }
        bool IDictionary.Contains(object key) { return key is TKey && ContainsKey((TKey)key); }
        void IDictionary.Remove(object key) { if (key is TKey) Remove((TKey)key); }
        IDictionaryEnumerator IDictionary.GetEnumerator() { return new Enumerator(this); }

        // Learn : une énumération invalidée par une modification lève
        // InvalidOperationException au MoveNext suivant.
        private void Verifier(int version)
        {
            if (version != _version) throw new InvalidOperationException("Collection was modified; enumeration operation may not execute.");
        }

        public struct Enumerator : IEnumerator<KeyValuePair<TKey, TValue>>, IDictionaryEnumerator
        {
            private readonly SortedDictionary<TKey, TValue> _d;
            private readonly int _version;
            private int _i;

            internal Enumerator(SortedDictionary<TKey, TValue> d) { _d = d; _version = d._version; _i = -1; }

            public bool MoveNext()
            {
                _d.Verifier(_version);
                if (_i < _d._nombre) _i++;
                return _i < _d._nombre;
            }

            public KeyValuePair<TKey, TValue> Current
            {
                get { return _i >= 0 && _i < _d._nombre ? new KeyValuePair<TKey, TValue>(_d._cles[_i], _d._valeurs[_i]) : default(KeyValuePair<TKey, TValue>); }
            }

            object IEnumerator.Current { get { return Current; } }
            void IEnumerator.Reset() { _d.Verifier(_version); _i = -1; }
            public void Dispose() { }
            DictionaryEntry IDictionaryEnumerator.Entry { get { return new DictionaryEntry(_d._cles[_i], _d._valeurs[_i]); } }
            object IDictionaryEnumerator.Key { get { return _d._cles[_i]; } }
            object IDictionaryEnumerator.Value { get { return _d._valeurs[_i]; } }
        }

        public sealed class KeyCollection : ICollection<TKey>, IReadOnlyCollection<TKey>, ICollection
        {
            // Membres non génériques de l'interface (contrat de la BCL Winlux, #733).
            void System.Collections.ICollection.CopyTo(System.Array array, int index) { foreach (object o in (System.Collections.IEnumerable)this) array.SetValue(o, index++); }
            bool System.Collections.ICollection.IsSynchronized { get { return false; } }
            object System.Collections.ICollection.SyncRoot { get { return this; } }

            private readonly SortedDictionary<TKey, TValue> _d;

            public KeyCollection(SortedDictionary<TKey, TValue> dictionary)
            {
                if (dictionary == null) throw new ArgumentNullException("dictionary");
                _d = dictionary;
            }

            public int Count { get { return _d._nombre; } }
            public Enumerator GetEnumerator() { return new Enumerator(_d); }
            public void CopyTo(TKey[] array, int index) { Array.Copy(_d._cles, 0, array, index, _d._nombre); }

            bool ICollection<TKey>.IsReadOnly { get { return true; } }
            bool ICollection<TKey>.Contains(TKey item) { return _d.ContainsKey(item); }
            void ICollection<TKey>.Add(TKey item) { throw new NotSupportedException(); }
            void ICollection<TKey>.Clear() { throw new NotSupportedException(); }
            bool ICollection<TKey>.Remove(TKey item) { throw new NotSupportedException(); }
            IEnumerator<TKey> IEnumerable<TKey>.GetEnumerator() { return new Enumerator(_d); }
            IEnumerator IEnumerable.GetEnumerator() { return new Enumerator(_d); }

            public struct Enumerator : IEnumerator<TKey>
            {
                private readonly SortedDictionary<TKey, TValue> _d;
                private readonly int _version;
                private int _i;

                internal Enumerator(SortedDictionary<TKey, TValue> d) { _d = d; _version = d._version; _i = -1; }

                public bool MoveNext()
                {
                    _d.Verifier(_version);
                    if (_i < _d._nombre) _i++;
                    return _i < _d._nombre;
                }

                public TKey Current { get { return _i >= 0 && _i < _d._nombre ? _d._cles[_i] : default(TKey); } }
                object IEnumerator.Current { get { return Current; } }
                void IEnumerator.Reset() { _i = -1; }
                public void Dispose() { }
            }
        }

        public sealed class ValueCollection : ICollection<TValue>, IReadOnlyCollection<TValue>, ICollection
        {
            // Membres non génériques de l'interface (contrat de la BCL Winlux, #733).
            void System.Collections.ICollection.CopyTo(System.Array array, int index) { foreach (object o in (System.Collections.IEnumerable)this) array.SetValue(o, index++); }
            bool System.Collections.ICollection.IsSynchronized { get { return false; } }
            object System.Collections.ICollection.SyncRoot { get { return this; } }

            private readonly SortedDictionary<TKey, TValue> _d;

            public ValueCollection(SortedDictionary<TKey, TValue> dictionary)
            {
                if (dictionary == null) throw new ArgumentNullException("dictionary");
                _d = dictionary;
            }

            public int Count { get { return _d._nombre; } }
            public Enumerator GetEnumerator() { return new Enumerator(_d); }
            public void CopyTo(TValue[] array, int index) { Array.Copy(_d._valeurs, 0, array, index, _d._nombre); }

            bool ICollection<TValue>.IsReadOnly { get { return true; } }
            bool ICollection<TValue>.Contains(TValue item) { return _d.ContainsValue(item); }
            void ICollection<TValue>.Add(TValue item) { throw new NotSupportedException(); }
            void ICollection<TValue>.Clear() { throw new NotSupportedException(); }
            bool ICollection<TValue>.Remove(TValue item) { throw new NotSupportedException(); }
            IEnumerator<TValue> IEnumerable<TValue>.GetEnumerator() { return new Enumerator(_d); }
            IEnumerator IEnumerable.GetEnumerator() { return new Enumerator(_d); }

            public struct Enumerator : IEnumerator<TValue>
            {
                private readonly SortedDictionary<TKey, TValue> _d;
                private readonly int _version;
                private int _i;

                internal Enumerator(SortedDictionary<TKey, TValue> d) { _d = d; _version = d._version; _i = -1; }

                public bool MoveNext()
                {
                    _d.Verifier(_version);
                    if (_i < _d._nombre) _i++;
                    return _i < _d._nombre;
                }

                public TValue Current { get { return _i >= 0 && _i < _d._nombre ? _d._valeurs[_i] : default(TValue); } }
                object IEnumerator.Current { get { return Current; } }
                void IEnumerator.Reset() { _i = -1; }
                public void Dispose() { }
            }
        }
    }
}
