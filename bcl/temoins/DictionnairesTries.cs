// Témoin de SortedDictionary<TKey, TValue> (#167, KeePass).
// Code de sortie attendu : 200.
// Sinon : le numéro de la première vérification qui échoue.
using System;
using System.Collections.Generic;

static class Program
{
    sealed class Inverse : IComparer<int>
    {
        public int Compare(int x, int y) { return y.CompareTo(x); }
    }

    static int Main()
    {
        SortedDictionary<string, int> d = new SortedDictionary<string, int>(StringComparer.Ordinal);
        d["poire"] = 3;
        d["abricot"] = 1;
        d["melon"] = 2;
        d.Add("zeste", 4);
        if (d.Count != 4) return 1;

        // Énumération dans l'ordre des clés.
        string ordre = "";
        foreach (KeyValuePair<string, int> p in d) ordre += p.Key + "=" + p.Value + ";";
        if (ordre != "abricot=1;melon=2;poire=3;zeste=4;") return 2;

        int v;
        if (!d.TryGetValue("melon", out v) || v != 2) return 3;
        if (d.TryGetValue("kiwi", out v) || v != 0) return 4;
        if (!d.ContainsKey("zeste") || d.ContainsKey("Zeste")) return 5;

        // Clé en double refusée, indexeur qui remplace.
        try { d.Add("poire", 9); return 6; } catch (ArgumentException) { }
        d["poire"] = 30;
        if (d["poire"] != 30 || d.Count != 4) return 7;

        // Clé absente : KeyNotFoundException ; clé nulle : ArgumentNullException.
        try { int x = d["kiwi"]; return 8; } catch (KeyNotFoundException) { }
        try { d.ContainsKey(null); return 9; } catch (ArgumentNullException) { }

        if (!d.Remove("abricot") || d.Remove("abricot") || d.Count != 3) return 10;

        string cles = "";
        foreach (string k in d.Keys) cles += k + ",";
        if (cles != "melon,poire,zeste,") return 11;
        int somme = 0;
        foreach (int x in d.Values) somme += x;
        if (somme != 36) return 12;

        // Modifier pendant l'énumération : InvalidOperationException.
        try
        {
            foreach (KeyValuePair<string, int> p in d) d["autre"] = 0;
            return 13;
        }
        catch (InvalidOperationException) { }

        // Comparateur fourni et beaucoup d'insertions dans le désordre.
        SortedDictionary<int, int> n = new SortedDictionary<int, int>(new Inverse());
        for (int i = 0; i < 200; i++) n[(i * 37) % 200] = i;
        if (n.Count != 200) return 14;
        int attendu = 199;
        foreach (int k in n.Keys) { if (k != attendu) return 15; attendu--; }

        d.Clear();
        if (d.Count != 0 || d.ContainsKey("melon")) return 16;

        IDictionary<string, int> id = new SortedDictionary<string, int>();
        id.Add("b", 2);
        id.Add(new KeyValuePair<string, int>("a", 1));
        if (!id.Contains(new KeyValuePair<string, int>("a", 1)) || id.Contains(new KeyValuePair<string, int>("a", 2))) return 17;

        return 200;
    }
}
