// Témoin de System.Text.RegularExpressions (lot 8 de #733) : recherche,
// groupes numérotés et nommés, options, substitutions, évaluateur,
// découpage, échappement, indices UTF-16 et motifs invalides.
// Code de sortie attendu : 200.
// Sinon : le numéro de la première vérification qui échoue.
using System;
using System.Text.RegularExpressions;

static class Program
{
    static int Main()
    {
        // Recherche simple et groupes.
        Match m = Regex.Match("Date : 2026-12-20.", @"(\d{4})-(\d\d)-(\d\d)");
        if (!m.Success || m.Index != 7 || m.Length != 10 || m.Value != "2026-12-20") return 1;
        if (m.Groups.Count != 4 || m.Groups[1].Value != "2026" || m.Groups[3].Index != 15) return 2;

        // Groupes nommés : numérotés après les anonymes.
        Regex r = new Regex(@"(?<annee>\d{4})-(\d\d)");
        m = r.Match("en 1999-07");
        if (m.Groups["annee"].Value != "1999" || m.Groups[1].Value != "07" || m.Groups[2].Value != "1999") return 3;
        string[] noms = r.GetGroupNames();
        if (noms.Length != 3 || noms[2] != "annee" || r.GroupNumberFromName("annee") != 2) return 4;
        if (m.Groups["absent"].Success) return 5;

        // Options.
        if (!Regex.IsMatch("BONJOUR", "bonjour", RegexOptions.IgnoreCase)) return 6;
        if (Regex.IsMatch("a\nb", "a.b")) return 7;
        if (!Regex.IsMatch("a\nb", "a.b", RegexOptions.Singleline)) return 8;
        if (Regex.Matches("un\ndeux\ntrois", "^\\w+$", RegexOptions.Multiline).Count != 3) return 9;
        if (!Regex.IsMatch("abc", "a b c # commentaire", RegexOptions.IgnorePatternWhitespace)) return 10;
        if (new Regex("(a)(?<n>b)", RegexOptions.ExplicitCapture).Match("ab").Groups.Count != 2) return 11;

        // Matches, NextMatch, correspondances vides.
        MatchCollection mc = Regex.Matches("a1b22c333", @"\d+");
        if (mc.Count != 3 || mc[2].Value != "333" || mc[1].Index != 3) return 12;
        int n = 0;
        foreach (Match x in Regex.Matches("abc", "x*")) n++;
        if (n != 4) return 13;

        // Substitutions.
        if (Regex.Replace("2026-12-20", @"(\d+)-(\d+)-(\d+)", "$3/$2/$1") != "20/12/2026") return 14;
        if (Regex.Replace("Jean Dupont", @"(?<p>\w+) (?<n>\w+)", "${n}, ${p}") != "Dupont, Jean") return 15;
        if (Regex.Replace("abc", "b", "[$&|$`|$'|$$]") != "a[b|a|c|$]c") return 16;
        if (new Regex("a").Replace("aaaa", "b", 2) != "bbaa") return 17;
        if (Regex.Replace("1 2 3", @"\d", delegate (Match x) { return (int.Parse(x.Value) * 2).ToString(); }) != "2 4 6") return 18;
        if (m.Result("<$1>") != "<07>") return 19;

        // Découpage, avec groupes capturés.
        string[] p = Regex.Split("un, deux;trois", @"[,;]\s*");
        if (p.Length != 3 || p[1] != "deux") return 20;
        p = Regex.Split("a1b2c", @"(\d)");
        if (p.Length != 5 || p[1] != "1" || p[4] != "c") return 21;

        // Échappement.
        if (Regex.Escape("a.b*c (d)") != @"a\.b\*c\ \(d\)") return 22;
        if (!Regex.IsMatch("prix: 3.5 $", Regex.Escape("3.5 $"))) return 23;
        if (Regex.Unescape(@"a\tb\x41") != "a\tbA") return 24;

        // Assertions, groupe atomique, référence arrière.
        if (Regex.Match("prix $42", @"(?<=\$)\d+").Value != "42") return 25;
        if (Regex.IsMatch("aaab", @"(?>a+)ab")) return 26;
        if (!Regex.IsMatch("hello", @"(\w)\1")) return 27;
        if (!Regex.IsMatch("abcabc", @"(?<t>abc)\k<t>")) return 28;

        // Indices UTF-16 avec une paire de substitution.
        m = Regex.Match("a😀b", "b");
        if (m.Index != 3) return 29;

        // Match(input, beginning, length) : indices dans la chaîne entière.
        m = new Regex("^b").Match("abc", 1, 2);
        if (!m.Success || m.Index != 1) return 30;

        // Motifs invalides.
        try { new Regex("(a"); return 31; } catch (ArgumentException) { }
        try { new Regex("*a"); return 32; } catch (ArgumentException) { }
        try { Regex.IsMatch(null, "a"); return 33; } catch (ArgumentNullException) { }

        // Unicode.
        if (!Regex.IsMatch("été", @"^\w+$")) return 34;
        if (Regex.Match("abcD", @"\p{Lu}").Value != "D") return 35;

        // Garde (#840, #841) : numéro de groupe démesuré refusé, délai
        // respecté, recherche trop profonde arrêtée par une exception
        // rattrapable au lieu d'un débordement de pile.
        try { new Regex("(?<99999999999>x)"); return 36; } catch (ArgumentException) { }
        try
        {
            new Regex("(a+)+$", RegexOptions.None, TimeSpan.FromMilliseconds(50)).IsMatch("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaab");
            return 37;
        }
        catch (RegexMatchTimeoutException) { }
        try { Regex.IsMatch(new string('a', 1000000), "a*b?"); return 38; }
        catch (InsufficientExecutionStackException) { }
        if (!Regex.IsMatch(new string('a', 20000), "^a*b?$")) return 39;

        return 200;
    }
}
