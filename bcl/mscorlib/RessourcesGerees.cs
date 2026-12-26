// System.Resources de la mscorlib Winlux (#733) : ResourceManager,
// ResourceSet, ResourceReader et ComponentResourceManager, qui lisent les
// fichiers .resources incorporés dans un assemblage. Licence GPL 3.
//
// Écrit d'après la documentation publique de .NET Framework 4.x (MS Learn :
// « ResourceManager », « ResourceSet », « ResourceReader »,
// « ComponentResourceManager », « Resources in .resources files »), la
// spécification publiée [MS-NRBF] pour les objets sérialisés (images et
// icônes des ressources), et les octets observés des programmes testés.
// Aucun code de Microsoft, de Mono ou de Wine.
using System;
using System.Collections;
using System.Collections.Generic;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Reflection;
using System.Text;

namespace System.Resources
{
    public interface IResourceReader : IEnumerable, IDisposable
    {
        void Close();
        new IDictionaryEnumerator GetEnumerator();
    }

    public class MissingManifestResourceException : SystemException
    {
        public MissingManifestResourceException() : base("Unable to find manifest resource.") { }
        public MissingManifestResourceException(string message) : base(message) { }
        public MissingManifestResourceException(string message, Exception inner) : base(message, inner) { }
    }

    public class MissingSatelliteAssemblyException : SystemException
    {
        public MissingSatelliteAssemblyException() : base("Resource lookup fell back to the ultimate fallback resources in a satellite assembly, but that satellite either was not found or could not be loaded.") { }
        public MissingSatelliteAssemblyException(string message) : base(message) { }
    }

    [AttributeUsage(AttributeTargets.Assembly, AllowMultiple = false)]
    public sealed class SatelliteContractVersionAttribute : Attribute
    {
        private readonly string _version;
        public SatelliteContractVersionAttribute(string version) { _version = version; }
        public string Version { get { return _version; } }
    }

    public class ResourceManager
    {
        public static readonly int MagicNumber = unchecked((int)0xBEEFCACE);
        public static readonly int HeaderVersionNumber = 1;

        protected string BaseNameField;
        protected Assembly MainAssembly;
        private ResourceSet _jeu;
        private bool _cherche;

        protected ResourceManager() { }

        public ResourceManager(string baseName, Assembly assembly)
        {
            if (baseName == null) throw new ArgumentNullException("baseName");
            if ((object)assembly == null) throw new ArgumentNullException("assembly");
            BaseNameField = baseName;
            MainAssembly = assembly;
        }

        public ResourceManager(string baseName, Assembly assembly, Type usingResourceSet) : this(baseName, assembly) { }

        public ResourceManager(Type resourceSource)
        {
            if ((object)resourceSource == null) throw new ArgumentNullException("resourceSource");
            BaseNameField = resourceSource.FullName;
            MainAssembly = resourceSource.Assembly;
        }

        public virtual string BaseName { get { return BaseNameField; } }
        public virtual bool IgnoreCase { get; set; }
        public virtual Type ResourceSetType { get { return typeof(ResourceSet); } }

        public static ResourceManager CreateFileBasedResourceManager(string baseName, string resourceDir, Type usingResourceSet)
        {
            return new FichierRessources(baseName, resourceDir);
        }

        // Les ressources neutres de l'assemblage principal servent toutes les
        // cultures : Winlux ne charge pas encore d'assemblage satellite.
        protected virtual ResourceSet InternalGetResourceSet(CultureInfo culture, bool createIfNotExists, bool tryParents)
        {
            if (!_cherche)
            {
                _cherche = true;
                Stream s = Ouvrir();
                if (s != null) _jeu = new ResourceSet(s);
            }
            return _jeu;
        }

        internal virtual Stream Ouvrir()
        {
            return MainAssembly == null ? null : MainAssembly.GetManifestResourceStream(BaseNameField + ".resources");
        }

        public virtual ResourceSet GetResourceSet(CultureInfo culture, bool createIfNotExists, bool tryParents)
        {
            if (culture == null) throw new ArgumentNullException("culture");
            return InternalGetResourceSet(culture, createIfNotExists, tryParents);
        }

        private ResourceSet Jeu()
        {
            ResourceSet j = InternalGetResourceSet(CultureInfo.CurrentUICulture, true, true);
            if (j == null)
                throw new MissingManifestResourceException("Could not find any resources appropriate for the specified culture or the neutral culture. Make sure \""
                    + BaseNameField + ".resources\" was correctly embedded or linked into assembly \""
                    + (MainAssembly == null ? "" : MainAssembly.GetName().Name) + "\" at compile time, or that all the satellite assemblies required are loadable and fully signed.");
            return j;
        }

        public virtual string GetString(string name) { return GetString(name, null); }

        public virtual string GetString(string name, CultureInfo culture)
        {
            if (name == null) throw new ArgumentNullException("name");
            return Jeu().GetString(name, IgnoreCase);
        }

        public virtual object GetObject(string name) { return GetObject(name, null); }

        public virtual object GetObject(string name, CultureInfo culture)
        {
            if (name == null) throw new ArgumentNullException("name");
            return Jeu().GetObject(name, IgnoreCase);
        }

        public UnmanagedMemoryStream GetStream(string name) { return GetStream(name, null); }

        public UnmanagedMemoryStream GetStream(string name, CultureInfo culture)
        {
            object o = GetObject(name, culture);
            if (o == null) return null;
            UnmanagedMemoryStream u = o as UnmanagedMemoryStream;
            if (u == null) throw new InvalidOperationException("Resource '" + name + "' was not a Stream - call GetObject instead.");
            return u;
        }

        public virtual void ReleaseAllResources()
        {
            if (_jeu != null) _jeu.Close();
            _jeu = null;
            _cherche = false;
        }

        private sealed class FichierRessources : ResourceManager
        {
            private readonly string _dossier;
            public FichierRessources(string baseName, string dossier) { BaseNameField = baseName; _dossier = dossier; }
            internal override Stream Ouvrir()
            {
                string f = Path.Combine(_dossier ?? "", BaseNameField + ".resources");
                return File.Exists(f) ? new FileStream(f, FileMode.Open, FileAccess.Read) : null;
            }
        }
    }

    public class ResourceSet : IDisposable, IEnumerable
    {
        protected IResourceReader Reader;
        private Dictionary<string, object> _table;
        private Dictionary<string, object> _tableCasse;

        protected ResourceSet() { }
        public ResourceSet(string fileName) : this(new ResourceReader(fileName)) { }
        public ResourceSet(Stream stream) : this(new ResourceReader(stream)) { }

        public ResourceSet(IResourceReader reader)
        {
            if (reader == null) throw new ArgumentNullException("reader");
            Reader = reader;
        }

        private Dictionary<string, object> Table(bool ignoreCase)
        {
            if (_table == null)
            {
                _table = new Dictionary<string, object>();
                ResourceReader r = Reader as ResourceReader;
                if (r != null)
                {
                    // Valeurs lues à la demande.
                    foreach (string n in r.Noms()) _table[n] = null;
                }
                else
                {
                    IDictionaryEnumerator e = Reader.GetEnumerator();
                    while (e.MoveNext()) _table[(string)e.Key] = e.Value;
                }
            }
            if (!ignoreCase) return _table;
            if (_tableCasse == null)
            {
                _tableCasse = new Dictionary<string, object>(StringComparer.OrdinalIgnoreCase);
                foreach (KeyValuePair<string, object> kv in _table) if (!_tableCasse.ContainsKey(kv.Key)) _tableCasse[kv.Key] = null;
            }
            return _tableCasse;
        }

        private object Valeur(string name, bool ignoreCase, out bool trouve)
        {
            if (Reader == null) throw new ObjectDisposedException(null, "Cannot access a closed resource set.");
            Dictionary<string, object> t = Table(ignoreCase);
            trouve = false;
            if (!t.ContainsKey(name)) return null;
            trouve = true;
            string cle = name;
            if (ignoreCase)
                foreach (string k in _table.Keys) if (string.Equals(k, name, StringComparison.OrdinalIgnoreCase)) { cle = k; break; }
            ResourceReader r = Reader as ResourceReader;
            return r != null ? r.Valeur(cle) : _table[cle];
        }

        public virtual object GetObject(string name) { return GetObject(name, false); }

        public virtual object GetObject(string name, bool ignoreCase)
        {
            if (name == null) throw new ArgumentNullException("name");
            bool trouve;
            return Valeur(name, ignoreCase, out trouve);
        }

        public virtual string GetString(string name) { return GetString(name, false); }

        public virtual string GetString(string name, bool ignoreCase)
        {
            if (name == null) throw new ArgumentNullException("name");
            bool trouve;
            object o = Valeur(name, ignoreCase, out trouve);
            if (o == null || o is string) return (string)o;
            throw new InvalidOperationException("Resource '" + name + "' was not a String - call GetObject instead.");
        }

        public virtual Type GetDefaultReader() { return typeof(ResourceReader); }
        public virtual Type GetDefaultWriter() { return null; }
        protected virtual void ReadResources() { Table(false); }

        public virtual IDictionaryEnumerator GetEnumerator()
        {
            if (Reader == null) throw new ObjectDisposedException(null, "Cannot access a closed resource set.");
            return Reader.GetEnumerator();
        }

        IEnumerator IEnumerable.GetEnumerator() { return GetEnumerator(); }

        public virtual void Close() { Dispose(true); }
        public void Dispose() { Dispose(true); }

        protected virtual void Dispose(bool disposing)
        {
            if (disposing && Reader != null) Reader.Close();
            Reader = null;
            _table = null;
            _tableCasse = null;
        }
    }

    // Format .resources : en-tête (nombre magique 0xBEEFCACE, version,
    // noms du lecteur et du jeu), puis version 2, nombre de ressources,
    // table des types, alignement sur 8, hachages, positions des noms,
    // position de la zone de données, noms (UTF-16) suivis chacun de la
    // position de leur valeur. Une valeur commence par son code de type.
    public sealed class ResourceReader : IResourceReader
    {
        private byte[] _o;
        private readonly string[] _types;
        private readonly Dictionary<string, int> _positions = new Dictionary<string, int>();
        private readonly List<string> _ordre = new List<string>();
        private readonly int _donnees;
        private readonly Dictionary<string, object> _cache = new Dictionary<string, object>();

        public ResourceReader(string fileName) : this(new FileStream(fileName, FileMode.Open, FileAccess.Read)) { }

        public ResourceReader(Stream stream)
        {
            if (stream == null) throw new ArgumentNullException("stream");
            if (!stream.CanRead) throw new ArgumentException("Stream was not readable.");
            MemoryStream m = new MemoryStream();
            stream.CopyTo(m);
            stream.Close();
            _o = m.ToArray();
            int p = 0;
            if (Entier(ref p) != ResourceManager.MagicNumber) throw new ArgumentException("Stream is not a valid resource file.");
            int versionEntete = Entier(ref p);
            int saut = Entier(ref p);
            if (versionEntete < 1) throw new ArgumentException("Stream is not a valid resource file.");
            p += saut;
            int version = Entier(ref p);
            if (version != 1 && version != 2) throw new ArgumentException("The ResourceReader class does not know how to read this version of .resources files.");
            int n = Entier(ref p);
            int nt = Entier(ref p);
            _types = new string[nt];
            for (int i = 0; i < nt; i++) _types[i] = Chaine(ref p);
            while ((p & 7) != 0) p++;
            p += 4 * n; // hachages des noms
            int[] posNoms = new int[n];
            for (int i = 0; i < n; i++) posNoms[i] = Entier(ref p);
            _donnees = Entier(ref p);
            int noms = p;
            for (int i = 0; i < n; i++)
            {
                int q = noms + posNoms[i];
                int l = Taille(ref q);
                string nom = Encoding.Unicode.GetString(_o, q, l);
                q += l;
                int v = Entier(ref q);
                if (!_positions.ContainsKey(nom)) _ordre.Add(nom);
                _positions[nom] = _donnees + v;
            }
            if (version == 1) throw new NotSupportedException("Version 1 .resources files are not supported.");
        }

        internal List<string> Noms() { return _ordre; }

        internal object Valeur(string nom)
        {
            object o;
            if (_cache.TryGetValue(nom, out o)) return o;
            int p;
            if (!_positions.TryGetValue(nom, out p)) return null;
            o = Lire(p);
            // Les images et les icônes se recréent à chaque appel : un
            // programme les modifie parfois.
            if (o is string || o is ValueType) _cache[nom] = o;
            return o;
        }

        private int Entier(ref int p)
        {
            int v = _o[p] | (_o[p + 1] << 8) | (_o[p + 2] << 16) | (_o[p + 3] << 24);
            p += 4;
            return v;
        }

        private long Long(ref int p)
        {
            long bas = (uint)Entier(ref p);
            long haut = (uint)Entier(ref p);
            return bas | (haut << 32);
        }

        private int Taille(ref int p)
        {
            int v = 0, d = 0;
            while (true)
            {
                byte b = _o[p++];
                v |= (b & 0x7F) << d;
                d += 7;
                if ((b & 0x80) == 0) return v;
            }
        }

        private string Chaine(ref int p)
        {
            int l = Taille(ref p);
            string s = Encoding.UTF8.GetString(_o, p, l);
            p += l;
            return s;
        }

        private object Lire(int p)
        {
            int code = Taille(ref p);
            switch (code)
            {
                case 0: return null;
                case 1: return Chaine(ref p);
                case 2: return _o[p] != 0;
                case 3: return (char)(_o[p] | (_o[p + 1] << 8));
                case 4: return _o[p];
                case 5: return (sbyte)_o[p];
                case 6: return (short)(_o[p] | (_o[p + 1] << 8));
                case 7: return (ushort)(_o[p] | (_o[p + 1] << 8));
                case 8: return Entier(ref p);
                case 9: return (uint)Entier(ref p);
                case 10: return Long(ref p);
                case 11: return (ulong)Long(ref p);
                case 12: return BitConverter.ToSingle(_o, p);
                case 13: return BitConverter.ToDouble(_o, p);
                case 14:
                    {
                        int[] bits = new int[4];
                        for (int i = 0; i < 4; i++) bits[i] = Entier(ref p);
                        return new decimal(bits);
                    }
                case 15: return DateTime.FromBinary(Long(ref p));
                case 16: return new TimeSpan(Long(ref p));
                case 0x20:
                    {
                        int l = Entier(ref p);
                        byte[] r = new byte[l];
                        Array.Copy(_o, p, r, 0, l);
                        return r;
                    }
                case 0x21:
                    {
                        int l = Entier(ref p);
                        byte[] r = new byte[l];
                        Array.Copy(_o, p, r, 0, l);
                        return new UnmanagedMemoryStream(r);
                    }
            }
            if (code < 0x40 || code - 0x40 >= _types.Length) throw new FormatException("Corrupt .resources file. The specified type doesn't exist.");
            string type = _types[code - 0x40];
            return LecteurNrbf.Objet(_o, p, type);
        }

        public void Close() { Dispose(); }
        public void Dispose() { _o = null; }

        public void GetResourceData(string resourceName, out string resourceType, out byte[] resourceData)
        {
            int p;
            if (!_positions.TryGetValue(resourceName, out p)) throw new ArgumentException("Resource '" + resourceName + "' was not found.");
            int debut = p;
            int code = Taille(ref p);
            resourceType = code >= 0x40 && code - 0x40 < _types.Length ? _types[code - 0x40] : "ResourceTypeCode." + code;
            int fin = _o.Length;
            foreach (int autre in _positions.Values) if (autre > debut && autre < fin) fin = autre;
            resourceData = new byte[fin - p];
            Array.Copy(_o, p, resourceData, 0, resourceData.Length);
        }

        public IDictionaryEnumerator GetEnumerator()
        {
            if (_o == null) throw new InvalidOperationException("ResourceReader is closed.");
            return new Enumerateur(this);
        }

        IEnumerator IEnumerable.GetEnumerator() { return GetEnumerator(); }

        private sealed class Enumerateur : IDictionaryEnumerator
        {
            private readonly ResourceReader _r;
            private int _i = -1;
            public Enumerateur(ResourceReader r) { _r = r; }
            public bool MoveNext() { return ++_i < _r._ordre.Count; }
            public void Reset() { _i = -1; }
            public object Key { get { return _r._ordre[_i]; } }
            public object Value { get { return _r.Valeur(_r._ordre[_i]); } }
            public DictionaryEntry Entry { get { return new DictionaryEntry(Key, Value); } }
            public object Current { get { return Entry; } }
        }
    }

    // Lecture d'un objet sérialisé au format binaire [MS-NRBF] : seuls les
    // enregistrements, sans charger de type arbitraire. Les images, les
    // icônes et les listes d'images sont reconstruites à partir de leurs
    // membres ; un autre type rend null.
    internal sealed class LecteurNrbf
    {
        private readonly byte[] _o;
        private int _p;
        private readonly Dictionary<int, object> _objets = new Dictionary<int, object>();
        private readonly Dictionary<int, Classe> _meta = new Dictionary<int, Classe>();

        private sealed class Classe
        {
            public string Nom;
            public string[] Membres;
            public int[] Genres;      // BinaryTypeEnum, -1 si inconnu
            public int[] Primitifs;   // PrimitiveTypeEnum des membres primitifs
        }

        internal sealed class Instance
        {
            public string Type;
            public Dictionary<string, object> Membres = new Dictionary<string, object>();
        }

        private sealed class Reference
        {
            public int Id;
            public Reference(int id) { Id = id; }
        }

        private sealed class Nuls
        {
            public int Nombre;
            public Nuls(int n) { Nombre = n; }
        }

        private LecteurNrbf(byte[] o, int p) { _o = o; _p = p; }

        internal static object Objet(byte[] o, int p, string type)
        {
            try
            {
                LecteurNrbf l = new LecteurNrbf(o, p);
                object racine = l.Lire();
                Instance i = racine as Instance;
                if (i == null) return racine;
                return Convertir(i);
            }
            catch (Exception)
            {
                return null;
            }
        }

        private static object Convertir(Instance i)
        {
            string t = i.Type ?? "";
            if (t == "System.Drawing.Bitmap")
            {
                byte[] d = i.Membres.ContainsKey("Data") ? i.Membres["Data"] as byte[] : null;
                return d == null ? null : new Bitmap(new MemoryStream(d));
            }
            if (t == "System.Drawing.Icon")
            {
                byte[] d = i.Membres.ContainsKey("IconData") ? i.Membres["IconData"] as byte[] : null;
                if (d == null) return null;
                Instance taille = i.Membres.ContainsKey("IconSize") ? i.Membres["IconSize"] as Instance : null;
                if (taille != null && taille.Membres.ContainsKey("width") && taille.Membres.ContainsKey("height"))
                    return new Icon(new MemoryStream(d), (int)taille.Membres["width"], (int)taille.Membres["height"]);
                return new Icon(new MemoryStream(d));
            }
            if (t == "System.Windows.Forms.ImageListStreamer")
            {
                byte[] d = i.Membres.ContainsKey("Data") ? i.Membres["Data"] as byte[] : null;
                return d == null ? null : new System.Windows.Forms.ImageListStreamer(d);
            }
            if (t == "System.Drawing.Size") return new Size(Entier(i, "width"), Entier(i, "height"));
            if (t == "System.Drawing.Point") return new Point(Entier(i, "x"), Entier(i, "y"));
            return null;
        }

        private static int Entier(Instance i, string m)
        {
            object o;
            return i.Membres.TryGetValue(m, out o) && o is int ? (int)o : 0;
        }

        private object Lire()
        {
            object racine = null;
            int idRacine = 0;
            while (_p < _o.Length)
            {
                int type = _o[_p++];
                if (type == 0) // SerializedStreamHeader
                {
                    idRacine = Int();
                    _p += 12;
                    continue;
                }
                if (type == 11) break; // MessageEnd
                object o = Enregistrement(type);
                if (racine == null && !(o is Nuls)) racine = o;
            }
            object r;
            if (idRacine != 0 && _objets.TryGetValue(idRacine, out r)) racine = r;
            HashSet<object> vus = new HashSet<object>();
            return Resoudre(racine, vus);
        }

        private object Resoudre(object o, HashSet<object> vus)
        {
            Reference r = o as Reference;
            if (r != null)
            {
                object cible;
                return _objets.TryGetValue(r.Id, out cible) ? Resoudre(cible, vus) : null;
            }
            Instance i = o as Instance;
            if (i != null && vus.Add(i))
            {
                List<string> cles = new List<string>(i.Membres.Keys);
                foreach (string c in cles) i.Membres[c] = Resoudre(i.Membres[c], vus);
            }
            object[] t = o as object[];
            if (t != null && vus.Add(t))
                for (int k = 0; k < t.Length; k++) t[k] = Resoudre(t[k], vus);
            return o;
        }

        private object Enregistrement(int type)
        {
            switch (type)
            {
                case 1: // ClassWithId
                    {
                        int id = Int();
                        int meta = Int();
                        Classe c;
                        if (!_meta.TryGetValue(meta, out c)) throw new FormatException();
                        return Valeurs(id, c);
                    }
                case 2: // SystemClassWithMembers
                case 3: // ClassWithMembers
                    {
                        Classe c = InfoClasse();
                        int id = _dernierId;
                        if (type == 3) Int();
                        c.Genres = new int[c.Membres.Length];
                        for (int k = 0; k < c.Genres.Length; k++) c.Genres[k] = 2; // objets
                        c.Primitifs = new int[c.Membres.Length];
                        _meta[id] = c;
                        return Valeurs(id, c);
                    }
                case 4: // SystemClassWithMembersAndTypes
                case 5: // ClassWithMembersAndTypes
                    {
                        Classe c = InfoClasse();
                        int id = _dernierId;
                        InfoTypes(c);
                        if (type == 5) Int();
                        _meta[id] = c;
                        return Valeurs(id, c);
                    }
                case 6: // BinaryObjectString
                    {
                        int id = Int();
                        string s = Chaine();
                        _objets[id] = s;
                        return s;
                    }
                case 7: // BinaryArray
                    {
                        int id = Int();
                        int genre = _o[_p++];
                        int rang = Int();
                        int total = 1;
                        for (int k = 0; k < rang; k++) total *= Int();
                        if (genre == 3 || genre == 4 || genre == 5) _p += 4 * rang;
                        int typeElement = _o[_p++];
                        int prim = Supplement(typeElement);
                        object[] t = new object[total];
                        _objets[id] = t;
                        for (int k = 0; k < total; k++)
                        {
                            if (typeElement == 0) { t[k] = Primitif(prim); continue; }
                            object e = Enregistrement(_o[_p++]);
                            Nuls n = e as Nuls;
                            if (n != null) { k += n.Nombre - 1; continue; }
                            t[k] = e;
                        }
                        return t;
                    }
                case 8: // MemberPrimitiveTyped
                    return Primitif(_o[_p++]);
                case 9: // MemberReference
                    return new Reference(Int());
                case 10: // ObjectNull
                    return null;
                case 12: // BinaryLibrary
                    Int();
                    Chaine();
                    return new Nuls(0);
                case 13: // ObjectNullMultiple256
                    return new Nuls(_o[_p++]);
                case 14: // ObjectNullMultiple
                    return new Nuls(Int());
                case 15: // ArraySinglePrimitive
                    {
                        int id = Int();
                        int n = Int();
                        int prim = _o[_p++];
                        object t;
                        if (prim == 2)
                        {
                            byte[] b = new byte[n];
                            Array.Copy(_o, _p, b, 0, n);
                            _p += n;
                            t = b;
                        }
                        else
                        {
                            object[] a = new object[n];
                            for (int k = 0; k < n; k++) a[k] = Primitif(prim);
                            t = a;
                        }
                        _objets[id] = t;
                        return t;
                    }
                case 16: // ArraySingleObject
                case 17: // ArraySingleString
                    {
                        int id = Int();
                        int n = Int();
                        object[] t = new object[n];
                        _objets[id] = t;
                        for (int k = 0; k < n; k++)
                        {
                            object e = Enregistrement(_o[_p++]);
                            Nuls nu = e as Nuls;
                            if (nu != null) { k += nu.Nombre - 1; continue; }
                            t[k] = e;
                        }
                        return t;
                    }
            }
            throw new FormatException("NRBF record " + type);
        }

        private int _dernierId;

        private Classe InfoClasse()
        {
            _dernierId = Int();
            Classe c = new Classe();
            c.Nom = Chaine();
            int n = Int();
            c.Membres = new string[n];
            for (int k = 0; k < n; k++) c.Membres[k] = Chaine();
            return c;
        }

        private void InfoTypes(Classe c)
        {
            int n = c.Membres.Length;
            c.Genres = new int[n];
            c.Primitifs = new int[n];
            for (int k = 0; k < n; k++) c.Genres[k] = _o[_p++];
            for (int k = 0; k < n; k++) c.Primitifs[k] = Supplement(c.Genres[k]);
        }

        // Information supplémentaire d'un BinaryTypeEnum.
        private int Supplement(int genre)
        {
            switch (genre)
            {
                case 0: case 7: return _o[_p++];
                case 3: Chaine(); return 0;
                case 4: Chaine(); Int(); return 0;
                default: return 0;
            }
        }

        private Instance Valeurs(int id, Classe c)
        {
            Instance i = new Instance();
            i.Type = c.Nom;
            _objets[id] = i;
            for (int k = 0; k < c.Membres.Length; k++)
            {
                object v;
                if (c.Genres[k] == 0) v = Primitif(c.Primitifs[k]);
                else
                {
                    v = Enregistrement(_o[_p++]);
                    if (v is Nuls) v = null;
                }
                i.Membres[c.Membres[k]] = v;
            }
            return i;
        }

        private int Int()
        {
            int v = _o[_p] | (_o[_p + 1] << 8) | (_o[_p + 2] << 16) | (_o[_p + 3] << 24);
            _p += 4;
            return v;
        }

        private long Long()
        {
            long bas = (uint)Int();
            long haut = (uint)Int();
            return bas | (haut << 32);
        }

        private string Chaine()
        {
            int v = 0, d = 0;
            while (true)
            {
                byte b = _o[_p++];
                v |= (b & 0x7F) << d;
                d += 7;
                if ((b & 0x80) == 0) break;
            }
            string s = Encoding.UTF8.GetString(_o, _p, v);
            _p += v;
            return s;
        }

        private object Primitif(int prim)
        {
            switch (prim)
            {
                case 1: return _o[_p++] != 0;
                case 2: return _o[_p++];
                case 3:
                    {
                        // Caractère en UTF-8 : un à quatre octets.
                        int l = _o[_p] < 0x80 ? 1 : _o[_p] < 0xE0 ? 2 : _o[_p] < 0xF0 ? 3 : 4;
                        string s = Encoding.UTF8.GetString(_o, _p, l);
                        _p += l;
                        return s.Length > 0 ? s[0] : '\0';
                    }
                case 5: return decimal.Parse(Chaine(), CultureInfo.InvariantCulture);
                case 6: { double d = BitConverter.ToDouble(_o, _p); _p += 8; return d; }
                case 7: { short v = (short)(_o[_p] | (_o[_p + 1] << 8)); _p += 2; return v; }
                case 8: return Int();
                case 9: return Long();
                case 10: return (sbyte)_o[_p++];
                case 11: { float f = BitConverter.ToSingle(_o, _p); _p += 4; return f; }
                case 12: return new TimeSpan(Long());
                case 13: return DateTime.FromBinary(Long());
                case 14: { ushort v = (ushort)(_o[_p] | (_o[_p + 1] << 8)); _p += 2; return v; }
                case 15: return (uint)Int();
                case 16: return (ulong)Long();
                case 17: return null;
                case 18: return Chaine();
            }
            throw new FormatException("NRBF primitive " + prim);
        }
    }
}

namespace System.ComponentModel
{
    // Learn « ComponentResourceManager » : ApplyResources pose sur un objet
    // les ressources nommées « objet.Propriété ».
    public class ComponentResourceManager : System.Resources.ResourceManager
    {
        public ComponentResourceManager() { }
        public ComponentResourceManager(Type t) : base(t) { }

        public void ApplyResources(object value, string objectName) { ApplyResources(value, objectName, null); }

        public virtual void ApplyResources(object value, string objectName, CultureInfo culture)
        {
            if (value == null) throw new ArgumentNullException("value");
            if (objectName == null) throw new ArgumentNullException("objectName");
            System.Resources.ResourceSet j = GetResourceSet(culture ?? CultureInfo.CurrentUICulture, true, true);
            if (j == null) return;
            string prefixe = objectName + ".";
            IDictionaryEnumerator e = j.GetEnumerator();
            Type t = value.GetType();
            while (e.MoveNext())
            {
                string cle = (string)e.Key;
                if (!cle.StartsWith(prefixe, StringComparison.Ordinal)) continue;
                string nom = cle.Substring(prefixe.Length);
                if (nom.IndexOf('.') >= 0) continue;
                PropertyInfo p = t.GetProperty(nom);
                if (p == null || !p.CanWrite) continue;
                try { p.SetValue(value, e.Value, null); }
                catch (Exception) { }
            }
        }
    }
}

namespace System.IO
{
    // Learn « UnmanagedMemoryStream » : flux sur une mémoire ; ici une
    // copie gérée, ce que rend une ressource de type Stream.
    public class UnmanagedMemoryStream : MemoryStream
    {
        protected UnmanagedMemoryStream() { }
        internal UnmanagedMemoryStream(byte[] octets) : base(octets, false) { }
    }
}
