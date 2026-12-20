// Témoin du passage d'un StringBuilder à une fonction native (#748) : le
// code natif écrit dans un tampon, pas dans l'objet géré.
// Code de sortie attendu : 200.
// Sinon : le numéro de la première vérification qui échoue.
using System;
using System.Runtime.InteropServices;
using System.Text;

static class Program
{
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
    static extern int GetEnvironmentVariableW(string name, StringBuilder buffer, int size);

    [DllImport("kernel32.dll", CharSet = CharSet.Ansi)]
    static extern int GetEnvironmentVariableA(string name, StringBuilder buffer, int size);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
    static extern bool SetEnvironmentVariableW(string name, string value);

    static int Main()
    {
        if (!SetEnvironmentVariableW("WLX_TEMOIN_TAMPON", "Valeur été")) return 1;
        StringBuilder sb = new StringBuilder(64);
        sb.Append("ancien");
        int n = GetEnvironmentVariableW("WLX_TEMOIN_TAMPON", sb, sb.Capacity);
        if (n != 10 || sb.ToString() != "Valeur été" || sb.Length != 10) return 2;
        sb.Append('!');
        if (sb.ToString() != "Valeur été!") return 3;
        StringBuilder a = new StringBuilder(64);
        if (GetEnvironmentVariableA("WLX_TEMOIN_TAMPON", a, a.Capacity) <= 0 || !a.ToString().StartsWith("Valeur")) return 4;
        // Tampon trop petit : rien n'est écrit au-delà de sa capacité.
        StringBuilder petit = new StringBuilder(4);
        int besoin = GetEnvironmentVariableW("WLX_TEMOIN_TAMPON", petit, petit.Capacity);
        if (besoin != 11 || petit.Length > 4) return 5;
        petit.Append("xyz");
        if (!petit.ToString().EndsWith("xyz")) return 6;
        return 200;
    }
}
