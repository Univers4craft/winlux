// Témoin de SortedDictionary<TKey, TValue> et d'Exception.GetType dans la
// mscorlib Winlux (#167).
// Code de sortie attendu : 200.
// Sinon : le numéro (1 à 5) de la première vérification qui échoue.
// KeePass 2.62 range ses arguments de ligne de commande dans un
// SortedDictionary et formate ses erreurs avec Exception.GetType.
using System;
using System.Collections.Generic;

static class DictionnairesTries
{
    static int Main()
    {
        // 1. Ajout dans le désordre, lecture, clé absente, doublon.
        SortedDictionary<string, int> d = new SortedDictionary<string, int>();
        d.Add("c", 3);
        d["a"] = 1;
        d.Add("b", 2);
        int v;
        if (d.Count != 3 || d["b"] != 2 || !d.TryGetValue("c", out v) || v != 3) return 1;
        if (d.TryGetValue("z", out v) || v != 0 || d.ContainsKey("z")) return 1;
        try { d.Add("a", 9); return 1; } catch (ArgumentException) { }
        try { int x = d["z"]; return 1; } catch (KeyNotFoundException) { }

        // 2. Parcours trié : paires, clés, valeurs.
        string ordre = "";
        foreach (KeyValuePair<string, int> p in d) ordre += p.Key + p.Value;
        if (ordre != "a1b2c3") return 2;
        string cles = "";
        foreach (string k in d.Keys) cles += k;
        int somme = 0;
        foreach (int n in d.Values) somme += n;
        if (cles != "abc" || somme != 6 || d.Keys.Count != 3) return 2;

        // 3. Comparateur fourni : ordre inverse.
        SortedDictionary<int, string> inv = new SortedDictionary<int, string>(new Inverse());
        inv[1] = "un"; inv[3] = "trois"; inv[2] = "deux";
        string s = "";
        foreach (KeyValuePair<int, string> p in inv) s += p.Key;
        if (s != "321") return 3;

        // 4. Suppression, modification pendant le parcours.
        if (!d.Remove("b") || d.Remove("b") || d.Count != 2) return 4;
        try { foreach (KeyValuePair<string, int> p in d) d["q"] = 0; return 4; }
        catch (InvalidOperationException) { }

        // 5. Exception.GetType rend le type exact de l'exception.
        Exception e = new KeyNotFoundException();
        if (e.GetType() != typeof(KeyNotFoundException)) return 5;
        return 200;
    }

    sealed class Inverse : IComparer<int>
    {
        public int Compare(int x, int y) { return y.CompareTo(x); }
    }
}
