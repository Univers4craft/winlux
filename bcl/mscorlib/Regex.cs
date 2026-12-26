// System.Text.RegularExpressions (lot 8 de #733).
//
// Sources : documentation publique de Regex, Match, Group, Capture,
// GroupCollection, MatchCollection, RegexOptions et des pages « Regular
// Expression Language - Quick Reference », « Substitutions in Regular
// Expressions » et « Grouping Constructs » (Microsoft Learn).
//
// La compilation et la recherche se font dans le moteur d'expressions
// régulières que Winlux a déjà pour ses scripts (msi/script/regex.rs,
// dialecte .NET ajouté), par la classe interne RegexNatif
// (runtime/src/clr/regex.rs). Ce fichier construit l'API publique dessus :
// résultats, substitutions, découpage, échappement.
//
// Pas encore pris en charge : RegexOptions.RightToLeft, la soustraction de
// classes [a-z-[aeiou]], les constructions conditionnelles (?(…)…), la
// liste de toutes les captures d'un groupe répété (Captures ne garde que
// la dernière) et le délai d'expiration.

using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.Runtime.CompilerServices;
using System.Text;

namespace System.Text.RegularExpressions
{
    [Flags]
    public enum RegexOptions
    {
        None = 0,
        IgnoreCase = 1,
        Multiline = 2,
        ExplicitCapture = 4,
        Compiled = 8,
        Singleline = 16,
        IgnorePatternWhitespace = 32,
        RightToLeft = 64,
        ECMAScript = 256,
        CultureInvariant = 512,
        NonBacktracking = 1024,
    }

    public delegate string MatchEvaluator(Match match);

    internal static class RegexNatif
    {
        // Poignée du motif compilé, ou -1 (message dans Erreur()).
        [MethodImpl(MethodImplOptions.InternalCall)]
        internal static extern long Compiler(string pattern, int options);
        [MethodImpl(MethodImplOptions.InternalCall)]
        internal static extern string Erreur();
        // Noms des groupes par numéro (« 0 », « 1 », « nom »…).
        [MethodImpl(MethodImplOptions.InternalCall)]
        internal static extern string[] Noms(long h);
        // [début, longueur] par groupe (-1 : non capturé), ou null.
        [MethodImpl(MethodImplOptions.InternalCall)]
        internal static extern int[] Chercher(long h, string input, int startat, long delaiMs);
    }

    public class RegexMatchTimeoutException : TimeoutException
    {
        public RegexMatchTimeoutException() : base("The regular expression engine timed out.") { }
        public RegexMatchTimeoutException(string message) : base(message) { }
        public RegexMatchTimeoutException(string message, Exception inner) : base(message, inner) { }
        public RegexMatchTimeoutException(string regexInput, string regexPattern, TimeSpan matchTimeout)
            : base("The regular expression engine timed out.")
        {
            Input = regexInput;
            Pattern = regexPattern;
            MatchTimeout = matchTimeout;
        }
        public string Input { get; private set; }
        public string Pattern { get; private set; }
        public TimeSpan MatchTimeout { get; private set; }
    }

    public class Regex
    {
        public static readonly TimeSpan InfiniteMatchTimeout = new TimeSpan(0, 0, 0, 0, -1);
        private static int s_tailleCache = 15;

        protected internal string pattern;
        protected internal RegexOptions roptions;
        protected internal TimeSpan internalMatchTimeout = InfiniteMatchTimeout;
        private long _h = -1;
        private string[] _noms;

        protected Regex() { }
        public Regex(string pattern) : this(pattern, RegexOptions.None) { }
        public Regex(string pattern, RegexOptions options) : this(pattern, options, InfiniteMatchTimeout) { }

        public Regex(string pattern, RegexOptions options, TimeSpan matchTimeout)
        {
            if (pattern == null) throw new ArgumentNullException("pattern");
            if (((int)options & ~0x7FF) != 0) throw new ArgumentOutOfRangeException("options");
            if ((options & RegexOptions.RightToLeft) != 0)
                throw new NotSupportedException("RegexOptions.RightToLeft is not supported yet.");
            const RegexOptions permisEcma = RegexOptions.IgnoreCase | RegexOptions.Multiline | RegexOptions.Compiled | RegexOptions.CultureInvariant | RegexOptions.ECMAScript;
            if ((options & RegexOptions.ECMAScript) != 0 && (options & ~permisEcma) != 0)
                throw new ArgumentOutOfRangeException("options");
            this.pattern = pattern;
            roptions = options;
            internalMatchTimeout = matchTimeout;
            _h = RegexNatif.Compiler(pattern, (int)options);
            if (_h < 0)
                throw new ArgumentException(string.Concat("Invalid pattern '", pattern, "': ", RegexNatif.Erreur(), "."), "pattern");
            _noms = RegexNatif.Noms(_h);
        }

        public static int CacheSize
        {
            get { return s_tailleCache; }
            set { if (value < 0) throw new ArgumentOutOfRangeException("value"); s_tailleCache = value; }
        }

        public RegexOptions Options { get { return roptions; } }
        public TimeSpan MatchTimeout { get { return internalMatchTimeout; } }
        public bool RightToLeft { get { return false; } }
        public override string ToString() { return pattern; }

        // ── Groupes ──

        public string[] GetGroupNames() { return (string[])_noms.Clone(); }

        public int[] GetGroupNumbers()
        {
            int[] r = new int[_noms.Length];
            for (int i = 0; i < r.Length; i++) r[i] = NumeroDe(i);
            return r;
        }

        // Numéro du groupe rangé à l'indice i : son nom s'il est numérique.
        private int NumeroDe(int i)
        {
            int n;
            return int.TryParse(_noms[i], NumberStyles.None, CultureInfo.InvariantCulture, out n) ? n : i;
        }

        public string GroupNameFromNumber(int i)
        {
            return i >= 0 && i < _noms.Length ? _noms[i] : string.Empty;
        }

        public int GroupNumberFromName(string name)
        {
            if (name == null) throw new ArgumentNullException("name");
            for (int i = 0; i < _noms.Length; i++)
                if (_noms[i] == name) return i;
            int n;
            if (int.TryParse(name, NumberStyles.None, CultureInfo.InvariantCulture, out n) && n < _noms.Length) return n;
            return -1;
        }

        internal string[] Noms { get { return _noms; } }

        // ── Recherche ──

        // Correspondance dans texte (le texte complet est original, la
        // recherche porte sur texte à partir de debut ; decalage ramène
        // les indices d'une sous-chaîne à ceux de l'original).
        internal Match Chercher(string original, string texte, int debut, int decalage)
        {
            long delai = internalMatchTimeout.Ticks < 0 ? -1 : (long)internalMatchTimeout.TotalMilliseconds;
            int[] r = RegexNatif.Chercher(_h, texte, debut, delai);
            if (r == null) return System.Text.RegularExpressions.Match.Empty;
            return new Match(this, original, r, decalage, texte, debut);
        }

        private static void VerifierEntree(string input)
        {
            if (input == null) throw new ArgumentNullException("input");
        }

        private static void VerifierDebut(string input, int startat)
        {
            if (startat < 0 || startat > input.Length) throw new ArgumentOutOfRangeException("startat");
        }

        public bool IsMatch(string input) { VerifierEntree(input); return Chercher(input, input, 0, 0).Success; }
        public bool IsMatch(string input, int startat) { VerifierEntree(input); VerifierDebut(input, startat); return Chercher(input, input, startat, 0).Success; }
        public static bool IsMatch(string input, string pattern) { return new Regex(pattern).IsMatch(input); }
        public static bool IsMatch(string input, string pattern, RegexOptions options) { return new Regex(pattern, options).IsMatch(input); }
        public static bool IsMatch(string input, string pattern, RegexOptions options, TimeSpan matchTimeout) { return new Regex(pattern, options, matchTimeout).IsMatch(input); }

        public Match Match(string input) { VerifierEntree(input); return Chercher(input, input, 0, 0); }
        public Match Match(string input, int startat) { VerifierEntree(input); VerifierDebut(input, startat); return Chercher(input, input, startat, 0); }

        public Match Match(string input, int beginning, int length)
        {
            VerifierEntree(input);
            if (beginning < 0 || beginning > input.Length) throw new ArgumentOutOfRangeException("beginning");
            if (length < 0 || beginning + length > input.Length) throw new ArgumentOutOfRangeException("length");
            return Chercher(input, input.Substring(beginning, length), 0, beginning);
        }

        public static Match Match(string input, string pattern) { return new Regex(pattern).Match(input); }
        public static Match Match(string input, string pattern, RegexOptions options) { return new Regex(pattern, options).Match(input); }
        public static Match Match(string input, string pattern, RegexOptions options, TimeSpan matchTimeout) { return new Regex(pattern, options, matchTimeout).Match(input); }

        public MatchCollection Matches(string input) { VerifierEntree(input); return new MatchCollection(Match(input)); }
        public MatchCollection Matches(string input, int startat) { VerifierEntree(input); return new MatchCollection(Match(input, startat)); }
        public static MatchCollection Matches(string input, string pattern) { return new Regex(pattern).Matches(input); }
        public static MatchCollection Matches(string input, string pattern, RegexOptions options) { return new Regex(pattern, options).Matches(input); }
        public static MatchCollection Matches(string input, string pattern, RegexOptions options, TimeSpan matchTimeout) { return new Regex(pattern, options, matchTimeout).Matches(input); }

        // ── Remplacement ──

        public string Replace(string input, string replacement) { return Replace(input, replacement, -1, 0); }
        public string Replace(string input, string replacement, int count) { return Replace(input, replacement, count, 0); }

        public string Replace(string input, string replacement, int count, int startat)
        {
            if (replacement == null) throw new ArgumentNullException("replacement");
            return Remplacer(input, null, replacement, count, startat);
        }

        public string Replace(string input, MatchEvaluator evaluator) { return Replace(input, evaluator, -1, 0); }
        public string Replace(string input, MatchEvaluator evaluator, int count) { return Replace(input, evaluator, count, 0); }

        public string Replace(string input, MatchEvaluator evaluator, int count, int startat)
        {
            if (evaluator == null) throw new ArgumentNullException("evaluator");
            return Remplacer(input, evaluator, null, count, startat);
        }

        public static string Replace(string input, string pattern, string replacement) { return new Regex(pattern).Replace(input, replacement); }
        public static string Replace(string input, string pattern, string replacement, RegexOptions options) { return new Regex(pattern, options).Replace(input, replacement); }
        public static string Replace(string input, string pattern, string replacement, RegexOptions options, TimeSpan matchTimeout) { return new Regex(pattern, options, matchTimeout).Replace(input, replacement); }
        public static string Replace(string input, string pattern, MatchEvaluator evaluator) { return new Regex(pattern).Replace(input, evaluator); }
        public static string Replace(string input, string pattern, MatchEvaluator evaluator, RegexOptions options) { return new Regex(pattern, options).Replace(input, evaluator); }
        public static string Replace(string input, string pattern, MatchEvaluator evaluator, RegexOptions options, TimeSpan matchTimeout) { return new Regex(pattern, options, matchTimeout).Replace(input, evaluator); }

        private string Remplacer(string input, MatchEvaluator evaluateur, string modele, int count, int startat)
        {
            VerifierEntree(input);
            if (count < -1) throw new ArgumentOutOfRangeException("count");
            VerifierDebut(input, startat);
            if (count == 0) return input;
            Match m = Match(input, startat);
            if (!m.Success) return input;
            StringBuilder sb = new StringBuilder();
            int dernier = 0;
            while (m.Success && count != 0)
            {
                sb.Append(input, dernier, m.Index - dernier);
                if (evaluateur != null) sb.Append(evaluateur(m));
                else Substituer(sb, m, modele);
                dernier = m.Index + m.Length;
                if (count > 0) count--;
                m = m.NextMatch();
            }
            sb.Append(input, dernier, input.Length - dernier);
            return sb.ToString();
        }

        // Learn « Substitutions » : $nombre, ${nom}, $$, $&, $`, $', $+, $_.
        internal void Substituer(StringBuilder sb, Match m, string modele)
        {
            string input = m.Texte;
            int i = 0;
            while (i < modele.Length)
            {
                char c = modele[i];
                if (c != '$' || i + 1 >= modele.Length) { sb.Append(c); i++; continue; }
                char d = modele[i + 1];
                if (d == '$') { sb.Append('$'); i += 2; continue; }
                if (d == '&') { sb.Append(m.Value); i += 2; continue; }
                if (d == '`') { sb.Append(input, 0, m.Index); i += 2; continue; }
                if (d == '\'') { int f = m.Index + m.Length; sb.Append(input, f, input.Length - f); i += 2; continue; }
                if (d == '_') { sb.Append(input); i += 2; continue; }
                if (d == '+')
                {
                    // Dernier groupe capturé (de plus grand numéro).
                    for (int g = m.Groups.Count - 1; g >= 1; g--)
                        if (m.Groups[g].Success) { sb.Append(m.Groups[g].Value); break; }
                    i += 2;
                    continue;
                }
                if (d == '{')
                {
                    int f = modele.IndexOf('}', i + 2);
                    if (f > i + 2)
                    {
                        string nom = modele.Substring(i + 2, f - i - 2);
                        int num = GroupNumberFromName(nom);
                        if (num >= 0)
                        {
                            sb.Append(m.Groups[num].Value);
                            i = f + 1;
                            continue;
                        }
                    }
                    sb.Append(c);
                    i++;
                    continue;
                }
                if (d >= '0' && d <= '9')
                {
                    // Le plus long numéro de groupe valide.
                    int j = i + 1;
                    while (j < modele.Length && modele[j] >= '0' && modele[j] <= '9') j++;
                    int trouve = -1, fin = -1;
                    for (int k = j; k > i + 1; k--)
                    {
                        int n;
                        if (int.TryParse(modele.Substring(i + 1, k - i - 1), NumberStyles.None, CultureInfo.InvariantCulture, out n) && n < m.Groups.Count)
                        {
                            trouve = n;
                            fin = k;
                            break;
                        }
                    }
                    if (trouve >= 0)
                    {
                        sb.Append(m.Groups[trouve].Value);
                        i = fin;
                        continue;
                    }
                }
                sb.Append(c);
                i++;
            }
        }

        // ── Découpage ──

        public string[] Split(string input) { return Split(input, 0, 0); }
        public string[] Split(string input, int count) { return Split(input, count, 0); }

        public string[] Split(string input, int count, int startat)
        {
            VerifierEntree(input);
            if (count < 0) throw new ArgumentOutOfRangeException("count");
            VerifierDebut(input, startat);
            if (count == 1) return new string[] { input };
            List<string> r = new List<string>();
            int dernier = 0;
            Match m = Match(input, startat);
            while (m.Success)
            {
                if (count > 0 && r.Count >= count - 1) break;
                r.Add(input.Substring(dernier, m.Index - dernier));
                dernier = m.Index + m.Length;
                // Les groupes capturés vont dans le résultat (Learn).
                for (int g = 1; g < m.Groups.Count; g++)
                    if (m.Groups[g].Success) r.Add(m.Groups[g].Value);
                m = m.NextMatch();
            }
            r.Add(input.Substring(dernier));
            return r.ToArray();
        }

        public static string[] Split(string input, string pattern) { return new Regex(pattern).Split(input); }
        public static string[] Split(string input, string pattern, RegexOptions options) { return new Regex(pattern, options).Split(input); }
        public static string[] Split(string input, string pattern, RegexOptions options, TimeSpan matchTimeout) { return new Regex(pattern, options, matchTimeout).Split(input); }

        // ── Échappement ──

        public static string Escape(string str)
        {
            if (str == null) throw new ArgumentNullException("str");
            StringBuilder sb = new StringBuilder(str.Length + 8);
            for (int i = 0; i < str.Length; i++)
            {
                char c = str[i];
                switch (c)
                {
                    case '\\': case '*': case '+': case '?': case '|': case '{': case '[':
                    case '(': case ')': case '^': case '$': case '.': case '#':
                        sb.Append('\\').Append(c);
                        break;
                    case ' ': sb.Append("\\ "); break;
                    case '\t': sb.Append("\\t"); break;
                    case '\n': sb.Append("\\n"); break;
                    case '\r': sb.Append("\\r"); break;
                    case '\f': sb.Append("\\f"); break;
                    default: sb.Append(c); break;
                }
            }
            return sb.ToString();
        }

        public static string Unescape(string str)
        {
            if (str == null) throw new ArgumentNullException("str");
            StringBuilder sb = new StringBuilder(str.Length);
            for (int i = 0; i < str.Length; i++)
            {
                char c = str[i];
                if (c != '\\' || i + 1 >= str.Length) { sb.Append(c); continue; }
                char d = str[++i];
                switch (d)
                {
                    case 'n': sb.Append('\n'); break;
                    case 'r': sb.Append('\r'); break;
                    case 't': sb.Append('\t'); break;
                    case 'f': sb.Append('\f'); break;
                    case 'v': sb.Append('\v'); break;
                    case 'a': sb.Append('\a'); break;
                    case 'e': sb.Append('\u001b'); break;
                    case 'x':
                    case 'u':
                        {
                            int n = d == 'x' ? 2 : 4;
                            int v;
                            if (str.Length - i - 1 >= n &&
                                int.TryParse(str.Substring(i + 1, n), NumberStyles.HexNumber, CultureInfo.InvariantCulture, out v))
                            {
                                sb.Append((char)v);
                                i += n;
                            }
                            else throw new ArgumentException("Insufficient hexadecimal digits in escape sequence.", "str");
                            break;
                        }
                    default: sb.Append(d); break;
                }
            }
            return sb.ToString();
        }
    }

    public class Capture
    {
        internal readonly string Texte;
        private readonly int _index, _longueur;

        internal Capture(string texte, int index, int longueur)
        {
            Texte = texte;
            _index = index;
            _longueur = longueur;
        }

        public int Index { get { return _index; } }
        public int Length { get { return _longueur; } }
        public string Value { get { return Texte == null || _index < 0 ? string.Empty : Texte.Substring(_index, _longueur); } }
        public override string ToString() { return Value; }
    }

    public class Group : Capture
    {
        private readonly bool _succes;
        private readonly string _nom;
        private CaptureCollection _captures;

        internal Group(string texte, int index, int longueur, bool succes, string nom)
            : base(texte, succes ? index : 0, succes ? longueur : 0)
        {
            _succes = succes;
            _nom = nom;
        }

        public bool Success { get { return _succes; } }
        public string Name { get { return _nom; } }

        // Seule la dernière capture d'un groupe répété est gardée.
        public CaptureCollection Captures
        {
            get
            {
                if (_captures == null)
                    _captures = new CaptureCollection(_succes ? new Capture[] { new Capture(Texte, Index, Length) } : new Capture[0]);
                return _captures;
            }
        }

        public static Group Synchronized(Group inner)
        {
            if (inner == null) throw new ArgumentNullException("inner");
            return inner;
        }
    }

    public class Match : Group
    {
        public static Match Empty { get { return new Match(); } }

        private readonly Regex _regex;
        private readonly GroupCollection _groupes;
        // Texte où la recherche s'est faite (sous-chaîne pour Match(input,
        // beginning, length)), décalage vers l'original, début de recherche.
        private readonly string _recherche;
        private readonly int _decalage, _debut;

        private Match() : base(string.Empty, 0, 0, false, "0")
        {
            _groupes = new GroupCollection(new Group[] { this }, null);
        }

        internal Match(Regex regex, string original, int[] r, int decalage, string recherche, int debut)
            : base(original, r[0] + decalage, r[1], true, "0")
        {
            _regex = regex;
            _recherche = recherche;
            _decalage = decalage;
            _debut = debut;
            string[] noms = regex.Noms;
            Group[] g = new Group[r.Length / 2];
            g[0] = this;
            for (int i = 1; i < g.Length; i++)
            {
                bool ok = r[2 * i] >= 0;
                g[i] = new Group(original, ok ? r[2 * i] + decalage : 0, ok ? r[2 * i + 1] : 0, ok, i < noms.Length ? noms[i] : i.ToString(CultureInfo.InvariantCulture));
            }
            _groupes = new GroupCollection(g, regex);
        }

        public virtual GroupCollection Groups { get { return _groupes; } }

        public Match NextMatch()
        {
            if (_regex == null || !Success) return Empty;
            // Après une correspondance vide, on avance d'un caractère (Learn).
            int local = Index - _decalage;
            int suivant = local + Length;
            if (Length == 0)
            {
                if (suivant >= _recherche.Length) return Empty;
                suivant++;
            }
            return _regex.Chercher(Texte, _recherche, suivant, _decalage);
        }

        public virtual string Result(string replacement)
        {
            if (replacement == null) throw new ArgumentNullException("replacement");
            if (_regex == null) throw new NotSupportedException("Result cannot be called on a failed Match.");
            StringBuilder sb = new StringBuilder();
            _regex.Substituer(sb, this, replacement);
            return sb.ToString();
        }

        public static Match Synchronized(Match inner)
        {
            if (inner == null) throw new ArgumentNullException("inner");
            return inner;
        }
    }

    public class CaptureCollection : IEnumerable<Capture>, ICollection, IReadOnlyList<Capture>
    {
        private readonly Capture[] _c;
        internal CaptureCollection(Capture[] c) { _c = c; }
        public int Count { get { return _c.Length; } }
        public Capture this[int i] { get { if (i < 0 || i >= _c.Length) throw new ArgumentOutOfRangeException("i"); return _c[i]; } }
        public bool IsReadOnly { get { return true; } }
        public bool IsSynchronized { get { return false; } }
        public object SyncRoot { get { return this; } }
        public void CopyTo(Array array, int arrayIndex) { for (int i = 0; i < _c.Length; i++) array.SetValue(_c[i], arrayIndex + i); }
        public IEnumerator<Capture> GetEnumerator() { return new List<Capture>(_c).GetEnumerator(); }
        IEnumerator IEnumerable.GetEnumerator() { return GetEnumerator(); }
    }

    public class GroupCollection : IEnumerable<Group>, ICollection, IReadOnlyList<Group>
    {
        private readonly Group[] _g;
        private readonly Regex _regex;

        internal GroupCollection(Group[] g, Regex regex) { _g = g; _regex = regex; }

        public int Count { get { return _g.Length; } }
        public bool IsReadOnly { get { return true; } }
        public bool IsSynchronized { get { return false; } }
        public object SyncRoot { get { return this; } }

        // Learn : un numéro ou un nom inconnu rend un groupe en échec.
        public Group this[int groupnum]
        {
            get
            {
                if (groupnum >= 0 && groupnum < _g.Length) return _g[groupnum];
                return new Group(string.Empty, 0, 0, false, string.Empty);
            }
        }

        public Group this[string groupname]
        {
            get
            {
                if (groupname == null) throw new ArgumentNullException("groupname");
                for (int i = 0; i < _g.Length; i++)
                    if (_g[i].Name == groupname) return _g[i];
                int n = _regex != null ? _regex.GroupNumberFromName(groupname) : -1;
                return this[n];
            }
        }

        public bool ContainsKey(string key)
        {
            for (int i = 0; i < _g.Length; i++)
                if (_g[i].Name == key) return true;
            return false;
        }

        public bool TryGetValue(string key, out Group value)
        {
            for (int i = 0; i < _g.Length; i++)
                if (_g[i].Name == key) { value = _g[i]; return true; }
            value = null;
            return false;
        }

        public IEnumerable<string> Keys
        {
            get
            {
                List<string> l = new List<string>();
                for (int i = 0; i < _g.Length; i++) l.Add(_g[i].Name);
                return l;
            }
        }

        public IEnumerable<Group> Values { get { return new List<Group>(_g); } }

        public void CopyTo(Array array, int arrayIndex) { for (int i = 0; i < _g.Length; i++) array.SetValue(_g[i], arrayIndex + i); }
        public void CopyTo(Group[] array, int arrayIndex) { Array.Copy(_g, 0, array, arrayIndex, _g.Length); }
        public IEnumerator<Group> GetEnumerator() { return new List<Group>(_g).GetEnumerator(); }
        IEnumerator IEnumerable.GetEnumerator() { return GetEnumerator(); }
    }

    public class MatchCollection : IEnumerable<Match>, ICollection, IReadOnlyList<Match>
    {
        private readonly List<Match> _m = new List<Match>();

        internal MatchCollection(Match premier)
        {
            for (Match m = premier; m.Success; m = m.NextMatch()) _m.Add(m);
        }

        public int Count { get { return _m.Count; } }
        public bool IsReadOnly { get { return true; } }
        public bool IsSynchronized { get { return false; } }
        public object SyncRoot { get { return this; } }
        public virtual Match this[int i] { get { if (i < 0 || i >= _m.Count) throw new ArgumentOutOfRangeException("i"); return _m[i]; } }
        public void CopyTo(Array array, int arrayIndex) { for (int i = 0; i < _m.Count; i++) array.SetValue(_m[i], arrayIndex + i); }
        public IEnumerator<Match> GetEnumerator() { return _m.GetEnumerator(); }
        IEnumerator IEnumerable.GetEnumerator() { return _m.GetEnumerator(); }
    }
}
